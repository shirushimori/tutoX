use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::error::AppResult;
use crate::processing::code_merger::{self, MergedCode};
use crate::processing::llm::{LlmConfig, OllamaClient};
use crate::processing::ocr;
use crate::video::frame_extractor::{self, FrameOptions};
use crate::video::VideoSource;

pub const PROGRESS_EVENT: &str = "pipeline://progress";

const FRAME_PROMPT: &str = "\
You are helping turn a coding tutorial video into working code.
Look at this single video frame and reply in this exact shape:

DESCRIPTION: one or two sentences about what is happening (which tool, file or panel is shown).
CODE: if source code is clearly visible, transcribe it exactly inside a fenced code block with the language tag. If the code is cut off or unreadable, transcribe only what is legible. If no code is visible, write CODE: none.

Do not invent code that is not visible. Do not add commentary outside those two sections.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PipelineOptions {
    pub frames: FrameOptions,
    pub use_llm: bool,
}

impl Default for PipelineOptions {
    fn default() -> Self {
        Self {
            frames: FrameOptions::default(),
            use_llm: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FrameAnalysis {
    pub index: usize,
    pub timestamp_secs: f64,
    pub path: String,
    pub ocr_text: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PipelineReport {
    pub source_id: String,
    pub frames: Vec<FrameAnalysis>,
    pub code: MergedCode,
    pub ocr_engine: Option<String>,
    pub llm_model: Option<String>,
    pub warnings: Vec<String>,
    pub elapsed_ms: u64,
    pub extraction_mode: String,
}

/// Frame detection -> OCR -> local LLM -> merged code.
pub async fn run(
    app: &AppHandle,
    source: &VideoSource,
    options: PipelineOptions,
) -> AppResult<PipelineReport> {
    let started = Instant::now();
    let emit = |progress: Progress| {
        let _ = app.emit(PROGRESS_EVENT, progress);
    };

    emit(Progress {
        stage: "extracting".to_string(),
        current: 0,
        total: 0,
        message: "Detecting scene changes and extracting frames…".to_string(),
    });

    let extraction = frame_extractor::extract(source, &options.frames).await?;
    let total = extraction.frames.len();

    let mut warnings: Vec<String> = Vec::new();

    let ocr_available = ocr::is_available();
    if !ocr_available {
        warnings.push("Tesseract is not installed, so OCR was skipped.".to_string());
    }

    let llm_config = LlmConfig::from_env();
    let llm = OllamaClient::new(llm_config.clone());
    let llm_available = options.use_llm && llm.is_available().await;
    if options.use_llm && !llm_available {
        warnings.push(format!(
            "No local LLM answered at {} (model {}). Frame descriptions were skipped.",
            llm_config.base_url, llm_config.model
        ));
    }

    let mut analyses = Vec::with_capacity(total);
    let mut samples: Vec<(usize, String)> = Vec::new();
    let mut ocr_engine = None;

    for frame in &extraction.frames {
        emit(Progress {
            stage: "analyzing".to_string(),
            current: frame.index,
            total,
            message: format!("Analyzing frame {} of {}", frame.index + 1, total),
        });

        let path = Path::new(&frame.path);

        let ocr_text = if ocr_available {
            let outcome = ocr::recognize(path).await;
            ocr_engine = Some(outcome.engine);
            if let Some(error) = outcome.error {
                push_warning(&mut warnings, format!("OCR failed on frame {}: {error}", frame.index + 1));
            }
            (!outcome.text.is_empty()).then_some(outcome.text)
        } else {
            None
        };

        let description = if llm_available {
            match llm.analyze_frame(path, FRAME_PROMPT).await {
                Ok(text) if !text.is_empty() => {
                    samples.push((frame.index, text.clone()));
                    Some(text)
                }
                Ok(_) => None,
                Err(error) => {
                    push_warning(&mut warnings, format!("LLM failed on frame {}: {error}", frame.index + 1));
                    None
                }
            }
        } else {
            None
        };

        analyses.push(FrameAnalysis {
            index: frame.index,
            timestamp_secs: frame.timestamp_secs,
            path: frame.path.clone(),
            ocr_text,
            description,
        });
    }

    emit(Progress {
        stage: "merging".to_string(),
        current: total,
        total,
        message: "Merging extracted code…".to_string(),
    });

    let code = code_merger::merge(&samples);

    emit(Progress {
        stage: "done".to_string(),
        current: total,
        total,
        message: format!("Done — {} frames, {} code blocks.", total, code.blocks.len()),
    });

    Ok(PipelineReport {
        source_id: source.id.clone(),
        frames: analyses,
        code,
        ocr_engine,
        llm_model: llm_available.then(|| llm_config.model.clone()),
        warnings,
        elapsed_ms: started.elapsed().as_millis() as u64,
        extraction_mode: extraction.mode,
    })
}

fn push_warning(warnings: &mut Vec<String>, message: String) {
    // Keep the report readable when every frame fails the same way.
    if warnings.len() < 12 && !warnings.contains(&message) {
        warnings.push(message);
    }
}
