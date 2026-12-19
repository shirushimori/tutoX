use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::error::{AppError, AppResult};
use crate::processing::llm::{LlmConfig, OllamaClient};
use crate::util;

pub const SETUP_EVENT: &str = "setup://progress";

#[derive(Debug, Clone, Serialize)]
pub struct SetupProgress {
    pub tool: String,
    pub stage: String,
    pub message: String,
    pub percent: Option<f64>,
}

fn emit(
    app: &AppHandle,
    tool: &str,
    stage: &str,
    message: impl Into<String>,
    percent: Option<f64>,
) {
    let _ = app.emit(
        SETUP_EVENT,
        SetupProgress {
            tool: tool.to_string(),
            stage: stage.to_string(),
            message: message.into(),
            percent,
        },
    );
}

// ---------------------------------------------------------------------------
// Saved settings
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    #[serde(default)]
    ollama_model: Option<String>,
}

fn settings_path() -> PathBuf {
    util::data_dir().join("settings.json")
}

fn read_settings() -> Settings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Model picked in the UI, unless overridden by `TUTOX_OLLAMA_MODEL`.
pub fn configured_model() -> Option<String> {
    read_settings()
        .ollama_model
        .map(|model| model.trim().to_string())
        .filter(|model| !model.is_empty())
}

pub fn validate_model(raw: &str) -> AppResult<String> {
    let model = raw.trim();
    if model.is_empty() {
        return Err(AppError::Unsupported("Choose a model name first.".to_string()));
    }
    if model.len() > 120
        || !model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-' | '/'))
    {
        return Err(AppError::Unsupported(
            "Model names can only contain letters, digits, '.', '_', ':', '-' and '/'.".to_string(),
        ));
    }
    Ok(model.to_string())
}

/// Persist the chosen Ollama model in tutoX's settings file.
pub fn save_model(raw: &str) -> AppResult<String> {
    let model = validate_model(raw)?;
    let dir = util::data_dir();
    std::fs::create_dir_all(&dir)?;
    let mut settings = read_settings();
    settings.ollama_model = Some(model.clone());
    let encoded = serde_json::to_vec_pretty(&settings).map_err(|error| AppError::Parse {
        what: "settings".to_string(),
        detail: error.to_string(),
    })?;
    let tmp = dir.join("settings.json.tmp");
    std::fs::write(&tmp, encoded)?;
    let dest = settings_path();
    // Windows does not replace an existing file with `rename`.
    #[cfg(target_os = "windows")]
    {
        if dest.exists() {
            let _ = std::fs::remove_file(&dest);
        }
    }
    std::fs::rename(&tmp, &dest)?;
    Ok(model)
}

// ---------------------------------------------------------------------------
// Small platform / file helpers
// ---------------------------------------------------------------------------

