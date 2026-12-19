use std::path::{Path, PathBuf};

use crate::error::AppResult;

/// App-owned data directory, used for downloaded tools and saved settings.
///
/// Override with `TUTOX_DATA_DIR` (handy for tests or portable setups).
pub fn data_dir() -> PathBuf {
    if let Some(explicit) = std::env::var_os("TUTOX_DATA_DIR") {
        if !explicit.is_empty() {
            return PathBuf::from(explicit);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("tutox");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("tutox");
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("tutox");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("tutox");
        }
    }

    temp_root().join("data")
}

/// Where tutoX keeps tools it installed itself.
pub fn bin_dir() -> PathBuf {
    data_dir().join("bin")
}

fn binary_names(name: &str) -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        if Path::new(name).extension().is_none() {
            return vec![name.to_string(), format!("{name}.exe")];
        }
    }
    vec![name.to_string()]
}

/// Look for an executable on `PATH`, in tutoX's managed bin folder, or use a
/// path if one was given.
///
/// The managed folder comes first so tools installed from the setup panel are
/// picked up immediately without restarting the app.
pub fn locate_binary(name: &str) -> Option<PathBuf> {
    let candidate = Path::new(name);
    if candidate.components().count() > 1 {
        return candidate.is_file().then(|| candidate.to_path_buf());
    }

    let names = binary_names(name);
    let managed = bin_dir();
    for file in &names {
        let path = managed.join(file);
        if path.is_file() {
            return Some(path);
        }
    }

    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();

    // GUI-launched apps often get a minimal PATH. Include usual install
    // locations so packages installed from the setup panel are found without
    // restarting the app or the desktop session.
    #[cfg(unix)]
    {
        for dir in ["/usr/local/bin", "/usr/bin", "/bin"] {
            dirs.push(PathBuf::from(dir));
        }
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            dirs.push(home.join(".local").join("bin"));
            #[cfg(target_os = "macos")]
            {
                dirs.push(PathBuf::from("/opt/homebrew/bin"));
                dirs.push(PathBuf::from("/usr/local/bin"));
                dirs.push(home.join(".cargo").join("bin"));
            }
        }
    }

    for file in &names {
        if let Some(found) = dirs
            .iter()
            .map(|dir| dir.join(file))
            .find(|candidate| candidate.is_file())
        {
            return Some(found);
        }
    }
    None
}

/// Resolve a binary for spawning, falling back to the bare name so a missing
/// tool still produces the normal "not found" error path.
pub fn binary(name: &str) -> PathBuf {
    locate_binary(name).unwrap_or_else(|| PathBuf::from(name))
}

/// Stable, readable id derived from the source (URL or path).
pub fn source_id(prefix: &str, seed: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in seed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{prefix}-{hash:016x}")
}

/// Run a command and turn a missing binary into a friendly error.
pub async fn run(mut command: tokio::process::Command) -> AppResult<std::process::Output> {
    let program = command.as_std().get_program().to_string_lossy().to_string();
    let output = command.output().await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            crate::error::AppError::MissingDependency(program)
        } else {
            error.into()
        }
    })?;
    Ok(output)
}

/// Trimmed stderr, useful when surfacing ffmpeg/yt-dlp failures.
pub fn stderr_summary(output: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let text = text.trim();
    if text.is_empty() {
        "no error output".to_string()
    } else {
        text.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ")
    }
}

pub fn temp_root() -> PathBuf {
    std::env::temp_dir().join("tutox")
}
