use super::{
    executor::*,
    state::{load, State},
};
use serde::Serialize;
use std::path::Path;
#[derive(Serialize)]
pub struct FileStatus {
    pub path: String,
    pub original_path: Option<String>,
    pub code: String,
    pub conflicted: bool,
}
#[derive(Serialize)]
pub struct Snapshot {
    pub root: String,
    pub branch: String,
    pub head: String,
    pub remote: String,
    pub files: Vec<FileStatus>,
    pub branches: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub state: State,
}
pub async fn snapshot(path: &Path) -> Result<Snapshot, String> {
    let path = root(path).await?;
    let bytes = run_env(
        &path,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        None,
    )
    .await?;
    let mut parts = bytes.split(|b| *b == 0).filter(|s| !s.is_empty());
    let mut files = vec![];
    while let Some(record) = parts.next() {
        if record.len() < 4 {
            return Err("Invalid Git status".into());
        }
        let code = String::from_utf8_lossy(&record[..2]).to_string();
        let name = String::from_utf8(record[3..].to_vec())
            .map_err(|_| "Non-UTF-8 Git paths are unsupported")?;
        let original_path = if code.contains('R') || code.contains('C') {
            Some(
                String::from_utf8(parts.next().ok_or("Missing rename source")?.to_vec())
                    .map_err(|_| "Non-UTF-8 Git paths are unsupported")?,
            )
        } else {
            None
        };
        files.push(FileStatus {
            original_path,
            path: name,
            conflicted: code.contains('U') || code == "AA" || code == "DD",
            code,
        });
    }
    Ok(Snapshot {
        root: path.to_string_lossy().into_owned(),
        branch: run(&path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .await
            .unwrap_or_default(),
        head: run(&path, &["rev-parse", "--verify", "HEAD"])
            .await
            .unwrap_or_default(),
        remote: display_remote(
            &run(&path, &["remote", "get-url", "origin"])
                .await
                .unwrap_or_default(),
        ),
        branches: run(
            &path,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
        )
        .await?
        .lines()
        .map(str::to_owned)
        .collect(),
        files,
        author_name: run(&path, &["config", "user.name"])
            .await
            .unwrap_or_default(),
        author_email: run(&path, &["config", "user.email"])
            .await
            .unwrap_or_default(),
        state: load(&path).await?,
    })
}

#[derive(Serialize)]
pub struct LogEntry {
    pub oid: String,
    pub author: String,
    pub date: String,
    pub message: String,
}
pub(super) fn parse_history(bytes: &[u8]) -> Result<Vec<LogEntry>, String> {
    let fields = bytes.split(|b| *b == 0).collect::<Vec<_>>();
    let mut entries = vec![];
    for record in fields.chunks_exact(4) {
        let string = |v: &[u8]| {
            String::from_utf8(v.to_vec()).map_err(|_| "Git history is not valid UTF-8".to_string())
        };
        entries.push(LogEntry {
            oid: string(record[0])?.trim().to_owned(),
            author: string(record[1])?,
            date: string(record[2])?,
            message: string(record[3])?.trim_end().to_owned(),
        });
    }
    Ok(entries)
}

fn display_remote(remote: &str) -> String {
    if let Ok(mut url) = tauri::Url::parse(remote) {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        url.to_string()
    } else {
        remote.to_owned()
    }
}
