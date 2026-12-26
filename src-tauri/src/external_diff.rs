use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use tokio::process::Command;

fn tool_config(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("diff-tool-path"))
}

// Only the native file chooser can designate an executable. A comparison
// request never supplies an executable path.
#[tauri::command]
pub async fn choose_diff_tool(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let Some(file) = app.dialog().file().blocking_pick_file() else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let config = tool_config(&app)?;
    fs::create_dir_all(config.parent().unwrap()).map_err(|e| e.to_string())?;
    let value = path.to_str().ok_or("DIFF_EXECUTABLE")?;
    fs::write(config, value).map_err(|e| e.to_string())?;
    Ok(Some(value.to_owned()))
}

#[tauri::command]
pub fn diff_tool_path(app: tauri::AppHandle) -> Result<String, String> {
    match fs::read_to_string(tool_config(&app)?) {
        Ok(value) => Ok(value),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn cache(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("comparisons"))
}

const CACHE_LIMIT: u64 = 512 * 1024 * 1024;
static CACHE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn cleanup(app: &tauri::AppHandle) {
    if let Ok(root) = cache(app) {
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(_lock) = CACHE_LOCK.lock() {
                let _ = prune(&root, CACHE_LIMIT);
            }
        });
    }
}

// Only count regular files in our two snapshot directories. Never follow links.
fn snapshot_size(dir: &Path) -> std::io::Result<u64> {
    let mut bytes = 0;
    for side in ["left", "right"] {
        let path = dir.join(side);
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            result => result?,
        };
        if !meta.is_dir() {
            continue;
        }
        for file in fs::read_dir(path)? {
            let file = file?;
            if file.file_type()?.is_file() {
                bytes += file.metadata()?.len();
            }
        }
    }
    Ok(bytes)
}

fn prune(root: &Path, budget: u64) -> std::io::Result<bool> {
    prune_at(root, budget, SystemTime::now())
}

fn prune_at(root: &Path, budget: u64, now: SystemTime) -> std::io::Result<bool> {
    let mut snapshots = Vec::new();
    let mut total = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with("diff-") || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let modified = entry.metadata()?.modified()?;
        let size = snapshot_size(&entry.path())?;
        total += size;
        snapshots.push((modified, entry.path(), size));
    }
    snapshots.sort_by_key(|s| s.0);
    for (modified, path, size) in snapshots {
        let age = now.duration_since(modified).unwrap_or_default().as_secs();
        // Leave newly launched editors time to open their inputs.
        if (age >= 86400 || (total > budget && age >= 300)) && fs::remove_dir_all(path).is_ok() {
            total -= size;
        }
    }
    Ok(total <= budget)
}

fn arguments(template: &str, left: &Path, right: &Path) -> Result<Vec<String>, String> {
    let args = shlex::split(template).ok_or("DIFF_ARGUMENTS")?;
    if !args.iter().any(|a| a.contains("{left}")) || !args.iter().any(|a| a.contains("{right}")) {
        return Err("DIFF_ARGUMENTS".into());
    }
    // Split before substitution so filenames cannot introduce new arguments.
    let left = left.to_string_lossy();
    let right = right.to_string_lossy();
    Ok(args
        .into_iter()
        .map(|arg| {
            arg.split("{left}")
                .map(|part| part.replace("{right}", &right))
                .collect::<Vec<_>>()
                .join(&left)
        })
        .collect())
}

fn vscode() -> PathBuf {
    #[cfg(target_os = "macos")]
    for root in [
        PathBuf::from("/Applications"),
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("Applications"),
    ] {
        let cli = root.join("Visual Studio Code.app/Contents/Resources/app/bin/code");
        if cli.is_file() {
            return cli;
        }
    }
    super::vscode_candidates()
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("code"))
}

