use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{OnceLock, RwLock},
};
use tokio::{
    process::Command,
    time::{timeout, Duration},
};
pub(super) static EXECUTABLE: OnceLock<RwLock<PathBuf>> = OnceLock::new();

#[derive(Clone, serde::Serialize)]
pub struct RuntimeInfo {
    pub path: String,
    pub version: String,
    pub source: String,
}
static RUNTIME_INFO: OnceLock<RwLock<Option<RuntimeInfo>>> = OnceLock::new();

// Read only the last successful configuration. Settings must never probe Git.
pub fn runtime_info() -> Result<Option<RuntimeInfo>, String> {
    RUNTIME_INFO
        .get_or_init(|| RwLock::new(None))
        .read()
        .map(|info| info.clone())
        .map_err(|e| e.to_string())
}

pub async fn configure(custom: Option<&str>) -> Result<String, String> {
    let mut candidates = Vec::new();
    if let Some(path) = custom.filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(path));
    } else {
        if let Some(paths) = std::env::var_os("PATH") {
            candidates.extend(
                std::env::split_paths(&paths)
                    .map(|p| p.join(if cfg!(windows) { "git.exe" } else { "git" })),
            );
        }
        if cfg!(target_os = "macos") {
            candidates.extend([
                PathBuf::from("/Library/Developer/CommandLineTools/usr/bin/git"),
                PathBuf::from("/Applications/Xcode.app/Contents/Developer/usr/bin/git"),
                PathBuf::from("/opt/homebrew/bin/git"),
                PathBuf::from("/usr/local/bin/git"),
            ]);
        }
    }
    for path in candidates {
        // Require an actual file; a bare custom name must never fall through to Apple's shim.
        if !path.is_absolute() || !path.is_file() {
            continue;
        }
        // Apple's shim can launch the developer-tools installer, even for --version.
        if cfg!(target_os = "macos")
            && fs::canonicalize(&path)
                .ok()
                .is_some_and(|p| p == Path::new("/usr/bin/git"))
        {
            continue;
        }
        let output = timeout(
            Duration::from_secs(5),
            command(&path)
                .arg("--version")
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await;
        if let Ok(Ok(output)) = output {
            if output.status.success() && supported_version(&output.stdout) {
                *EXECUTABLE
                    .get_or_init(|| RwLock::new(PathBuf::new()))
                    .write()
                    .map_err(|e| e.to_string())? = path.clone();
                *RUNTIME_INFO
                    .get_or_init(|| RwLock::new(None))
                    .write()
                    .map_err(|e| e.to_string())? = Some(RuntimeInfo {
                    path: path.to_string_lossy().into_owned(),
                    version: String::from_utf8_lossy(&output.stdout)
                        .trim()
                        .strip_prefix("git version ")
                        .unwrap_or("")
                        .to_owned(),
                    source: if custom.filter(|s| !s.is_empty()).is_some() {
                        "custom"
                    } else {
                        "system"
                    }
                    .into(),
                });
                return Ok(path.to_string_lossy().into_owned());
            }
        }
    }
    Err("GIT_RUNTIME_REQUIRED".into())
}

pub(super) fn repository_command(
    path: &Path,
    args: &[&str],
    index: Option<&Path>,
) -> Result<Command, String> {
    let executable = EXECUTABLE
        .get()
        .ok_or("GIT_RUNTIME_REQUIRED")?
        .read()
        .map_err(|e| e.to_string())?
        .clone();
    let mut command = command(&executable);
    command
        .current_dir(path)
        .args(["--no-optional-locks", "-c", "core.quotepath=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    // Never inherit another tool's repository or index selection.
    for key in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_LITERAL_PATHSPECS",
        "GIT_GLOB_PATHSPECS",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_ICASE_PATHSPECS",
    ] {
        command.env_remove(key);
    }
    if matches!(args.first(), Some(&"add" | &"reset" | &"restore" | &"diff")) {
        command.env("GIT_LITERAL_PATHSPECS", "1");
    }
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    Ok(command)
}

pub(super) async fn run_env(
    path: &Path,
    args: &[&str],
    index: Option<&Path>,
) -> Result<Vec<u8>, String> {
    run_with_input(path, args, index, None).await
}

pub(super) async fn run_with_input(
    path: &Path,
    args: &[&str],
    index: Option<&Path>,
    input: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let mut command = repository_command(path, args, index)?;
    let output = timeout(Duration::from_secs(180), async {
        let Some(input) = input else {
            return command.output().await;
        };
        use tokio::io::AsyncWriteExt;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        // Drain both output pipes while feeding the bounded list of object IDs.
        let (written, output) = tokio::join!(
            async move { stdin.write_all(input).await },
            child.wait_with_output()
        );
        let output = output?;
        if output.status.success() {
            written?;
        }
        Ok(output)
    })
    .await
    .map_err(|_| "Git timed out; refresh before retrying".to_string())?
    .map_err(|e| e.to_string())?;
    if output.status.success()
        || (args.first() == Some(&"diff")
            && args.contains(&"--no-index")
            && output.status.code() == Some(1))
    {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Err(if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("Git command failed ({})", output.status)
        })
    }
}
pub(super) async fn run(path: &Path, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&run_env(path, args, None).await?)
        .trim_end()
        .to_owned())
}
pub(super) fn valid_files(files: &[String]) -> Result<(), String> {
    if files.is_empty() {
        return Err("Select at least one file".into());
    }
    for file in files {
        if file.is_empty()
            || Path::new(file).is_absolute()
            || Path::new(file)
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || file
                .split(['/', '\\'])
                .any(|s| s.eq_ignore_ascii_case(".git"))
        {
            return Err("Invalid repository-relative path".into());
        }
    }
    Ok(())
}
pub(super) async fn root(path: &Path) -> Result<PathBuf, String> {
    Ok(PathBuf::from(
        run(path, &["rev-parse", "--show-toplevel"]).await?,
    ))
}
pub(super) async fn git_path(path: &Path, name: &str) -> Result<PathBuf, String> {
    let value = run(path, &["rev-parse", "--git-path", name]).await?;
    Ok(path.join(value))
}