fn exe_name(name: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn progress_label(done: u64, total: Option<u64>) -> String {
    match total {
        Some(total) if total > 0 => format!("{} / {}", human_bytes(done), human_bytes(total)),
        _ => human_bytes(done),
    }
}

fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(format!("tutoX/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| AppError::Command(format!("could not create HTTP client: {error}")))
}

fn temp_setup_dir() -> AppResult<tempfile::TempDir> {
    let tmp = util::data_dir().join("tmp");
    std::fs::create_dir_all(&tmp)?;
    tempfile::Builder::new()
        .prefix("setup-")
        .tempdir_in(&tmp)
        .map_err(Into::into)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions)?;
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> AppResult<()> {
    Ok(())
}

fn install_binary(source: &Path, dest_name: &str) -> AppResult<PathBuf> {
    let bin = util::bin_dir();
    std::fs::create_dir_all(&bin)?;
    let dest = bin.join(dest_name);
    if dest.exists() {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::copy(source, &dest).map_err(|error| {
        AppError::Command(format!("could not install {dest_name}: {error}"))
    })?;
    make_executable(&dest)?;
    Ok(dest)
}

fn find_file(root: &Path, names: &[&str]) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();
        if names.iter().any(|name| file_name.eq_ignore_ascii_case(name)) && path.is_file() {
            return Some(path);
        }
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir {
            if let Some(found) = find_file(&path, names) {
                return Some(found);
            }
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    TarXz,
    TarZst,
    TarGz,
    Zip,
}

async fn extract_archive(
    app: &AppHandle,
    tool: &str,
    archive: &Path,
    dest: &Path,
    kind: ArchiveKind,
) -> AppResult<()> {
    std::fs::create_dir_all(dest)?;
    emit(app, tool, "extract", "Extracting archive…", None);

    let mut command = tokio::process::Command::new("tar");
    match kind {
        ArchiveKind::TarXz => {
            command.arg("-xJf").arg(archive);
        }
        ArchiveKind::TarGz => {
            command.arg("-xzf").arg(archive);
        }
        ArchiveKind::TarZst => {
            command.args(["--zstd", "-xf"]).arg(archive);
        }
        ArchiveKind::Zip => {
            command.arg("-xf").arg(archive);
        }
    }
    command.arg("-C").arg(dest).stdin(Stdio::null());

    let output = util::run(command).await?;
    if !output.status.success() {
        return Err(AppError::Command(format!(
            "could not extract the downloaded archive: {}",
            util::stderr_summary(&output)
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

async fn download(
    app: &AppHandle,
    tool: &str,
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    label: &str,
    stage: &str,
) -> AppResult<u64> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    emit(app, tool, stage, format!("Connecting to download {label}…"), Some(0.0));
    let mut response = client.get(url).send().await.map_err(|error| {
        AppError::Command(format!("Download failed for {label}: {error}"))
    })?;
    if !response.status().is_success() {
        return Err(AppError::Command(format!(
            "Download failed for {label}: HTTP {}",
            response.status()
        )));
    }

    let total = response.content_length();
    let mut file = tokio::fs::File::create(dest).await?;
    let mut done: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut last_sent_percent = -1.0_f64;

    while let Some(chunk) = response.chunk().await.map_err(|error| {
        AppError::Command(format!("Download interrupted for {label}: {error}"))
    })? {
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;

        let percent = total
            .filter(|total| *total > 0)
            .map(|total| (done as f64 / total as f64 * 100.0).min(100.0));
        let percent_due = percent
            .map(|value| last_sent_percent < 0.0 || value - last_sent_percent >= 1.0)
            .unwrap_or(false);
        if last_emit.elapsed() >= Duration::from_millis(250) || percent_due {
            if let Some(value) = percent {
                last_sent_percent = value;
            }
            last_emit = Instant::now();
            emit(
                app,
                tool,
                stage,
                format!("Downloading {label} — {}", progress_label(done, total)),
                percent,
            );
        }
    }

    file.flush().await?;
    drop(file);

    emit(
        app,
        tool,
        stage,
        format!("Downloaded {label} ({})", human_bytes(done)),
        Some(100.0),
    );
    Ok(done)
}

// ---------------------------------------------------------------------------
// yt-dlp (nightly)
// ---------------------------------------------------------------------------

pub async fn install_ytdlp(app: &AppHandle) -> AppResult<()> {
    let tool = "yt-dlp";
    let asset = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "yt-dlp_linux",
        ("linux", "aarch64") => "yt-dlp_linux_aarch64",
        ("linux", "arm") => "yt-dlp_linux_armv7l",
        ("macos", _) => "yt-dlp_macos",
        ("windows", "x86_64") => "yt-dlp.exe",
        ("windows", "aarch64") => "yt-dlp_arm64.exe",
        ("windows", "x86") => "yt-dlp_x86.exe",
        _ => {
            return Err(AppError::Unsupported(
                "Automatic yt-dlp install is not available on this platform; use the GitHub page."
                    .to_string(),
            ))
        }
    };

    let url = format!(
        "https://github.com/yt-dlp/yt-dlp-nightly-builds/releases/latest/download/{asset}"
    );
    let client = http_client()?;
    let temp = temp_setup_dir()?;
    let download_path = temp.path().join(exe_name("yt-dlp"));

    emit(
        app,
        tool,
        "prepare",
        "Fetching the latest yt-dlp nightly build from GitHub…",
        None,
    );
    download(
        app,
        tool,
        &client,
        &url,
        &download_path,
        "yt-dlp nightly",
        "download",
    )
    .await?;

    emit(app, tool, "install", "Installing yt-dlp into tutoX…", None);
    let installed = install_binary(&download_path, &exe_name("yt-dlp"))?;

    match tokio::process::Command::new(&installed)
        .arg("--version")
        .output()
        .await
    {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
            emit(
                app,
                tool,
                "done",
                format!("yt-dlp {version} installed."),
                Some(100.0),
            );
            Ok(())
        }
        Ok(output) => {
            let _ = std::fs::remove_file(&installed);
            Err(AppError::Command(format!(
                "yt-dlp was downloaded but could not run: {}",
                util::stderr_summary(&output)
            )))
        }
        Err(error) => {
            let _ = std::fs::remove_file(&installed);
            Err(AppError::Command(format!(
                "yt-dlp was downloaded but could not run: {error}"
            )))
        }
    }
}

// ---------------------------------------------------------------------------
// FFmpeg (stable static build)
// ---------------------------------------------------------------------------

fn ffmpeg_platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux64"),
        ("linux", "aarch64") => Some("linuxarm64"),
        ("windows", "x86_64") => Some("win64"),
        _ => None,
    }
}

fn ffmpeg_fallback_url(platform: &str) -> Option<&'static str> {
    match (platform, cfg!(target_os = "windows")) {
        ("linux64", false) => Some(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz",
        ),
        ("linuxarm64", false) => Some(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linuxarm64-gpl-9.1.tar.xz",
        ),
        ("win64", true) => Some(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-win64-gpl-9.1.zip",
        ),
        ("win64", false) => Some(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-win64-gpl-9.1.zip",
        ),
        ("linux64", true) => Some(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz",
        ),
        ("linuxarm64", true) => Some(
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linuxarm64-gpl-9.1.tar.xz",
        ),
        _ => None,
    }
}

async fn resolve_ffmpeg_stable_url(
    client: &reqwest::Client,
    platform: &str,
) -> AppResult<String> {
    let api = client
        .get("https://api.github.com/repos/FFmpeg-Builds/FFmpeg-Builds/releases/latest")
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await;

    if let Ok(response) = api {
        if response.status().is_success() {
            if let Ok(json) = response.json::<serde_json::Value>().await {
                if let Some(assets) = json["assets"].as_array() {
                    let marker = format!("-latest-{platform}-gpl-");
                    let extension = if cfg!(target_os = "windows") {
                        ".zip"
                    } else {
                        ".tar.xz"
                    };
                    let mut best: Option<(u64, String)> = None;

                    for asset in assets {
                        let Some(name) = asset["name"].as_str() else {
                            continue;
                        };
                        let Some(url) = asset["browser_download_url"].as_str() else {
                            continue;
                        };
                        if !name.starts_with("ffmpeg-n")
                            || name.contains("shared")
                            || !name.contains(&marker)
                            || !name.ends_with(extension)
                        {
                            continue;
                        }
                        let version = name["ffmpeg-n".len()..]
                            .split("-latest")
                            .next()
                            .unwrap_or_default();
                        let key = version
                            .split('.')
                            .filter_map(|part| part.parse::<u64>().ok())
                            .fold(0_u64, |acc, part| acc.saturating_mul(1000) + part);
                        if best.as_ref().map(|(k, _)| key > *k).unwrap_or(true) {
                            best = Some((key, url.to_string()));
                        }
                    }

                    if let Some((_, url)) = best {
                        return Ok(url);
                    }
                }
            }
        }
    }

    ffmpeg_fallback_url(platform)
        .map(str::to_string)
        .ok_or_else(|| {
            AppError::Command(
                "Could not find a stable FFmpeg build for this platform. Use the download page."
                    .to_string(),
            )
        })
}

pub async fn install_ffmpeg(app: &AppHandle) -> AppResult<()> {
    let tool = "ffmpeg";
    let client = http_client()?;
    let temp = temp_setup_dir()?;

    if cfg!(target_os = "macos") {
        for (binary, url) in [
            ("ffmpeg", "https://evermeet.cx/ffmpeg/getrelease/zip"),
            ("ffprobe", "https://evermeet.cx/ffmpeg/getrelease/ffprobe/zip"),
        ] {
            let archive = temp.path().join(format!("{binary}.zip"));
            download(
                app,
                tool,
                &client,
                url,
                &archive,
                &format!("{binary} stable"),
                "download",
            )
            .await?;
            let extract_dir = temp.path().join(format!("extract-{binary}"));
            extract_archive(app, tool, &archive, &extract_dir, ArchiveKind::Zip).await?;
            let found = find_file(&extract_dir, &[binary]).ok_or_else(|| {
                AppError::Command(format!("The FFmpeg archive did not contain {binary}."))
            })?;
            install_binary(&found, binary)?;
        }
        emit(app, tool, "done", "FFmpeg and ffprobe installed.", Some(100.0));
        return Ok(());
    }

    let platform = ffmpeg_platform().ok_or_else(|| {
        AppError::Unsupported(
            "Automatic FFmpeg install is not available on this platform; use the download page."
                .to_string(),
        )
    })?;

    emit(
        app,
        tool,
        "prepare",
        "Looking up the latest stable FFmpeg build…",
        None,
    );
    let url = resolve_ffmpeg_stable_url(&client, platform).await?;
    let kind = if cfg!(target_os = "windows") {
        ArchiveKind::Zip
    } else {
        ArchiveKind::TarXz
    };
    let archive_name = if kind == ArchiveKind::Zip {
        "ffmpeg.zip"
    } else {
        "ffmpeg.tar.xz"
    };
    let archive = temp.path().join(archive_name);

    download(
        app,
        tool,
        &client,
        &url,
        &archive,
        "FFmpeg stable",
        "download",
    )
    .await?;

    let extract_dir = temp.path().join("extract");
    extract_archive(app, tool, &archive, &extract_dir, kind).await?;

    emit(
        app,
        tool,
        "install",
        "Installing ffmpeg and ffprobe into tutoX…",
        None,
    );
    let ffmpeg_name = exe_name("ffmpeg");
    let ffprobe_name = exe_name("ffprobe");
    let ffmpeg = find_file(&extract_dir, &[&ffmpeg_name]).ok_or_else(|| {
        AppError::Command("The FFmpeg archive did not contain ffmpeg.".to_string())
    })?;
    let ffprobe = find_file(&extract_dir, &[&ffprobe_name]).ok_or_else(|| {
        AppError::Command("The FFmpeg archive did not contain ffprobe.".to_string())
    })?;
    install_binary(&ffmpeg, &ffmpeg_name)?;
    install_binary(&ffprobe, &ffprobe_name)?;

    emit(
        app,
        tool,
        "done",
        "FFmpeg and ffprobe installed.",
        Some(100.0),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Tesseract (system package manager)
// ---------------------------------------------------------------------------

struct PackageManager {
    program: &'static str,
    args: &'static [&'static str],
    manual: &'static str,
}

fn linux_package_manager() -> Option<PackageManager> {
    if util::locate_binary("dnf").is_some() {
        return Some(PackageManager {
            program: "dnf",
            args: &["install", "-y", "tesseract"],
            manual: "sudo dnf install -y tesseract",
        });
    }
    if util::locate_binary("apt-get").is_some() {
        return Some(PackageManager {
            program: "apt-get",
            args: &["install", "-y", "tesseract-ocr"],
            manual: "sudo apt-get install -y tesseract-ocr",
        });
    }
    if util::locate_binary("pacman").is_some() {
        return Some(PackageManager {
            program: "pacman",
            args: &["-S", "--noconfirm", "tesseract", "tesseract-data-eng"],
            manual: "sudo pacman -S --noconfirm tesseract tesseract-data-eng",
        });
    }
    if util::locate_binary("zypper").is_some() {
        return Some(PackageManager {
            program: "zypper",
            args: &["--non-interactive", "install", "tesseract-ocr"],
            manual: "sudo zypper --non-interactive install tesseract-ocr",
        });
    }
    if util::locate_binary("apk").is_some() {
        return Some(PackageManager {
            program: "apk",
            args: &["add", "tesseract-ocr"],
            manual: "sudo apk add tesseract-ocr",
        });
    }
    None
}

async fn run_streaming(
    app: &AppHandle,
    tool: &str,
    mut command: tokio::process::Command,
    stage: &str,
) -> AppResult<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let program = command.as_std().get_program().to_string_lossy().to_string();
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::MissingDependency(program.clone())
        } else {
            AppError::Io(error)
        }
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let out_app = app.clone();
    let out_tool = tool.to_string();
    let out_stage = stage.to_string();
    let out_task = tokio::spawn(async move {
        let mut last = String::new();
        if let Some(stdout) = stdout {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let text = line.trim().to_string();
                if !text.is_empty() && text != last {
                    last = text.clone();
                    emit(&out_app, &out_tool, &out_stage, text, None);
                }
            }
        }
    });

    let err_app = app.clone();
    let err_tool = tool.to_string();
    let err_stage = stage.to_string();
    let err_task = tokio::spawn(async move {
        let mut tail: Vec<String> = Vec::new();
        if let Some(stderr) = stderr {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let text = line.trim().to_string();
                if text.is_empty() {
                    continue;
                }
                tail.push(text.clone());
                if tail.len() > 8 {
                    tail.remove(0);
                }
                emit(&err_app, &err_tool, &err_stage, text, None);
            }
        }
        tail
    });

    let status = child.wait().await?;
    let _ = out_task.await;
    let tail = err_task.await.unwrap_or_default();

    if !status.success() {
        let detail = if tail.is_empty() {
            format!("command exited with {status}")
        } else {
            tail.join(" | ")
        };
        return Err(AppError::Command(format!(
            "Package manager failed: {detail}"
        )));
    }
    Ok(())
}

