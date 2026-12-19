use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Connection settings for a local Ollama instance.
///
/// Override with `TUTOX_OLLAMA_URL` and `TUTOX_OLLAMA_MODEL`.
#[derive(Debug, Clone, Serialize)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
}

impl LlmConfig {
    pub fn from_env() -> Self {
        let model = std::env::var("TUTOX_OLLAMA_MODEL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(crate::setup::configured_model)
            .unwrap_or_else(|| "qwen2.5vl:7b".to_string());
        Self {
            base_url: std::env::var("TUTOX_OLLAMA_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string())
                .trim_end_matches('/')
                .to_string(),
            model,
        }
    }
}

/// Ollama reports tags like `qwen2.5vl:7b`; treat a bare name as `:latest`.
pub fn normalize_model(name: &str) -> String {
    let name = name.trim();
    if name.contains(':') {
        name.to_string()
    } else {
        format!("{name}:latest")
    }
}

pub fn model_is_installed(wanted: &str, installed: &[String]) -> bool {
    let wanted = normalize_model(wanted);
    installed
        .iter()
        .any(|model| normalize_model(model) == wanted)
}

#[derive(Clone)]
pub struct OllamaClient {
    http: reqwest::Client,
    pub config: LlmConfig,
}

impl OllamaClient {
    pub fn new(config: LlmConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(240))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http, config }
    }

    /// Models currently present in the local Ollama instance, or `None` when
    /// the server is offline.
    pub async fn installed_models(&self) -> Option<Vec<String>> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(1500))
            .build()
            .ok()?;
        let url = format!("{}/api/tags", self.config.base_url);
        let response = client.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }

        #[derive(Deserialize, Default)]
        struct TagModel {
            name: Option<String>,
            model: Option<String>,
        }
        #[derive(Deserialize, Default)]
        struct TagsResponse {
            #[serde(default)]
            models: Vec<TagModel>,
        }

        let parsed: TagsResponse = response.json().await.ok()?;
        Some(
            parsed
                .models
                .into_iter()
                .filter_map(|model| model.name.or(model.model))
                .filter(|name| !name.trim().is_empty())
                .collect(),
        )
    }

    /// Fast check so the pipeline can skip the LLM stage cleanly.
    pub async fn is_available(&self) -> bool {
        self.installed_models().await.is_some()
    }

    /// Send one frame to a vision model through Ollama's `/api/generate`.
    pub async fn analyze_frame(&self, image: &Path, prompt: &str) -> AppResult<String> {
        let bytes = tokio::fs::read(image).await?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);

        let body = serde_json::json!({
            "model": self.config.model,
            "prompt": prompt,
            "images": [encoded],
            "stream": false,
            "options": { "temperature": 0.1 }
        });

        let url = format!("{}/api/generate", self.config.base_url);
        let response = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|error| AppError::Command(format!("local LLM request failed: {error}")))?;

        if !response.status().is_success() {
            let status = response.status();
            let detail = response.text().await.unwrap_or_default();
            return Err(AppError::Command(format!(
                "local LLM returned {status}: {}",
                detail.chars().take(240).collect::<String>()
            )));
        }

        #[derive(Deserialize)]
        struct GenerateResponse {
            #[serde(default)]
            response: String,
        }

        let parsed: GenerateResponse = response.json().await.map_err(|error| AppError::Parse {
            what: "Ollama response".to_string(),
            detail: error.to_string(),
        })?;
        Ok(parsed.response.trim().to_string())
    }
}
