use std::path::Path;

use crate::error::AppResult;
use crate::video::frame_extractor::{self, Extraction, FrameOptions};
use crate::video::metadata;
use crate::video::VideoSource;

/// Turn a local file path into the shared `VideoSource`.
#[tauri::command]
pub async fn probe_local_video(path: String) -> AppResult<VideoSource> {
    metadata::probe_local(Path::new(&path)).await
}

/// Frame detection + extraction only (no OCR / LLM). Handy for previews.
#[tauri::command]
pub async fn extract_frames(
    source: VideoSource,
    options: Option<FrameOptions>,
) -> AppResult<Extraction> {
    frame_extractor::extract(&source, &options.unwrap_or_default()).await
}