async fn launch(program: &Path, args: Vec<String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = if program.extension().is_some_and(|ext| ext == "app") {
        let mut open = Command::new("/usr/bin/open");
        open.args(["-n", "-a"]).arg(program).arg("--args");
        open
    } else {
        Command::new(program)
    };
    #[cfg(not(target_os = "macos"))]
    let mut command = Command::new(program);
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
                "DIFF_EXECUTABLE".to_owned()
            }
            _ => e.to_string(),
        })?;
    // CLI launchers exit promptly. Desktop tools can stay open indefinitely.
    if let Ok(status) = tokio::time::timeout(Duration::from_millis(650), child.wait()).await {
        let status = status.map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(status.to_string());
        }
    } else {
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn open_external_diff(
    app: tauri::AppHandle,
    custom: bool,
    template: String,
    filename: String,
    original: String,
    modified: String,
) -> Result<(), String> {
    open_pair(
        app,
        custom,
        template,
        filename,
        original.into_bytes(),
        modified.into_bytes(),
    )
    .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    workspace: String,
    file: String,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
}

#[tauri::command]
pub async fn open_svn_binary_diff(
    app: tauri::AppHandle,
    custom: bool,
    template: String,
    filename: String,
    comparison: Comparison,
) -> Result<(), String> {
    let c = comparison;
    let (original, modified) =
        crate::svn::compare_bytes(&c.workspace, &c.file, c.old_rev, c.new_rev)
            .await
            .map_err(|e| e.to_string())?;
    open_pair(app, custom, template, filename, original, modified).await
}

async fn open_pair(
    app: tauri::AppHandle,
    custom: bool,
    template: String,
    filename: String,
    original: Vec<u8>,
    modified: Vec<u8>,
) -> Result<(), String> {
    let (program, template) = if custom {
        let path = PathBuf::from(diff_tool_path(app.clone())?);
        if !path.is_absolute() || !path.exists() {
            return Err("DIFF_EXECUTABLE".into());
        }
        (path, template)
    } else {
        (vscode(), "--diff {left} {right}".to_owned())
    };
    compare_snapshots(
        &cache(&app)?,
        &program,
        &template,
        &filename,
        original,
        modified,
    )
    .await
}

async fn compare_snapshots(
    root: &Path,
    program: &Path,
    template: &str,
    filename: &str,
    original: Vec<u8>,
    modified: Vec<u8>,
) -> Result<(), String> {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = root.join(format!("diff-{}-{id}", std::process::id()));
    let name = Path::new(filename).file_name().ok_or("Invalid filename")?;
    let left = dir.join("left").join(name);
    let right = dir.join("right").join(name);
    let args = arguments(template, &left, &right)?;
    let root = root.to_owned();
    let snapshot = dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let _lock = CACHE_LOCK.lock().map_err(|e| e.to_string())?;
        let budget = CACHE_LIMIT
            .checked_sub(original.len() as u64 + modified.len() as u64)
            .ok_or("DIFF_CACHE_FULL")?;
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        if !prune(&root, budget).map_err(|e| e.to_string())? {
            return Err("DIFF_CACHE_FULL".into());
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&snapshot).map_err(|e| e.to_string())?;
        for (path, contents) in [(&left, original), (&right, modified)] {
            if let Err(e) =
                fs::create_dir(path.parent().unwrap()).and_then(|_| fs::write(path, contents))
            {
                let _ = fs::remove_dir_all(&snapshot);
                return Err(e.to_string());
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let result = launch(program, args).await;
    if result.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quota_protects_recent_snapshots_and_evicts_oldest() {
        let root = std::env::temp_dir().join(format!("stone-quota-{}", std::process::id()));
        let dir = root.join("diff-old");
        fs::create_dir_all(dir.join("left")).unwrap();
        fs::write(dir.join("left/input"), "1234").unwrap();
        assert!(!prune(&root, 3).unwrap());
        assert!(dir.exists());
        assert!(prune_at(&root, 3, SystemTime::now() + Duration::from_secs(301)).unwrap());
        assert!(!dir.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn snapshots_are_isolated_and_failed_launch_cleans_up() {
        let root = std::env::temp_dir().join(format!("stone-diff-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let executable = root.join("test tool");
        use std::os::unix::fs::PermissionsExt;
        fs::write(
            &executable,
            r#"#!/bin/sh
test "$(cat "$1")" = before && test "$(cat "$2")" = after && test "$1" != "$2"
"#,
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let run = || {
            compare_snapshots(
                &root,
                &executable,
                "{left} {right}",
                "中文 @.txt",
                "before".into(),
                "after".into(),
            )
        };
        run().await.unwrap();
        fs::remove_file(&executable).unwrap();
        assert!(run().await.is_err());
        let entries = fs::read_dir(&root)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(entries.len(), 1);
        let dir = entries[0].path();
        assert!(dir.join("left/中文 @.txt").is_file());
        assert!(dir.join("right/中文 @.txt").is_file());
        assert!(prune(&root, CACHE_LIMIT).unwrap());
        assert!(dir.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn arguments_keep_snapshot_paths_literal() {
        let left = Path::new("left/中文 {right} @.txt");
        let right = Path::new("right/中文 {right} @.txt");
        let args = arguments(r#"--title "two words" --old={left} "{right}""#, left, right).unwrap();
        assert_eq!(
            args,
            [
                "--title",
                "two words",
                "--old=left/中文 {right} @.txt",
                "right/中文 {right} @.txt"
            ]
        );
        assert!(arguments("{left}", left, right).is_err());
        assert!(arguments("' {left} {right}", left, right).is_err());
    }
}