pub async fn install_tesseract(app: &AppHandle) -> AppResult<()> {
    let tool = "tesseract";
    if util::locate_binary("tesseract").is_some() {
        emit(app, tool, "done", "Tesseract is already installed.", Some(100.0));
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        let Some(brew) = util::locate_binary("brew") else {
            return Err(AppError::Unsupported(
                "Homebrew was not found. Install Tesseract from the link below or run: brew install tesseract".to_string(),
            ));
        };
        emit(app, tool, "install", "Installing Tesseract with Homebrew…", None);
        let mut command = tokio::process::Command::new(brew);
        command.args(["install", "tesseract"]);
        run_streaming(app, tool, command, "install").await?;
    }

    #[cfg(target_os = "windows")]
    {
        let Some(winget) = util::locate_binary("winget") else {
            return Err(AppError::Unsupported(
                "winget was not found. Install Tesseract from the link below or with the UB-Mannheim installer.".to_string(),
            ));
        };
        emit(app, tool, "install", "Installing Tesseract with winget…", None);
        let mut command = tokio::process::Command::new(winget);
        command.args([
            "install",
            "-e",
            "--id",
            "UB-Mannheim.TesseractOCR",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ]);
        run_streaming(app, tool, command, "install").await?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let manager = linux_package_manager().ok_or_else(|| {
            AppError::Unsupported(
                "No supported package manager (dnf, apt-get, pacman, zypper, apk) was found. Install Tesseract from the link below.".to_string(),
            )
        })?;
        let manager_path = util::locate_binary(manager.program)
            .unwrap_or_else(|| PathBuf::from(manager.program));

        let command = if let Some(pkexec) = util::locate_binary("pkexec") {
            let mut command = tokio::process::Command::new(pkexec);
            command.arg(&manager_path).args(manager.args);
            command
        } else if let Some(sudo) = util::locate_binary("sudo") {
            let mut command = tokio::process::Command::new(sudo);
            command.arg("-n").arg(&manager_path).args(manager.args);
            command
        } else {
            return Err(AppError::Unsupported(format!(
                "Installing Tesseract needs administrator rights. Run this in a terminal: {}",
                manager.manual
            )));
        };

        emit(
            app,
            tool,
            "install",
            "Installing Tesseract with your system package manager (you may be asked for your password)…",
            None,
        );
        if let Err(error) = run_streaming(app, tool, command, "install").await {
            return Err(AppError::Command(format!(
                "{error} — you can also run this in a terminal: {}",
                manager.manual
            )));
        }
    }

    if util::locate_binary("tesseract").is_none() {
        return Err(AppError::Command(
            "The installer finished but tesseract is still not on PATH. You may need to reopen the app."
                .to_string(),
        ));
    }

    emit(app, tool, "done", "Tesseract installed.", Some(100.0));
    Ok(())
}

