use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;

use crate::error::{AppError, AppResult};
use crate::util;
use crate::video::downloader::YtDlp;
use crate::video::frame_detector::{dhash, FrameSelector, HASH_BYTES, HASH_HEIGHT, HASH_WIDTH};
use crate::video::source::{SourceOrigin, VideoSource};

/// Tunables for sampling and de-duplicating frames.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameOptions {
    /// Seconds between candidate frames.
    pub interval_secs: f64,
    /// Hard cap on kept frames.
    pub max_frames: usize,
    /// Downscale width for saved JPEGs.
    pub max_width: u32,
    /// Minimum dHash distance before a frame is considered new.
    pub dedupe_distance: u32,
    /// Optional start offset.
    pub start_secs: Option<f64>,
}

impl Default for FrameOptions {
    fn default() -> Self {
        Self {
            interval_secs: 2.0,
            max_frames: 40,
            max_width: 1280,
            dedupe_distance: 6,
            start_secs: None,
        }
    }
}

impl FrameOptions {
    fn sanitized(mut self) -> Self {
        self.interval_secs = self.interval_secs.clamp(0.25, 60.0);
        self.max_frames = self.max_frames.clamp(1, 200);
        self.max_width = self.max_width.clamp(320, 1920);
        self.dedupe_distance = self.dedupe_distance.min(64);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractedFrame {
    pub index: usize,
    pub timestamp_secs: f64,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Extraction {
    pub frames: Vec<ExtractedFrame>,
    pub output_dir: String,
    pub candidates: usize,
    pub interval_secs: f64,
    /// How the media was read: `local`, `stream` or `download`.
    pub mode: String,
}

enum Input<'a> {
    Local(&'a Path),
    Stream(&'a str),
}

/// Extract frames from either a local file or a YouTube video.
///
/// For YouTube the preferred path streams the video through `yt-dlp` into
/// `ffmpeg`'s stdin so nothing is saved to disk. If that fails (format
/// unavailable, stream blocked, …) it falls back to a full yt-dlp download in
/// a temporary folder, which is removed afterwards.
pub async fn extract(source: &VideoSource, options: &FrameOptions) -> AppResult<Extraction> {
    match &source.origin {
        SourceOrigin::Local { path } => {
            extract_with(source, options, Input::Local(path), "local").await
        }
        SourceOrigin::Youtube { url, .. } => {
            match extract_with(source, options, Input::Stream(url), "stream").await {
                Ok(result) => Ok(result),
                Err(error) if matches!(error, AppError::MissingDependency(_)) => Err(error),
                Err(stream_error) => match download_and_extract(source, options, url).await {
                    Ok(result) => Ok(result),
                    Err(download_error) => Err(AppError::Command(format!(
                        "streaming failed ({stream_error}); download fallback failed ({download_error})"
                    ))),
                },
            }
        }
    }
}

async fn download_and_extract(
    source: &VideoSource,
    options: &FrameOptions,
    url: &str,
) -> AppResult<Extraction> {
    let yt_dlp = YtDlp::locate()?;
    let download_dir = util::temp_root().join(&source.id).join("download");
    if download_dir.exists() {
        let _ = std::fs::remove_dir_all(&download_dir);
    }
    std::fs::create_dir_all(&download_dir)?;

    let target = download_dir.join("source.%(ext)s");
    let outcome = match yt_dlp.download(url, &target).await {
        Ok(()) => {
            let downloaded = std::fs::read_dir(&download_dir)?
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .find(|path| path.is_file())
                .ok_or_else(|| {
                    AppError::Command("yt-dlp finished but wrote no video file".to_string())
                })?;
            extract_with(source, options, Input::Local(&downloaded), "download").await
        }
        Err(error) => Err(error),
    };

    let _ = std::fs::remove_dir_all(&download_dir);
    outcome
}

async fn extract_with(
    source: &VideoSource,
    options: &FrameOptions,
    input: Input<'_>,
    mode: &str,
) -> AppResult<Extraction> {
    let options = options.clone().sanitized();
    let ffmpeg = util::locate_binary("ffmpeg")
        .ok_or_else(|| AppError::MissingDependency("ffmpeg".to_string()))?;

    let output_dir = util::temp_root().join(&source.id).join("frames");
    if output_dir.exists() {
        let _ = std::fs::remove_dir_all(&output_dir);
    }
    std::fs::create_dir_all(&output_dir)?;

    let (interval, candidates) = plan_sampling(source, &options);
    let start = options.start_secs.unwrap_or(0.0).max(0.0);

    let mut command = tokio::process::Command::new(&ffmpeg);
    command
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-y");

    let mut yt_child: Option<std::process::Child> = None;
    let mut yt_stderr: Option<std::thread::JoinHandle<Vec<u8>>> = None;

    match input {
        Input::Local(path) => {
            if start > 0.0 {
                command.arg("-ss").arg(format!("{start:.3}"));
            }
            command.arg("-i").arg(path).stdin(Stdio::null());
        }
        Input::Stream(url) => {
            let yt_dlp = YtDlp::locate()?;
            let mut child = yt_dlp
                .stream_command(url, 720)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        AppError::MissingDependency("yt-dlp".to_string())
                    } else {
                        AppError::Io(error)
                    }
                })?;

            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| AppError::msg("could not open the yt-dlp stream"))?;
            let mut stderr = child
                .stderr
                .take()
                .ok_or_else(|| AppError::msg("could not read yt-dlp errors"))?;

            yt_stderr = Some(std::thread::spawn(move || {
                let mut buffer = Vec::new();
                let _ = std::io::Read::read_to_end(&mut stderr, &mut buffer);
                buffer
            }));

            command.arg("-i").arg("pipe:0").stdin(Stdio::from(stdout));
            if start > 0.0 {
                command.arg("-ss").arg(format!("{start:.3}"));
            }
            yt_child = Some(child);
        }
    }

