use tauri::AppHandle;

use crate::commands::video_info::{self, Capabilities};
use crate::error::{AppError, AppResult};
use crate::setup;

/// Install a missing tool into tutoX's managed folder (or via the system
/// package manager for Tesseract), then return fresh capabilities.
#[tauri::command]
pub async fn install_tool(app: AppHandle, tool: String) -> AppResult<Capabilities> {
    match tool.as_str() {
        "ffmpeg" => setup::install_ffmpeg(&app).await?,
        "yt-dlp" => setup::install_ytdlp(&app).await?,
        "tesseract" => setup::install_tesseract(&app).await?,
        "ollama" => setup::install_ollama(&app).await?,
        other => {
            return Err(AppError::Unsupported(format!(
                "unknown setup tool: {other}"
            )))
        }
    }
    Ok(video_info::collect().await)
}

#[tauri::command]
pub async fn start_ollama(app: AppHandle) -> AppResult<Capabilities> {
    setup::start_ollama(&app).await?;
    Ok(video_info::collect().await)
}

#[tauri::command]
pub async fn set_ollama_model(model: String) -> AppResult<Capabilities> {
    setup::save_model(&model)?;
    Ok(video_info::collect().await)
}

#[tauri::command]
pub async fn pull_ollama_model(app: AppHandle, model: String) -> AppResult<Capabilities> {
    setup::pull_model(&app, &model).await?;
    Ok(video_info::collect().await)
}

#[tauri::command]
pub async fn open_external(url: String) -> AppResult<()> {
    setup::open_url(&url)
}