// ---------------------------------------------------------------------------
// Ollama + models
// ---------------------------------------------------------------------------

fn ollama_asset() -> Option<(&'static str, ArchiveKind)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some(("ollama-linux-amd64.tar.zst", ArchiveKind::TarZst)),
        ("linux", "aarch64") => Some(("ollama-linux-arm64.tar.zst", ArchiveKind::TarZst)),
        ("macos", _) => Some(("ollama-darwin.tgz", ArchiveKind::TarGz)),
        ("windows", "x86_64") => Some(("ollama-windows-amd64.zip", ArchiveKind::Zip)),
        ("windows", "aarch64") => Some(("ollama-windows-arm64.zip", ArchiveKind::Zip)),
        _ => None,
    }
}

pub async fn install_ollama(app: &AppHandle) -> AppResult<()> {
    let tool = "ollama";
    let (asset, kind) = ollama_asset().ok_or_else(|| {
        AppError::Unsupported(
            "Automatic Ollama install is not available on this platform; use the GitHub releases page."
                .to_string(),
        )
    })?;

    let url = format!("https://github.com/ollama/ollama/releases/latest/download/{asset}");
    let client = http_client()?;
    let temp = temp_setup_dir()?;
    let archive = temp.path().join(asset);

    emit(
        app,
        tool,
        "prepare",
        "Preparing the Ollama download (about 1.8 GB on Linux)…",
        None,
    );
    download(app, tool, &client, &url, &archive, "Ollama", "download").await?;

    let data = util::data_dir();
    std::fs::create_dir_all(&data)?;
    emit(
        app,
        tool,
        "extract",
        "Extracting Ollama into tutoX's local folder…",
        None,
    );
    extract_archive(app, tool, &archive, &data, kind).await?;

    let binary_name = exe_name("ollama");
    let target = util::bin_dir().join(&binary_name);
    if !target.is_file() {
        let found = find_file(&data, &[&binary_name]).ok_or_else(|| {
            AppError::Command("The Ollama archive did not contain the ollama binary.".to_string())
        })?;
        if found != target {
            install_binary(&found, &binary_name)?;
        }
    }
    make_executable(&target)?;

    emit(app, tool, "start", "Starting the local Ollama server…", None);
    match start_ollama_inner(app, tool).await {
        Ok(()) => emit(
            app,
            tool,
            "done",
            "Ollama installed and running.",
            Some(100.0),
        ),
        Err(_) => emit(
            app,
            tool,
            "done",
            "Ollama installed. Start the server from Setup to finish.",
            Some(100.0),
        ),
    }
    Ok(())
}

