use serde::Serialize;

use crate::processing::llm::{self, LlmConfig, OllamaClient};
use crate::util;
use crate::video::downloader::YtDlp;

/// Which optional tools are available on this machine.
#[derive(Debug, Clone, Serialize)]
pub struct Capabilities {
    pub ffmpeg: bool,
    pub ffprobe: bool,
    pub yt_dlp: bool,
    pub yt_dlp_path: Option<String>,
    pub tesseract: bool,
    /// The Ollama server answered `/api/tags`.
    pub ollama: bool,
    /// An `ollama` executable is available (it may not be running yet).
    pub ollama_installed: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    /// Models currently installed in Ollama.
    pub ollama_models: Vec<String>,
    /// Whether the selected model is present in `ollama_models`.
    pub ollama_model_ready: bool,
    /// Folder where tutoX installs its own copies of tools.
    pub managed_bin_dir: String,
}

pub async fn collect() -> Capabilities {
    let config = LlmConfig::from_env();
    let client = OllamaClient::new(config.clone());
    let installed_models = client.installed_models().await;
    let ollama = installed_models.is_some();
    let ollama_models = installed_models.unwrap_or_default();
    let ollama_model_ready = llm::model_is_installed(&config.model, &ollama_models);
    let ollama_installed = util::locate_binary("ollama").is_some() || ollama;
    let yt_dlp_path = YtDlp::locate()
        .ok()
        .map(|yt_dlp| yt_dlp.binary.to_string_lossy().to_string());

    Capabilities {
        ffmpeg: util::locate_binary("ffmpeg").is_some(),
        ffprobe: util::locate_binary("ffprobe").is_some(),
        yt_dlp: yt_dlp_path.is_some(),
        yt_dlp_path,
        tesseract: util::locate_binary("tesseract").is_some(),
        ollama,
        ollama_installed,
        ollama_url: config.base_url,
        ollama_model: config.model,
        ollama_models,
        ollama_model_ready,
        managed_bin_dir: util::bin_dir().to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub async fn capabilities() -> Capabilities {
    collect().await
}
