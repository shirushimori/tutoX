use crate::error::AppResult;
use crate::video::metadata;
use crate::video::VideoSource;

/// Turn a YouTube URL into the shared `VideoSource`.
#[tauri::command]
pub async fn probe_video_url(url: String) -> AppResult<VideoSource> {
    metadata::probe_youtube(url.trim()).await
}