pub async fn start_ollama(app: &AppHandle) -> AppResult<()> {
    start_ollama_inner(app, "ollama").await
}

async fn start_ollama_inner(app: &AppHandle, tool: &str) -> AppResult<()> {
    let config = LlmConfig::from_env();
    let client = OllamaClient::new(config.clone());
    if client.is_available().await {
        emit(app, tool, "done", "Ollama is already running.", Some(100.0));
        return Ok(());
    }

    let binary = util::locate_binary("ollama")
        .ok_or_else(|| AppError::MissingDependency("ollama".to_string()))?;
    let host = config
        .base_url
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_string();

    let mut command = std::process::Command::new(&binary);
    command
        .arg("serve")
        .env("OLLAMA_HOST", &host)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
        .spawn()
        .map_err(|error| AppError::Command(format!("could not start Ollama: {error}")))?;

    emit(app, tool, "start", "Waiting for the Ollama server…", None);
    for _ in 0..24 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if client.is_available().await {
            emit(app, tool, "done", "Ollama server is running.", Some(100.0));
            return Ok(());
        }
    }

    Err(AppError::Command(
        "Ollama was installed but the local server did not respond in time. Try starting it again from Setup."
            .to_string(),
    ))
}

#[derive(Debug, Deserialize)]
struct PullEvent {
    status: Option<String>,
    total: Option<u64>,
    completed: Option<u64>,
    error: Option<String>,
}