    let fps = format!("fps=1/{interval:.4}");
    let jpeg_filter = format!("{fps},scale='min({w}\\,iw)':-2", w = options.max_width);
    let gray_filter = format!("{fps},scale={HASH_WIDTH}:{HASH_HEIGHT},format=gray");

    command
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(&jpeg_filter)
        .args(["-q:v", "3", "-frames:v"])
        .arg(candidates.to_string())
        .arg(output_dir.join("frame_%05d.jpg"))
        .arg("-map")
        .arg("0:v:0")
        .arg("-vf")
        .arg(&gray_filter)
        .args(["-f", "rawvideo", "-pix_fmt", "gray"])
        .arg("pipe:1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::MissingDependency("ffmpeg".to_string())
        } else {
            AppError::Io(error)
        }
    })?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::msg("could not read ffmpeg output"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::msg("could not read ffmpeg errors"))?;

    let stdout_task = tokio::spawn(async move {
        let mut buffer = Vec::new();
        let result = stdout.read_to_end(&mut buffer).await;
        (result, buffer)
    });
    let stderr_task = tokio::spawn(async move {
        let mut buffer = Vec::new();
        let _ = stderr.read_to_end(&mut buffer).await;
        buffer
    });

    let status = child.wait().await?;
    let (read_result, raw_frames) = stdout_task
        .await
        .unwrap_or_else(|_| (Err(std::io::Error::other("ffmpeg task panicked")), Vec::new()));
    let ffmpeg_stderr = stderr_task.await.unwrap_or_default();

    if let Some(mut yt) = yt_child {
        let _ = yt.kill();
        let _ = yt.wait();
    }
    let yt_errors = match yt_stderr {
        Some(handle) => handle.join().unwrap_or_default(),
        None => Vec::new(),
    };

    if let Err(error) = read_result {
        return Err(AppError::Io(error));
    }

    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&ffmpeg_stderr);
        let yt_text = String::from_utf8_lossy(&yt_errors);
        let detail = [stderr_text.trim(), yt_text.trim()]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(AppError::Command(if detail.is_empty() {
            "frame extraction failed without an error message".to_string()
        } else {
            format!("frame extraction failed: {detail}")
        }));
    }

    let mut jpegs: Vec<PathBuf> = std::fs::read_dir(&output_dir)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().map(|ext| ext == "jpg").unwrap_or(false))
        .collect();
    jpegs.sort();

    let mut selector = FrameSelector::new(options.dedupe_distance);
    let mut frames = Vec::new();
    let mut kept: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();

    for (index, chunk) in raw_frames.chunks_exact(HASH_BYTES).enumerate() {
        let Some(path) = jpegs.get(index) else {
            break;
        };
        let hash = dhash(chunk, HASH_WIDTH, HASH_HEIGHT);
        if selector.should_keep(hash) && frames.len() < options.max_frames {
            kept.insert(path.clone());
            frames.push(ExtractedFrame {
                index: frames.len(),
                timestamp_secs: start + index as f64 * interval,
                path: path.to_string_lossy().to_string(),
            });
        }
    }

    for path in &jpegs {
        if !kept.contains(path) {
            let _ = std::fs::remove_file(path);
        }
    }

    if frames.is_empty() {
        return Err(AppError::msg(
            "no frames could be extracted from this video (it may be empty or unsupported)",
        ));
    }

    Ok(Extraction {
        frames,
        output_dir: output_dir.to_string_lossy().to_string(),
        candidates: jpegs.len(),
        interval_secs: interval,
        mode: mode.to_string(),
    })
}

