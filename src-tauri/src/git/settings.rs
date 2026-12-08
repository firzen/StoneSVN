//! Repository settings are edited in one private config and installed atomically.
use super::{executor::*, operations::MUTATION, parser::snapshot, runtime, state::*};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepositorySettings {
    pub branch: String,
    pub branches: Vec<String>,
    pub remote_name: String,
    pub remote_url: String,
    pub remote_branch: String,
    pub author_name: String,
    pub author_email: String,
    pub token: String,
    pub blocked: bool,
    pub has_local_changes: bool,
}
#[derive(Deserialize)]
pub struct SettingsEdit {
    pub token: String,
    /// None preserves the existing URL, including credentials not returned to the UI.
    pub remote_url: Option<String>,
    pub remote_branch: String,
    pub author_name: String,
    pub author_email: String,
}
fn display_url(raw: &str) -> String {
    if let Ok(mut url) = tauri::Url::parse(raw) {
        if matches!(url.scheme(), "http" | "https") {
            let _ = url.set_username("");
        }
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        url.to_string()
    } else {
        raw.to_owned()
    }
}
async fn value(path: &Path, key: &str) -> String {
    run(path, &["config", "--get", key])
        .await
        .unwrap_or_default()
}
pub async fn read(path: &Path) -> Result<RepositorySettings, String> {
    let path = root(path).await?;
    let config = git_path(&path, "config").await?;
    let before = fs::read(&config).map_err(|e| e.to_string())?;
    let state = snapshot(&path).await?;
    let branch = state.branch;
    let remote = if branch.is_empty() {
        String::new()
    } else {
        value(&path, &format!("branch.{branch}.remote")).await
    };
    let remote_name = if remote.is_empty() || remote == "." {
        "origin".to_owned()
    } else {
        remote
    };
    let remote_url = value(&path, &format!("remote.{remote_name}.url")).await;
    let tracking = value(&path, &format!("branch.{branch}.merge")).await;
    let remote_branch = tracking
        .strip_prefix("refs/heads/")
        .filter(|s| !s.is_empty())
        .unwrap_or(if branch.is_empty() { "main" } else { &branch })
        .to_owned();
    let author_name = value(&path, "user.name").await;
    let author_email = value(&path, "user.email").await;
    if before != fs::read(config).map_err(|e| e.to_string())?
        || branch
            != run(&path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
                .await
                .unwrap_or_default()
    {
        return Err("Git configuration changed while loading; retry".into());
    }
    let mut digest = Sha256::new();
    digest.update(&before);
    for v in [
        &branch,
        &remote_name,
        &remote_url,
        &author_name,
        &author_email,
    ] {
        digest.update([0]);
        digest.update(v.as_bytes());
    }
    let mut branches = state.branches;
    if !branch.is_empty() && !branches.contains(&branch) {
        branches.insert(0, branch.clone());
    }
    Ok(RepositorySettings {
        branch,
        branches,
        remote_name,
        remote_url: display_url(&remote_url),
        remote_branch,
        author_name,
        author_email,
        token: format!("{:x}", digest.finalize()),
        blocked: state.state.pending.is_some() || state.state.update.is_some(),
        has_local_changes: !state.files.is_empty(),
    })
}
struct ConfigGuard {
    lock: PathBuf,
    temp: PathBuf,
    _file: Option<fs::File>,
}
impl Drop for ConfigGuard {
    fn drop(&mut self) {
        drop(self._file.take());
        let _ = fs::remove_file(&self.lock);
        let _ = fs::remove_file(&self.temp);
        let mut lock = self.temp.as_os_str().to_os_string();
        lock.push(".lock");
        let _ = fs::remove_file(PathBuf::from(lock));
    }
}
async fn set(path: &Path, temp: &str, key: &str, value: Option<&str>) -> Result<(), String> {
    if let Some(value) = value {
        run(
            path,
            &["config", "--file", temp, "--replace-all", "--", key, value],
        )
        .await?;
    } else if run(path, &["config", "--file", temp, "--get-all", key])
        .await
        .is_ok()
    {
        run(path, &["config", "--file", temp, "--unset-all", "--", key]).await?;
    }
    Ok(())
}
pub async fn save(path: &Path, edit: SettingsEdit) -> Result<RepositorySettings, String> {
    let _operation = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let path = root(path).await?;
    let _repository = repository_lock(&path).await?;
    let config = git_path(&path, "config").await?;
    let lock = config.with_extension("lock");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&lock)
        .map_err(|e| format!("Git config is locked or unavailable: {e}"))?;
    let temp = git_path(
        &path,
        &format!("stonesvn-config-{}.edit", std::process::id()),
    )
    .await?;
    let guard = ConfigGuard {
        lock,
        temp,
        _file: Some(file),
    };
    let current = read(&path).await?;
    if current.blocked {
        return Err(
            "Finish pending upload or update recovery before changing repository settings".into(),
        );
    }
    if current.branch.is_empty() {
        return Err("Switch to a local branch before changing tracking settings".into());
    }
    if current.token != edit.token {
        return Err("Git settings changed externally; reload and review before applying".into());
    }
    if run(&path, &["config", "--bool", "extensions.worktreeConfig"])
        .await
        .unwrap_or_default()
        == "true"
    {
        return Err("Per-worktree configuration must be managed with Git".into());
    }
    for text in [
        edit.remote_url.as_deref().unwrap_or(""),
        &edit.remote_branch,
        &edit.author_name,
        &edit.author_email,
    ] {
        if text.contains(['\n', '\r', '\0']) {
            return Err("Settings must not contain line breaks or NUL characters".into());
        }
    }
    if edit.remote_url.as_ref().is_some_and(|s| s.starts_with('-')) {
        return Err("Invalid remote URL".into());
    }
    run(
        &path,
        &["check-ref-format", "--branch", &edit.remote_branch],
    )
    .await?;
    let original = fs::read(&config).map_err(|e| e.to_string())?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write;
    options
        .open(&guard.temp)
        .and_then(|mut f| f.write_all(&original))
        .map_err(|e| e.to_string())?;
    let temp = guard.temp.to_str().ok_or("Invalid config path")?;
    let remote_key = format!("remote.{}", current.remote_name);
    if let Some(url) = &edit.remote_url {
        set(
            &path,
            temp,
            &format!("{remote_key}.url"),
            if url.trim().is_empty() {
                None
            } else {
                Some(url.trim())
            },
        )
        .await?;
    }
    let url = run(
        &path,
        &[
            "config",
            "--file",
            temp,
            "--get",
            &format!("{remote_key}.url"),
        ],
    )
    .await
    .unwrap_or_default();
    if !url.is_empty() {
        if run(
            &path,
            &[
                "config",
                "--file",
                temp,
                "--get-all",
                &format!("{remote_key}.fetch"),
            ],
        )
        .await
        .is_err()
        {
            set(
                &path,
                temp,
                &format!("{remote_key}.fetch"),
                Some(&format!(
                    "+refs/heads/*:refs/remotes/{}/*",
                    current.remote_name
                )),
            )
            .await?;
        }
        set(
            &path,
            temp,
            &format!("branch.{}.remote", current.branch),
            Some(&current.remote_name),
        )
        .await?;
        set(
            &path,
            temp,
            &format!("branch.{}.merge", current.branch),
            Some(&format!("refs/heads/{}", edit.remote_branch)),
        )
        .await?;
    } else {
        set(
            &path,
            temp,
            &format!("branch.{}.remote", current.branch),
            None,
        )
        .await?;
        set(
            &path,
            temp,
            &format!("branch.{}.merge", current.branch),
            None,
        )
        .await?;
    }
    set(
        &path,
        temp,
        "user.name",
        if edit.author_name.trim().is_empty() {
            None
        } else {
            Some(edit.author_name.trim())
        },
    )
    .await?;
    set(
        &path,
        temp,
        "user.email",
        if edit.author_email.trim().is_empty() {
            None
        } else {
            Some(edit.author_email.trim())
        },
    )
    .await?;
    if fs::read(&config).map_err(|e| e.to_string())? != original {
        return Err("Git config changed externally; no settings were applied".into());
    }
    let updated = fs::read(&guard.temp).map_err(|e| e.to_string())?;
    runtime::atomic_write(&config, &updated)?;
    drop(guard);
    read(&path).await
}