fn handle_pull_line(app: &AppHandle, tool: &str, line: &str, model: &str) -> AppResult<()> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(());
    }
    let Ok(event) = serde_json::from_str::<PullEvent>(line) else {
        return Ok(());
    };
    if let Some(error) = event.error {
        return Err(AppError::Command(format!(
            "Ollama could not download {model}: {error}"
        )));
    }
    let status = event
        .status
        .unwrap_or_else(|| "Downloading model".to_string());
    let percent = match (event.completed, event.total) {
        (Some(completed), Some(total)) if total > 0 => {
            Some((completed as f64 / total as f64 * 100.0).min(100.0))
        }
        _ => None,
    };
    let message = match (event.completed, event.total) {
        (Some(completed), Some(total)) if total > 0 => {
            format!("{status} — {}", progress_label(completed, Some(total)))
        }
        _ => status,
    };
    emit(app, tool, "download", message, percent);
    Ok(())
}

pub async fn pull_model(app: &AppHandle, model: &str) -> AppResult<()> {
    let tool = "ollama-model";
    let model = validate_model(model)?;
    let config = LlmConfig::from_env();
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|error| AppError::Command(format!("could not create HTTP client: {error}")))?;

    emit(
        app,
        tool,
        "prepare",
        format!("Requesting {model} from Ollama…"),
        None,
    );

    let url = format!("{}/api/pull", config.base_url);
    let response = client
        .post(&url)
        .json(&serde_json::json!({ "model": model, "stream": true }))
        .send()
        .await
        .map_err(|error| {
            AppError::Command(format!(
                "Could not reach Ollama at {} — start it from Setup first. ({error})",
                config.base_url
            ))
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let detail = response.text().await.unwrap_or_default();
        return Err(AppError::Command(format!(
            "Ollama returned {status} while pulling {model}: {}",
            detail.chars().take(240).collect::<String>()
        )));
    }

    let mut response = response;
    let mut buffer: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        AppError::Command(format!("Model download interrupted: {error}"))
    })? {
        buffer.extend_from_slice(&chunk);
        while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = buffer.drain(..=position).collect();
            let text = String::from_utf8_lossy(&line);
            handle_pull_line(app, tool, &text, &model)?;
        }
    }
    if !buffer.is_empty() {
        let text = String::from_utf8_lossy(&buffer);
        handle_pull_line(app, tool, &text, &model)?;
    }

    // Pulling a model is an explicit choice, so remember it for the pipeline.
    save_model(&model)?;
    emit(app, tool, "done", format!("{model} is ready."), Some(100.0));
    Ok(())
}