fn windows_cli_path(value: &str) -> String {
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        format!("//{}", unc.replace('\\', "/"))
    } else {
        value
            .strip_prefix(r"\\?\")
            .unwrap_or(value)
            .replace('\\', "/")
    }
}

fn configure_child_environment(command: &mut Command, executable: &Path) {
    let actual = fs::canonicalize(executable).unwrap_or_else(|_| executable.to_owned());
    // Git for Windows' config/helper readers do not accept Rust verbatim paths.
    let actual = if cfg!(windows) {
        PathBuf::from(windows_cli_path(&actual.to_string_lossy()))
    } else {
        actual
    };
    let Some(root) = actual.parent().and_then(Path::parent) else {
        return;
    };
    let candidates = if cfg!(windows) {
        vec![
            root.join("ucrt64"),
            root.join("clangarm64"),
            root.join("mingw64"),
            root.join("mingw32"),
        ]
    } else {
        vec![root.to_owned()]
    };
    if let Some(prefix) = candidates
        .into_iter()
        .find(|p| p.join("libexec/git-core").is_dir())
    {
        command.env("GIT_EXEC_PATH", prefix.join("libexec/git-core"));
        if root.join("etc/gitconfig").is_file() && std::env::var_os("GIT_CONFIG_SYSTEM").is_none() {
            command.env("GIT_CONFIG_SYSTEM", root.join("etc/gitconfig"));
        }
        if root.join("share/git-core/templates").is_dir() {
            command.env("GIT_TEMPLATE_DIR", root.join("share/git-core/templates"));
        }
        if cfg!(target_os = "linux") {
            command.env("PREFIX", root);
            if root.join("ssl/cacert.pem").is_file() && std::env::var_os("GIT_SSL_CAINFO").is_none()
            {
                command.env("GIT_SSL_CAINFO", root.join("ssl/cacert.pem"));
            }
        }
        if cfg!(windows) {
            // Process-local dependencies only; never edit the user's environment or registry.
            let mut paths = vec![
                prefix.join("bin"),
                root.join("usr/bin"),
                prefix.join("usr/bin"),
            ];
            if let Some(current) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&current));
            }
            if let Ok(paths) = std::env::join_paths(paths) {
                command.env("PATH", paths);
            }
        }
    }
}

fn supported_version(output: &[u8]) -> bool {
    let version = String::from_utf8_lossy(output);
    let Some(value) = version
        .strip_prefix("git version ")
        .and_then(|v| v.split_whitespace().next())
    else {
        return false;
    };
    let mut numbers = value.split('.');
    let major = numbers
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let minor = numbers
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    major > 2 || (major == 2 && minor >= 30)
}

pub(super) fn command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    #[cfg(windows)]
    {
        command.creation_flags(0x08000000);
    }
    configure_child_environment(&mut command, executable);
    command
}

#[cfg(test)]
mod tests {
    use super::windows_cli_path;
    #[test]
    fn git_environment_paths_accept_windows_drive_and_unc_paths() {
        assert_eq!(
            windows_cli_path(r"\\?\C:\Program Files\Git\etc\gitconfig"),
            "C:/Program Files/Git/etc/gitconfig"
        );
        assert_eq!(
            windows_cli_path(r"\\?\UNC\server\share\Git\bin\git.exe"),
            "//server/share/Git/bin/git.exe"
        );
        assert_eq!(
            windows_cli_path(r"C:\Git\bin\git.exe"),
            "C:/Git/bin/git.exe"
        );
    }
}
