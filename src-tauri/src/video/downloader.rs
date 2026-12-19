use std::path::PathBuf;
use std::process::Stdio;

use url::Url;

use crate::error::{AppError, AppResult};
use crate::util;

/// Thin wrapper around the yt-dlp binary.
///
/// Resolution order:
///   1. `TUTOX_YTDLP` environment variable
///   2. tutoX's managed bin folder (installed from the setup panel)
///   3. `yt-dlp` on `PATH`
///   4. a bundled sidecar next to the executable (`yt-dlp` / `yt-dlp.exe`)
pub struct YtDlp {
    pub binary: PathBuf,
}

impl YtDlp {
    pub fn locate() -> AppResult<Self> {
        if let Ok(explicit) = std::env::var("TUTOX_YTDLP") {
            let path = PathBuf::from(explicit);
            if path.is_file() {
                return Ok(Self { binary: path });
            }
        }

        if let Some(path) = util::locate_binary("yt-dlp") {
            return Ok(Self { binary: path });
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for name in ["yt-dlp", "yt-dlp.exe"] {
                    let candidate = dir.join(name);
                    if candidate.is_file() {
                        return Ok(Self { binary: candidate });
                    }
                }
            }
        }

        Err(AppError::MissingDependency(
            "yt-dlp (install it or set TUTOX_YTDLP)".to_string(),
        ))
    }

    /// Full metadata dump (`-J`) for a single video.
    pub async fn metadata_json(&self, url: &str) -> AppResult<serde_json::Value> {
        let mut command = tokio::process::Command::new(&self.binary);
        command.args([
            "--dump-single-json",
            "--no-warnings",
            "--no-playlist",
            "--no-progress",
            url,
        ]);

        let output = util::run(command).await?;
        if !output.status.success() {
            return Err(AppError::Command(format!(
                "yt-dlp could not read this URL: {}",
                util::stderr_summary(&output)
            )));
        }

        serde_json::from_slice(&output.stdout).map_err(|error| AppError::Parse {
            what: "yt-dlp metadata".to_string(),
            detail: error.to_string(),
        })
    }

    /// Stream the best permitted video rendition to stdout (no full download).
    ///
    /// Uses `std::process::Command` so its stdout can be handed straight to
    /// `ffmpeg`'s stdin without copying the media through Rust.
    pub fn stream_command(&self, url: &str, max_height: u32) -> std::process::Command {
        let mut command = std::process::Command::new(&self.binary);
        command
            .arg("-f")
            .arg(format!(
                "bv*[height<={max_height}][vcodec!*=none]/b[height<={max_height}]/b"
            ))
            .args(["--no-playlist", "--no-progress", "--no-warnings", "-o", "-"])
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Fallback: download the whole file to `destination`.
    pub async fn download(&self, url: &str, destination: &std::path::Path) -> AppResult<()> {
        let mut command = tokio::process::Command::new(&self.binary);
        command
            .args(["-f", "bv*+ba/b", "--no-playlist", "--no-progress"])
            .arg("-o")
            .arg(destination)
            .arg(url);

        let output = util::run(command).await?;
        if !output.status.success() {
            return Err(AppError::Command(format!(
                "yt-dlp download failed: {}",
                util::stderr_summary(&output)
            )));
        }
        Ok(())
    }
}

/// Validate a YouTube URL and pull out the 11-character video id.
pub fn parse_youtube_id(raw: &str) -> AppResult<String> {
    let raw = raw.trim();
    let parsed = Url::parse(raw).map_err(|_| AppError::Unsupported("that is not a valid URL".into()))?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::Unsupported("the URL must start with https://".into()));
    }

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();

    let candidate = if host == "youtu.be" {
        parsed
            .path_segments()
            .and_then(|mut segments| segments.next())
            .map(str::to_string)
    } else if host == "youtube.com" || host.ends_with(".youtube.com") {
        match parsed.path() {
            "/watch" => parsed
                .query_pairs()
                .find(|(key, _)| key == "v")
                .map(|(_, value)| value.into_owned()),
            path if path.starts_with("/shorts/")
                || path.starts_with("/embed/")
                || path.starts_with("/live/")
                || path.starts_with("/v/") =>
            {
                parsed
                    .path_segments()
                    .and_then(|mut segments| segments.nth(1))
                    .map(str::to_string)
            }
            _ => None,
        }
    } else {
        return Err(AppError::Unsupported(
            "only YouTube links are supported for online import".into(),
        ));
    };

    match candidate {
        Some(id) if is_video_id(&id) => Ok(id),
        _ => Err(AppError::Unsupported(
            "could not find a video id in that YouTube link".into(),
        )),
    }
}

fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::parse_youtube_id;

    #[test]
    fn accepts_common_youtube_shapes() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?v=dQw4w9WgXcQ&t=42s",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ",
        ] {
            assert_eq!(parse_youtube_id(url).unwrap(), "dQw4w9WgXcQ", "{url}");
        }
    }

    #[test]
    fn rejects_other_hosts_and_bad_ids() {
        assert!(parse_youtube_id("https://vimeo.com/12345").is_err());
        assert!(parse_youtube_id("https://www.youtube.com/watch?v=short").is_err());
        assert!(parse_youtube_id("not a url").is_err());
    }
}
