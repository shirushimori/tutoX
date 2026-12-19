use std::path::Path;

use serde::Deserialize;

use crate::error::{AppError, AppResult};
use crate::util;
use crate::video::downloader::{self, YtDlp};
use crate::video::source::{FormatInfo, SourceOrigin, VideoSource};

#[derive(Debug, Deserialize, Default)]
struct ProbeOutput {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    format: Option<ProbeFormat>,
}

#[derive(Debug, Deserialize, Default)]
struct ProbeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
    tags: Option<serde_json::Value>,
    disposition: Option<ProbeDisposition>,
}

#[derive(Debug, Deserialize, Default)]
struct ProbeDisposition {
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Debug, Deserialize, Default)]
struct ProbeFormat {
    duration: Option<String>,
    size: Option<String>,
    tags: Option<serde_json::Value>,
}

/// Read a local file with ffprobe and build the shared `VideoSource`.
pub async fn probe_local(path: &Path) -> AppResult<VideoSource> {
    if !path.is_file() {
        return Err(AppError::Unsupported(format!(
            "file not found: {}",
            path.display()
        )));
    }

    let mut command = tokio::process::Command::new(util::binary("ffprobe"));
    command
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path);

    let output = util::run(command).await?;
    if !output.status.success() {
        return Err(AppError::Command(format!(
            "ffprobe could not read this file: {}",
            util::stderr_summary(&output)
        )));
    }

    let probe: ProbeOutput = serde_json::from_slice(&output.stdout).map_err(|error| AppError::Parse {
        what: "ffprobe output".to_string(),
        detail: error.to_string(),
    })?;

    let stream = probe
        .streams
        .iter()
        .find(|stream| {
            stream.codec_type.as_deref() == Some("video")
                && stream
                    .disposition
                    .as_ref()
                    .map(|disposition| disposition.attached_pic == 0)
                    .unwrap_or(true)
        })
        .ok_or_else(|| AppError::Unsupported("this file has no video track".to_string()))?;

    let format = probe.format.as_ref();
    let duration = format
        .and_then(|format| format.duration.as_deref())
        .and_then(parse_f64)
        .or_else(|| stream.duration.as_deref().and_then(parse_f64));

    let title = tag_title(format.and_then(|format| format.tags.as_ref()))
        .or_else(|| tag_title(stream.tags.as_ref()))
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| "Untitled video".to_string())
        });

    let filesize = format
        .and_then(|format| format.size.as_deref())
        .and_then(|size| size.parse::<u64>().ok());

    let id = util::source_id("local", &path.to_string_lossy());
    let thumbnail = make_thumbnail(path, &id, duration).await;

    Ok(VideoSource {
        id,
        origin: SourceOrigin::Local {
            path: path.to_path_buf(),
        },
        title,
        duration_secs: duration,
        width: stream.width,
        height: stream.height,
        fps: stream
            .avg_frame_rate
            .as_deref()
            .and_then(parse_fraction)
            .or_else(|| stream.r_frame_rate.as_deref().and_then(parse_fraction)),
        codec: stream.codec_name.clone(),
        filesize_bytes: filesize,
        thumbnail,
        formats: Vec::new(),
    })
}

/// Resolve a YouTube URL through yt-dlp into the same `VideoSource`.
pub async fn probe_youtube(url: &str) -> AppResult<VideoSource> {
    let video_id = downloader::parse_youtube_id(url)?;
    let yt_dlp = YtDlp::locate()?;
    let json = yt_dlp.metadata_json(url).await?;

    let title = json["title"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("YouTube video {video_id}"));

    let mut formats: Vec<FormatInfo> = json["formats"]
        .as_array()
        .map(|formats| {
            formats
                .iter()
                .filter(|format| {
                    format["vcodec"].as_str().map(|codec| codec != "none").unwrap_or(false)
                        && format["height"].as_u64().is_some()
                })
                .map(|format| {
                    let height = format["height"].as_u64().map(|value| value as u32);
                    let fps = format["fps"].as_f64();
                    let ext = format["ext"].as_str().unwrap_or("mp4").to_string();
                    let label = match height {
                        Some(height) => format!("{height}p · {ext}"),
                        None => ext.clone(),
                    };
                    FormatInfo {
                        format_id: format["format_id"].as_str().unwrap_or_default().to_string(),
                        label,
                        ext,
                        height,
                        fps,
                        filesize: format["filesize"]
                            .as_u64()
                            .or_else(|| format["filesize_approx"].as_u64()),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    formats.sort_by(|a, b| b.height.cmp(&a.height));
    formats.dedup_by(|a, b| a.height == b.height);
    formats.truncate(10);

    Ok(VideoSource {
        id: util::source_id("youtube", &video_id),
        origin: SourceOrigin::Youtube {
            url: url.to_string(),
            video_id,
        },
        title,
        duration_secs: json["duration"].as_f64(),
        width: json["width"].as_u64().map(|value| value as u32),
        height: json["height"].as_u64().map(|value| value as u32),
        fps: json["fps"].as_f64(),
        codec: json["vcodec"].as_str().map(str::to_string),
        filesize_bytes: json["filesize_approx"].as_u64(),
        thumbnail: json["thumbnail"].as_str().map(str::to_string),
        formats,
    })
}

/// Grab a small poster frame so local files get a preview like YouTube does.
async fn make_thumbnail(path: &Path, id: &str, duration: Option<f64>) -> Option<String> {
    let directory = util::temp_root().join("thumbs");
    std::fs::create_dir_all(&directory).ok()?;
    let target = directory.join(format!("{id}.jpg"));

    let seek = duration.map(|value| (value * 0.1).clamp(0.0, 20.0)).unwrap_or(1.0);
    let mut command = tokio::process::Command::new(util::binary("ffmpeg"));
    command
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss"])
        .arg(format!("{seek:.2}"))
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=640:-2", "-q:v", "4"])
        .arg(&target);

    let status = command.status().await.ok()?;
    if status.success() && target.is_file() {
        Some(target.to_string_lossy().to_string())
    } else {
        None
    }
}

fn tag_title(tags: Option<&serde_json::Value>) -> Option<String> {
    let tags = tags?;
    ["title", "TITLE", "Title"]
        .iter()
        .find_map(|key| tags.get(*key).and_then(|value| value.as_str()))
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_string)
}

fn parse_f64(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// `"30000/1001"` -> `29.97`
fn parse_fraction(value: &str) -> Option<f64> {
    let (numerator, denominator) = value.split_once('/')?;
    let numerator = numerator.parse::<f64>().ok()?;
    let denominator = denominator.parse::<f64>().ok()?;
    if denominator <= 0.0 {
        return None;
    }
    let fps = numerator / denominator;
    (fps > 0.0 && fps < 1000.0).then_some(fps)
}