/// Pick a sampling interval that keeps the number of decoded candidates sane.
fn plan_sampling(source: &VideoSource, options: &FrameOptions) -> (f64, usize) {
    let max_candidates = (options.max_frames * 12).clamp(60, 600);
    let duration = source.duration_secs.unwrap_or(0.0);

    if duration <= 0.0 {
        return (options.interval_secs, max_candidates);
    }

    let wanted = (duration / options.interval_secs).ceil().max(1.0) as usize;
    if wanted <= max_candidates {
        (options.interval_secs, wanted)
    } else {
        (duration / max_candidates as f64, max_candidates)
    }
}

/// Where frames for a source live, so the frontend can preview them.
#[allow(dead_code)]
pub fn frames_dir(source_id: &str) -> PathBuf {
    util::temp_root().join(source_id).join("frames")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(duration: Option<f64>) -> VideoSource {
        VideoSource {
            id: "test".into(),
            origin: SourceOrigin::Local {
                path: PathBuf::from("/tmp/none.mp4"),
            },
            title: "Test".into(),
            duration_secs: duration,
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            codec: Some("h264".into()),
            filesize_bytes: None,
            thumbnail: None,
            formats: Vec::new(),
        }
    }

    #[test]
    fn short_video_keeps_requested_interval() {
        let (interval, candidates) = plan_sampling(&source(Some(30.0)), &FrameOptions::default());
        assert_eq!(interval, 2.0);
        assert_eq!(candidates, 15);
    }

    #[test]
    fn long_video_raises_interval_instead_of_decoding_everything() {
        let (interval, candidates) = plan_sampling(&source(Some(7200.0)), &FrameOptions::default());
        assert_eq!(candidates, 480);
        assert!((interval - 15.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn extracts_frames_from_a_generated_video() {
        if util::locate_binary("ffmpeg").is_none() || util::locate_binary("ffprobe").is_none() {
            eprintln!("skipping: ffmpeg/ffprobe not available");
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("sample.mp4");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=10:duration=8",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .status()
            .unwrap();
        assert!(status.success(), "could not synthesize a test video");

        let source = crate::video::metadata::probe_local(&video).await.unwrap();
        assert!(source.duration_secs.unwrap_or_default() > 7.0);
        assert_eq!(source.width, Some(640));

        let options = FrameOptions {
            interval_secs: 1.0,
            max_frames: 6,
            max_width: 480,
            ..FrameOptions::default()
        };
        let extraction = extract(&source, &options).await.unwrap();

        assert!(!extraction.frames.is_empty());
        assert!(extraction.frames.len() <= 6);
        assert_eq!(extraction.mode, "local");
        for frame in &extraction.frames {
            assert!(Path::new(&frame.path).is_file(), "missing {}", frame.path);
        }

        let _ = std::fs::remove_dir_all(util::temp_root().join(&source.id));
    }

    #[test]
    fn options_are_clamped() {
        let options = FrameOptions {
            interval_secs: 0.0,
            max_frames: 10_000,
            max_width: 100_000,
            dedupe_distance: 999,
            start_secs: None,
        }
        .sanitized();
        assert_eq!(options.interval_secs, 0.25);
        assert_eq!(options.max_frames, 200);
        assert_eq!(options.max_width, 1920);
        assert_eq!(options.dedupe_distance, 64);
    }
}
