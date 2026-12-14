//! Pinned upstream bundles: GitHub Desktop's actual published Git distribution.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::Stdio,
};
use tokio::time::{timeout, Duration};
static INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CANCEL: tokio::sync::Notify = tokio::sync::Notify::const_new();
pub fn cancel() {
    CANCELLED.store(true, std::sync::atomic::Ordering::SeqCst);
    CANCEL.notify_waiters();
}
const MAX_ARCHIVE: u64 = 400 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct Source {
    pub version: String,
    pub url: String,
    pub sha256: String,
}
fn platform() -> Result<String, String> {
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "linux" => "ubuntu",
        "windows" => "windows",
        _ => return Err("Unsupported Git runtime platform".into()),
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        "x86" => "x86",
        "arm" => "arm",
        _ => return Err("Unsupported Git runtime architecture".into()),
    };
    Ok(format!("{os}-{arch}"))
}
pub fn source() -> Result<Source, String> {
    let sources: std::collections::HashMap<String, Source> =
        serde_json::from_str(include_str!("runtime-sources.json")).map_err(|e| e.to_string())?;
    sources
        .get(&platform()?)
        .cloned()
        .ok_or("No supported Git runtime bundle for this platform".into())
}
fn executable(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "cmd/git.exe"
    } else {
        "bin/git"
    })
}
fn active_path(data: &Path) -> Result<PathBuf, String> {
    let name = fs::read_to_string(data.join("active")).map_err(|e| e.to_string())?;
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Invalid cached Git runtime pointer".into());
    }
    Ok(executable(&data.join(name)))
}
pub async fn configure(data: &Path, custom: Option<&str>) -> Result<String, String> {
    if let Some(custom) = custom.filter(|s| !s.is_empty()) {
        if let Ok(path) = super::configure(Some(custom)).await {
            return Ok(path);
        }
    }
    if let Ok(path) = super::configure(None).await {
        return Ok(path);
    }
    if let Ok(path) = active_path(data) {
        if let Some(path) = path.to_str() {
            return super::configure(Some(path)).await;
        }
    }
    Err("GIT_RUNTIME_REQUIRED".into())
}
fn safe_relative(path: &Path) -> bool {
    !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}
fn safe_link(path: &Path, target: &Path, hard: bool) -> bool {
    if target.is_absolute() {
        return false;
    }
    let mut depth = if hard {
        0
    } else {
        path.parent()
            .map(|p| {
                p.components()
                    .filter(|c| matches!(c, Component::Normal(_)))
                    .count()
            })
            .unwrap_or(0)
    };
    for component in target.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => (),
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}
fn unpack(bytes: &[u8], destination: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut total = 0u64;
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        if !safe_relative(&path) {
            return Err("Unsafe runtime archive path".into());
        }
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir() || kind.is_symlink() || kind.is_hard_link()) {
            return Err("Unsupported runtime archive entry".into());
        }
        total = total
            .checked_add(entry.size())
            .ok_or("Runtime archive too large")?;
        if total > 2 * 1024 * 1024 * 1024 {
            return Err("Runtime archive too large".into());
        }
        if let Some(target) = entry.link_name().map_err(|e| e.to_string())? {
            if !safe_link(&path, &target, kind.is_hard_link()) {
                return Err("Unsafe runtime archive link".into());
            }
        }
        if !entry.unpack_in(destination).map_err(|e| e.to_string())? {
            return Err("Runtime archive escaped destination".into());
        }
    }
    Ok(())
}
pub async fn install(data: &Path, offline: Option<&Path>) -> Result<String, String> {
    let _guard = INSTALL
        .try_lock()
        .map_err(|_| "A runtime installation is already running")?;
    CANCELLED.store(false, std::sync::atomic::Ordering::SeqCst);
    let source = source()?;
    fs::create_dir_all(data).map_err(|e| e.to_string())?;
    use fs2::FileExt;
    let install_lock = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(data.join("install.lock"))
        .map_err(|e| e.to_string())?;
    install_lock
        .try_lock_exclusive()
        .map_err(|_| "Another StoneSVN process is installing Git")?;
    let mut bytes = vec![];
    if let Some(path) = offline {
        let file = fs::File::open(path).map_err(|e| e.to_string())?;
        file.take(MAX_ARCHIVE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
    } else {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .https_only(true)
            .build()
            .map_err(|e| e.to_string())?;
        let download = async {
            let mut response = client
                .get(&source.url)
                .send()
                .await
                .map_err(|e| e.to_string())?
                .error_for_status()
                .map_err(|e| e.to_string())?;
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                if bytes.len() as u64 + chunk.len() as u64 > MAX_ARCHIVE {
                    return Err("Runtime download too large".to_string());
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok::<(), String>(())
        };
        tokio::select! { result = download => result?, _ = CANCEL.notified() => return Err("Git runtime installation cancelled; existing runtime retained".into()) }
    }
    if bytes.len() as u64 > MAX_ARCHIVE || format!("{:x}", Sha256::digest(&bytes)) != source.sha256
    {
        return Err("Git runtime SHA256 mismatch; existing runtime retained".into());
    }
    let name = format!(
        "{}-{}-{}",
        source.version,
        platform()?,
        &source.sha256[..12]
    );
    let destination = data.join(&name);
    if !destination.exists() {
        let staging = data.join(format!("install-{}", std::process::id()));
        if staging.exists() {
            fs::remove_dir_all(&staging).map_err(|e| e.to_string())?;
        }
        fs::create_dir(&staging).map_err(|e| e.to_string())?;
        if let Err(e) = unpack(&bytes, &staging) {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
        // Validate architecture and runnable dependencies before touching the active pointer.
        let result = timeout(
            Duration::from_secs(10),
            super::executor::command(&executable(&staging))
                .arg("--version")
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| "Git runtime validation timed out")?
        .map_err(|e| e.to_string())?;
        if !result.status.success() || !result.stdout.starts_with(b"git version ") {
            let _ = fs::remove_dir_all(&staging);
            return Err("Git runtime cannot run on this system".into());
        }
        fs::rename(staging, &destination).map_err(|e| e.to_string())?;
    }
    let verified = timeout(
        Duration::from_secs(10),
        super::executor::command(&executable(&destination))
            .arg("--version")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Git runtime validation timed out")?
    .map_err(|e| e.to_string())?;
    if !verified.status.success() || !verified.stdout.starts_with(b"git version ") {
        return Err("Cached Git runtime is unusable; previous active runtime retained".into());
    }
    if CANCELLED.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Git runtime installation cancelled; existing runtime retained".into());
    }
    atomic_write(&data.join("active"), name.as_bytes())?;
    super::configure(executable(&destination).to_str()).await
}
pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    if let Ok(metadata) = fs::metadata(path) {
        file.set_permissions(metadata.permissions())
            .map_err(|e| e.to_string())?;
    }
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    #[cfg(not(windows))]
    {
        fs::rename(&temp, path).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let from: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
        let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        if unsafe {
            MoveFileExW(
                from.as_ptr(),
                to.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_paths_and_sources_are_bounded() {
        assert!(!safe_relative(Path::new("../escape")));
        assert!(!safe_link(
            Path::new("bin/git"),
            Path::new("../../outside"),
            false
        ));
        assert!(safe_link(
            Path::new("bin/git"),
            Path::new("../libexec/git"),
            false
        ));
        let source = source().unwrap();
        assert_eq!(source.sha256.len(), 64);
        assert!(source
            .url
            .starts_with("https://github.com/desktop/dugite-native/releases/download/"));
    }
}
