use tauri::AppHandle;

use crate::error::AppResult;
use crate::processing::pipeline::{self, PipelineOptions, PipelineReport};
use crate::video::VideoSource;

/// Run the shared frame pipeline on any `VideoSource`.
#[tauri::command]
pub async fn run_pipeline(
    app: AppHandle,
    source: VideoSource,
    options: Option<PipelineOptions>,
) -> AppResult<PipelineReport> {
    pipeline::run(&app, &source, options.unwrap_or_default()).await
}
