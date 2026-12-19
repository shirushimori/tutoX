use std::path::Path;

use serde::Serialize;

use crate::util;

/// Result of running OCR on a single frame.
#[derive(Debug, Clone, Serialize)]
pub struct OcrOutcome {
    pub engine: String,
    pub available: bool,
    pub text: String,
    pub error: Option<String>,
}

/// OCR is delegated to the Tesseract CLI so no native library is required
/// at build time. When Tesseract is missing, frames still flow through the
/// pipeline and the UI just reports that OCR was skipped.
pub fn is_available() -> bool {
    util::locate_binary("tesseract").is_some()
}

pub async fn recognize(path: &Path) -> OcrOutcome {
    if !is_available() {
        return OcrOutcome {
            engine: "tesseract".to_string(),
            available: false,
            text: String::new(),
            error: Some("tesseract is not installed".to_string()),
        };
    }

    let mut command = tokio::process::Command::new(util::binary("tesseract"));
    command
        .arg(path)
        .args(["stdout", "--psm", "6"])
        .stdin(std::process::Stdio::null());

    match command.output().await {
        Ok(output) if output.status.success() => OcrOutcome {
            engine: "tesseract".to_string(),
            available: true,
            text: clean(&String::from_utf8_lossy(&output.stdout)),
            error: None,
        },
        Ok(output) => OcrOutcome {
            engine: "tesseract".to_string(),
            available: true,
            text: String::new(),
            error: Some(util::stderr_summary(&output)),
        },
        Err(error) => OcrOutcome {
            engine: "tesseract".to_string(),
            available: false,
            text: String::new(),
            error: Some(error.to_string()),
        },
    }
}

fn clean(raw: &str) -> String {
    raw.lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