// ---------------------------------------------------------------------------
// Opening documentation pages in the user's browser
// ---------------------------------------------------------------------------

const ALLOWED_LINK_HOSTS: &[&str] = &[
    "github.com",
    "ollama.com",
    "tesseract-ocr.github.io",
    "ffmpeg.org",
    "www.ffmpeg.org",
    "evermeet.cx",
    "johnvansickle.com",
];

pub fn open_url(raw: &str) -> AppResult<()> {
    let parsed = url::Url::parse(raw).map_err(|_| AppError::Unsupported("invalid link".into()))?;
    if parsed.scheme() != "https" {
        return Err(AppError::Unsupported("only https links can be opened".into()));
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !ALLOWED_LINK_HOSTS.iter().any(|allowed| host == *allowed) {
        return Err(AppError::Unsupported(
            "that link is not on the allowed download pages list".into(),
        ));
    }

    let mut command = {
        #[cfg(target_os = "windows")]
        {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "start", ""]).arg(raw);
            command
        }
        #[cfg(target_os = "macos")]
        {
            let mut command = std::process::Command::new("open");
            command.arg(raw);
            command
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut command = std::process::Command::new("xdg-open");
            command.arg(raw);
            command
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| AppError::Command(format!("could not open the browser: {error}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_model_names() {
        assert_eq!(validate_model(" qwen2.5vl:7b ").unwrap(), "qwen2.5vl:7b");
        assert!(validate_model("").is_err());
        assert!(validate_model("bad model; rm -rf /").is_err());
    }

    #[test]
    fn rejects_untrusted_links() {
        assert!(open_url("http://github.com/ollama/ollama").is_err());
        assert!(open_url("https://example.com/file").is_err());
    }

    #[test]
    fn picks_expected_platform_assets() {
        assert!(ffmpeg_platform().is_some());
        assert!(ffmpeg_fallback_url(ffmpeg_platform().unwrap()).is_some());
        assert!(ollama_asset().is_some());
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(progress_label(512, Some(1024)), "512 B / 1.0 KB");
    }
}
