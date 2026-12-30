use crate::{DiffResult, SvnAuthUser, SvnInfo, SvnLogEntry, SvnStatus};
use chrono::{DateTime, Local};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::executor::{execute_svn, SvnError};
use super::parser::{parse_info_xml, parse_log_xml, parse_status_xml};

pub(super) fn url_for_path(base: &str, relative: &str) -> Result<String, SvnError> {
    let mut url = tauri::Url::parse(base).map_err(|e| SvnError::ParseError(e.to_string()))?;
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| SvnError::ParseError("Invalid SVN URL".into()))?;
    segments.pop_if_empty();
    for segment in relative.split('/').filter(|s| !s.is_empty() && *s != ".") {
        segments.push(segment);
    }
    drop(segments);
    Ok(url.to_string())
}

fn append_targets(args: &mut Vec<String>, targets: &[String]) {
    if targets.is_empty() {
        return;
    }
    args.push("--".to_string());
    args.extend(targets.iter().map(|target| normalize_svn_target(target)));
}

pub(super) fn normalize_svn_target(file: &str) -> String {
    let file = normalize_svn_path(file);
    if file.contains("://") || !file.contains('@') {
        file
    } else {
        format!("{}@", file)
    }
}

pub(super) fn normalize_svn_path(path: &str) -> String {
    // canonicalize() returns Windows verbatim paths, which SVN does not accept.
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        format!("//{}", unc.replace('\\', "/"))
    } else {
        path.strip_prefix(r"\\?\")
            .unwrap_or(path)
            .replace('\\', "/")
    }
}

pub(super) fn normalize_workspace_diff_file(
    workspace: &str,
    file: &str,
) -> Result<String, SvnError> {
    if file.contains("://") {
        return Ok(file.to_string());
    }

    let file_path = Path::new(file);
    if !file_path.is_absolute() {
        return Ok(normalize_svn_path(file));
    }

    let workspace_path = Path::new(workspace)
        .canonicalize()
        .map_err(|e| SvnError::CommandFailed(format!("无法访问工作副本目录：{}", e)))?;
    let canonical_file = file_path
        .canonicalize()
        .map_err(|e| SvnError::CommandFailed(format!("无法访问文件：{}", e)))?;

    if !canonical_file.starts_with(&workspace_path) {
        return Err(SvnError::InvalidArguments(
            "文件必须位于当前工作副本内".to_string(),
        ));
    }

    let relative = canonical_file
        .strip_prefix(&workspace_path)
        .map_err(|e| SvnError::CommandFailed(format!("无法解析工作副本相对路径：{}", e)))?;

    Ok(normalize_svn_path(&relative.to_string_lossy()))
}

fn build_diff_args(
    file: &str,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
) -> Result<Vec<String>, SvnError> {
    let mut args = vec!["diff".to_string()];

    match (old_rev, new_rev) {
        (Some(old), Some(new)) => {
            args.push("-r".to_string());
            args.push(format!("{}:{}", old, new));
        }
        (Some(change), None) => {
            args.push("-c".to_string());
            args.push(change.to_string());
        }
        (None, Some(_)) => {
            return Err(SvnError::InvalidArguments(
                "新版本不能在没有旧版本的情况下单独指定".to_string(),
            ));
        }
        (None, None) => {}
    }

    if old_rev.is_none() && new_rev.is_none() {
        // Working-copy diff treats @ literally, unlike revision-based diff
        // and the other target-taking SVN commands.
        args.extend(["--".to_string(), file.to_string()]);
    } else {
        append_targets(&mut args, &[file.to_string()]);
    }
    Ok(args)
}

pub async fn checkout_with_progress(
    url: &str,
    path: &str,
    revision: Option<u64>,
    progress: Option<&super::progress::Progress>,
) -> Result<String, SvnError> {
    let mut args: Vec<String> = vec!["checkout".to_string(), url.to_string(), path.to_string()];

    if let Some(rev) = revision {
        args.insert(1, "-r".to_string());
        args.insert(2, rev.to_string());
    }

    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    super::executor::execute_svn_with_progress(
        &args_refs,
        None,
        super::executor::SVN_TIMEOUT,
        progress,
    )
    .await
}

fn validate_scoped_target(workspace: &str, target: &str) -> Result<(), SvnError> {
    use std::path::Component;
    if target.is_empty()
        || target.contains("://")
        || !Path::new(target)
            .components()
            .all(|part| matches!(part, Component::Normal(name) if name != ".svn" && name != "_svn"))
    {
        return Err(SvnError::InvalidArguments(
            "Invalid working copy target".into(),
        ));
    }
    resolve_workspace_file_path(workspace, target)?;
    Ok(())
}

pub async fn update_with_progress(
    path: &str,
    revision: Option<u64>,
    targets: &[String],
    progress: Option<&super::progress::Progress>,
) -> Result<String, SvnError> {
    let mut args: Vec<String> = vec!["update".to_string()];

    if let Some(rev) = revision {
        args.push("-r".to_string());
        args.push(rev.to_string());
    }

    for target in targets {
        validate_scoped_target(path, target)?;
    }
    append_targets(&mut args, targets);
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    super::executor::execute_svn_with_progress(
        &args_refs,
        Some(path),
        super::executor::SVN_TIMEOUT,
        progress,
    )
    .await
}

pub(super) fn resolve_workspace_file_path(
    workspace: &str,
    file: &str,
) -> Result<PathBuf, SvnError> {
    let workspace_path = Path::new(workspace)
        .canonicalize()
        .map_err(|e| SvnError::CommandFailed(format!("无法访问工作副本目录：{}", e)))?;
    let file_path = workspace_path.join(file);
    let canonical_file = file_path
        .canonicalize()
        .map_err(|e| SvnError::CommandFailed(format!("无法访问文件：{}", e)))?;

    if !canonical_file.starts_with(&workspace_path) {
        return Err(SvnError::InvalidArguments(
            "文件必须位于当前工作副本内".to_string(),
        ));
    }

    Ok(canonical_file)
}

pub async fn export(workspace: &str, file: &str, destination: &str) -> Result<String, SvnError> {
    let source = resolve_workspace_file_path(workspace, file)?;
    if source.components().any(|part| part.as_os_str() == ".svn") {
        return Err(SvnError::InvalidArguments(
            "不能导出 SVN 元数据".to_string(),
        ));
    }
    let requested = Path::new(destination);
    if !requested.is_absolute() || requested.file_name().is_none() {
        return Err(SvnError::InvalidArguments(
            "请选择新目录的完整路径".to_string(),
        ));
    }
    let parent = requested
        .parent()
        .unwrap()
        .canonicalize()
        .map_err(|e| SvnError::CommandFailed(format!("无法访问导出目录的上级目录：{}", e)))?;
    let destination = parent.join(requested.file_name().unwrap());
    if destination.symlink_metadata().is_ok() {
        return Err(SvnError::InvalidArguments(
            "导出目录已存在，请选择新的目录".to_string(),
        ));
    }
    if source.is_dir() && parent.starts_with(&source) {
        return Err(SvnError::InvalidArguments(
            "导出目录不能位于源目录内".to_string(),
        ));
    }
    let directory = source.is_dir();
    let target = if directory {
        destination.clone()
    } else {
        fs::create_dir(&destination)
            .map_err(|e| SvnError::CommandFailed(format!("无法创建导出目录：{}", e)))?;
        destination.join(
            source
                .file_name()
                .ok_or_else(|| SvnError::InvalidArguments("文件名无效".to_string()))?,
        )
    };
    let source_arg = normalize_svn_target(&source.to_string_lossy());
    let target_arg = normalize_svn_target(&target.to_string_lossy());
    // A local working-copy export retains local edits and never copies .svn metadata.
    // Do not use --force: an existing destination must never be overwritten.
    let result = execute_svn(&["export", "--", &source_arg, &target_arg], Some(workspace)).await;
    if result.is_err() && !directory {
        // Remove only an empty directory created by this call; preserve partial output.
        let _ = fs::remove_dir(&destination);
    }
    result
}

fn build_unversioned_file_diff(file: &str, content: &str) -> String {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let has_trailing_newline = normalized.ends_with('\n');
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    if has_trailing_newline {
        lines.pop();
    }

    let mut diff = String::new();
    diff.push_str(&format!("Index: {}\n", file));
    diff.push_str("===================================================================\n");
    diff.push_str(&format!("--- {}\t(nonexistent)\n", file));
    diff.push_str(&format!("+++ {}\t(working copy)\n", file));
    diff.push_str(&format!("@@ -0,0 +1,{} @@\n", lines.len()));
    for line in &lines {
        diff.push('+');
        diff.push_str(line);
        diff.push('\n');
    }
    if !has_trailing_newline && !lines.is_empty() {
        diff.push_str("\\ No newline at end of file\n");
    }
    diff
}

async fn is_unversioned_file(workspace: &str, file: &str) -> Result<bool, SvnError> {
    let normalized_file = normalize_svn_path(file);
    let mut candidate = Path::new(&normalized_file);
    loop {
        let target = normalize_svn_target(&candidate.to_string_lossy());
        let output = execute_svn(
            &[
                "status",
                "--xml",
                "--verbose",
                "--depth",
                "empty",
                "--",
                &target,
            ],
            Some(workspace),
        )
        .await?;
        let statuses = parse_status_xml(&output)?;
        if !statuses.is_empty() {
            return Ok(statuses
                .iter()
                .any(|status| status.status_code == "unversioned"));
        }
        // SVN reports no entry for a file below an unversioned directory.
        // Inspect ancestors without recursively scanning their contents.
        match candidate.parent() {
            Some(parent) if !parent.as_os_str().is_empty() && parent != candidate => {
                candidate = parent;
            }
            _ => return Ok(false),
        }
    }
}

pub async fn remote_info(path: &str) -> Result<SvnInfo, SvnError> {
    let args = vec!["info", "-r", "HEAD", "--xml"];
    let output = execute_svn(&args, Some(path)).await?;
    parse_info_xml(&output)
}

pub async fn connection_info(target: &str) -> Result<SvnInfo, SvnError> {
    if target.contains("://") {
        let output = execute_svn(&["info", "-r", "HEAD", "--xml", "--", target], None).await?;
        parse_info_xml(&output)
    } else {
        remote_info(target).await
    }
}

pub async fn commit(
    path: &str,
    message: &str,
    files: Option<&[String]>,
) -> Result<String, SvnError> {
    let mut args: Vec<String> = vec!["commit".to_string(), "-m".to_string(), message.to_string()];

    if let Some(file_list) = files {
        if file_list.is_empty() {
            return Err(SvnError::InvalidArguments(
                "显式文件列表不能为空；省略文件列表可提交整个工作副本".to_string(),
            ));
        }
        // SVN directory deletion/replacement is atomic even with --depth empty.
        // Validate against fresh status so deselected descendants cannot slip in.
        let statuses = status(path).await?;
        let selected: HashSet<String> = file_list
            .iter()
            .map(|file| {
                normalize_svn_path(file)
                    .trim_start_matches("./")
                    .trim_end_matches('/')
                    .to_string()
            })
            .collect();
        // A selected deletion/replacement is atomic. Index omitted descendants
        // once, including separate coverage for moved directories.
        let paths: Vec<_> = statuses
            .iter()
            .map(|s| normalize_svn_path(&s.path))
            .collect();
        let mut deleted = HashSet::new();
        let mut omitted = HashSet::new();
        let mut omitted_versioned = HashSet::new();
        for (entry, target) in statuses.iter().zip(&paths) {
            if entry.status_code == "deleted" {
                deleted.insert(target.as_str());
            }
            if selected.contains(target) {
                continue;
            }
            for (end, _) in target.match_indices('/') {
                omitted.insert(&target[..end]);
                if !matches!(entry.status_code.as_str(), "unversioned" | "ignored") {
                    omitted_versioned.insert(&target[..end]);
                }
            }
        }
        for (entry, target) in statuses.iter().zip(&paths) {
            if !selected.contains(target) {
                continue;
            }
            if entry.history && Path::new(path).join(&entry.path).is_dir() {
                let origin = super::working_copy::moved_from(path, &entry.path)
                    .await?
                    .ok_or_else(|| {
                        SvnError::InvalidArguments(format!(
                            "复制的目录 {} 包含隐式子项，暂不支持部分提交",
                            entry.path
                        ))
                    })?;
                if !selected.contains(&origin) || !deleted.contains(origin.as_str()) {
                    return Err(SvnError::InvalidArguments(format!(
                        "移动目录 {} 时必须同时选择源目录 {}",
                        entry.path, origin
                    )));
                }
                if omitted_versioned.contains(target.as_str()) {
                    return Err(SvnError::InvalidArguments(format!(
                        "移动目录 {} 必须包含全部子项变更",
                        entry.path
                    )));
                }
            }
            if matches!(entry.status_code.as_str(), "deleted" | "replaced")
                && omitted.contains(target.as_str())
            {
                return Err(SvnError::InvalidArguments(format!(
                    "目录 {} 的删除或替换必须包含全部子项，请完整勾选该目录或取消该目录的选择",
                    entry.path
                )));
            }
        }
        args.extend(["--depth".to_string(), "empty".to_string()]);
        append_targets(&mut args, file_list);
    }

    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    execute_svn(&args_refs, Some(path)).await
}

fn populate_status_metadata(workspace: &str, entries: &mut [SvnStatus]) {
    for entry in entries {
        // Status XML omits node kinds and sizes. Reuse the lookup for both.
        let path = Path::new(workspace).join(&entry.path);
        if let Ok(metadata) = path.symlink_metadata() {
            entry.directory = metadata.is_dir() || (metadata.is_symlink() && path.is_dir());
            if metadata.is_file() && !matches!(entry.status_code.as_str(), "deleted" | "missing") {
                entry.size = Some(metadata.len());
            }
        }
    }
}

pub async fn status(path: &str) -> Result<Vec<SvnStatus>, SvnError> {
    let output = execute_svn(&["status", "--xml"], Some(path)).await?;
    let mut entries = parse_status_xml(&output)?;
    // Default status collapses deleted directories. Expand only affected
    // targets, avoiding a second verbose traversal of the whole workspace.
    let targets: Vec<_> = entries
        .iter()
        .filter(|entry| matches!(entry.status_code.as_str(), "deleted" | "replaced"))
        .map(|entry| normalize_svn_target(&entry.path))
        .collect();
    for group in targets.chunks(16) {
        let mut args: Vec<String> = ["status", "--xml", "--verbose", "--"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        args.extend(group.iter().cloned());
        let refs: Vec<_> = args.iter().map(String::as_str).collect();
        let output = execute_svn(&refs, Some(path)).await?;
        entries.extend(parse_status_xml(&output)?);
    }
    let mut changed = std::collections::BTreeMap::new();
    for entry in entries {
        if !matches!(entry.status_code.as_str(), "normal" | "none")
            || matches!(entry.prop_status.as_str(), "modified" | "conflicted")
        {
            changed.insert(entry.path.clone(), entry);
        }
    }
    let mut entries: Vec<_> = changed.into_values().collect();
    populate_status_metadata(path, &mut entries);
    Ok(entries)
}

/// Query only exact paths. The filesystem event queue chooses these
/// targets; a complete status scan remains the fallback for unknown scope.
pub(super) async fn status_for_paths(
    path: &str,
    paths: &[String],
) -> Result<Vec<SvnStatus>, SvnError> {
    let mut entries = Vec::new();
    // Batch the identified paths; oversized platform argv limits fall back
    // to a complete scan in the caller.
    for group in paths.chunks(64) {
        let mut args: Vec<String> = ["status", "--xml", "--depth", "empty", "--"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        args.extend(group.iter().map(|target| normalize_svn_target(target)));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = execute_svn(&refs, Some(path)).await?;
        entries.extend(parse_status_xml(&output)?);
    }
    populate_status_metadata(path, &mut entries);
    Ok(entries
        .into_iter()
        .filter(|entry| {
            !matches!(entry.status_code.as_str(), "normal" | "none" | "ignored")
                || matches!(entry.prop_status.as_str(), "modified" | "conflicted")
        })
        .collect())
}

fn build_log_args(
    limit: Option<u32>,
    start_rev: Option<u64>,
    end_rev: Option<u64>,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "log".to_string(),
        "--xml".to_string(),
        "--verbose".to_string(),
    ];

    if let Some(lim) = limit {
        args.push("-l".to_string());
        args.push(lim.to_string());
    }

    // Scan newest first so filtered batches and their revision cursor agree.
    if date_from.is_some() || date_to.is_some() {
        let newest = if let Some(rev) = start_rev {
            rev.to_string()
        } else if let Some(to) = date_to {
            // The date picker supplies a day, while SVN date revisions use an
            // instant. Include commits throughout the selected end day.
            format!("{{{}T23:59:59.999999}}", to)
        } else {
            "HEAD".to_string()
        };
        let oldest = date_from
            .map(|from| format!("{{{}}}", from))
            .unwrap_or_else(|| "1".to_string());
        args.push("-r".to_string());
        args.push(format!("{}:{}", newest, oldest));
    } else if let Some(start) = start_rev {
        if let Some(end) = end_rev {
            args.push("-r".to_string());
            args.push(format!("{}:{}", start, end));
        } else {
            args.push("-r".to_string());
            args.push(format!("{}:HEAD", start));
        }
    } else {
        args.push("-r".to_string());
        args.push("HEAD:1".to_string());
    }

    args
}

async fn fetch_log_batch(
    path: &str,
    target: Option<&str>,
    limit: Option<u32>,
    start_rev: Option<u64>,
    end_rev: Option<u64>,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    let mut args = build_log_args(limit, start_rev, end_rev, date_from, date_to);
    if let Some(target) = target {
        append_targets(&mut args, &[target.to_string()]);
    }
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let output = execute_svn(&args_refs, Some(path)).await?;
    let entries = parse_log_xml(&output)?;
    Ok(entries
        .into_iter()
        .filter(|entry| log_entry_matches_dates(entry, date_from, date_to))
        .collect())
}

fn log_entry_matches_dates(
    entry: &SvnLogEntry,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> bool {
    if date_from.is_none() && date_to.is_none() {
        return true;
    }
    let Ok(timestamp) = DateTime::parse_from_rfc3339(&entry.date) else {
        return false;
    };
    let local_day = timestamp
        .with_timezone(&Local)
        .format("%Y-%m-%d")
        .to_string();
    date_from.is_none_or(|from| local_day.as_str() >= from)
        && date_to.is_none_or(|to| local_day.as_str() <= to)
}

fn log_entry_matches(entry: &SvnLogEntry, keyword: Option<&str>, author: Option<&str>) -> bool {
    if let Some(author_filter) = author.map(str::trim).filter(|value| !value.is_empty()) {
        if !entry.author.eq_ignore_ascii_case(author_filter) {
            return false;
        }
    }

    let Some(keyword) = keyword.map(str::trim).filter(|value| !value.is_empty()) else {
        return true;
    };
    let keyword = keyword.to_lowercase();

    entry.message.to_lowercase().contains(&keyword)
}

fn append_unique_log_matches(
    matches: &mut Vec<SvnLogEntry>,
    seen_revisions: &mut HashSet<u64>,
    batch: &[SvnLogEntry],
    keyword: Option<&str>,
    author: Option<&str>,
    limit: Option<u32>,
) -> bool {
    for entry in batch {
        if log_entry_matches(entry, keyword, author) && seen_revisions.insert(entry.revision) {
            matches.push(entry.clone());
            if limit.is_some_and(|limit| matches.len() >= limit as usize) {
                return true;
            }
        }
    }

    false
}

async fn filtered_log(
    path: &str,
    target: Option<&str>,
    limit: Option<u32>,
    start_rev: Option<u64>,
    end_rev: Option<u64>,
    keyword: Option<&str>,
    author: Option<&str>,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    let scan_limit = limit.unwrap_or(200).saturating_mul(4).max(200);
    let mut cursor = start_rev;
    let mut matches = Vec::new();
    let mut seen_revisions = HashSet::new();

    loop {
        let batch = fetch_log_batch(
            path,
            target,
            Some(scan_limit),
            cursor,
            end_rev,
            date_from,
            date_to,
        )
        .await?;
        if batch.is_empty() {
            break;
        }

        if append_unique_log_matches(
            &mut matches,
            &mut seen_revisions,
            &batch,
            keyword,
            author,
            limit,
        ) {
            return Ok(matches);
        }

        let oldest_revision = batch.last().map(|entry| entry.revision).unwrap_or(1);
        if oldest_revision <= 1 || batch.len() < scan_limit as usize {
            break;
        }
        cursor = Some(oldest_revision - 1);
    }

    Ok(matches)
}

/// The recent-message menu never displays changed paths. Large imports can
/// otherwise dominate the response even when only a few messages are needed.
pub async fn log_messages(
    path: &str,
    limit: Option<u32>,
    start: Option<u64>,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    let mut args = build_log_args(limit, start, Some(1), None, None);
    args.retain(|arg| arg != "--verbose");
    let refs: Vec<_> = args.iter().map(String::as_str).collect();
    parse_log_xml(&execute_svn(&refs, Some(path)).await?)
}

pub async fn file_log(
    workspace: &str,
    file: &str,
    limit: Option<u32>,
    start_rev: Option<u64>,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    let mut args = build_log_args(limit, start_rev, Some(1), None, None);
    append_targets(&mut args, &[file.to_string()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = execute_svn(&refs, Some(workspace)).await?;
    parse_log_xml(&output)
}

pub async fn log(
    path: &str,
    target: Option<&str>,
    limit: Option<u32>,
    start_rev: Option<u64>,
    end_rev: Option<u64>,
    keyword: Option<&str>,
    author: Option<&str>,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<Vec<SvnLogEntry>, SvnError> {
    if let Some(target) = target {
        if target.starts_with("^/") {
            // A line may originate on another branch before a copy or rename.
            if target != "^/" {
                super::merge::validate_source(target)?;
            }
        } else {
            validate_scoped_target(path, target)?;
        }
    }
    let has_keyword = keyword.is_some_and(|value| !value.trim().is_empty());
    let has_author = author.is_some_and(|value| !value.trim().is_empty());
    if has_keyword || has_author {
        return filtered_log(
            path,
            target,
            limit.map(|limit| limit.max(1)),
            start_rev,
            end_rev,
            keyword,
            author,
            date_from,
            date_to,
        )
        .await;
    }

    fetch_log_batch(path, target, limit, start_rev, end_rev, date_from, date_to).await
}

pub async fn current_user(path: &str) -> Result<Option<SvnAuthUser>, SvnError> {
    let info = info(path).await?;
    let output = execute_svn(&["auth"], Some(path)).await?;
    Ok(parse_auth_user(&output, &info.repository_root))
}

pub async fn info(path: &str) -> Result<SvnInfo, SvnError> {
    let args = vec!["info", "--xml"];
    let output = execute_svn(&args, Some(path)).await?;
    parse_info_xml(&output)
}

pub async fn local_revision(path: &str) -> Result<u64, SvnError> {
    let args = vec!["info", "--show-item", "revision"];
    let output = execute_svn(&args, Some(path)).await?;
    // Added directories have no base revision. A copied directory can still
    // have a last-changed revision in the XML. Never invent r0 for missing data.
    if output.trim().is_empty() {
        let revision = info(path).await?.revision;
        if revision == 0 {
            return Err(SvnError::ParseError(
                "SVN working copy revision unavailable".into(),
            ));
        }
        return Ok(revision);
    }
    output
        .trim()
        .parse()
        .map_err(|_| SvnError::ParseError(format!("无法解析本地工作副本版本：{}", output.trim())))
}

fn parse_auth_user(output: &str, repository_root: &str) -> Option<SvnAuthUser> {
    let root_key = normalize_url_key(repository_root);
    let host_key = extract_url_host_key(repository_root);

    output
        .split("------------------------------------------------------------------------")
        .filter_map(|block| {
            let mut realm = "";
            let mut username = "";
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("Authentication realm:") {
                    realm = value.trim();
                } else if let Some(value) = line.strip_prefix("Username:") {
                    username = value.trim();
                }
            }
            if username.is_empty() {
                return None;
            }

            let normalized_realm = normalize_url_key(realm);
            let matches_root = !root_key.is_empty() && normalized_realm.contains(&root_key);
            let matches_host = host_key
                .as_ref()
                .is_some_and(|host| normalized_realm.contains(host));
            if matches_root || matches_host {
                Some(SvnAuthUser {
                    username: username.to_string(),
                    realm: realm.to_string(),
                })
            } else {
                None
            }
        })
        .next()
}

fn normalize_url_key(value: &str) -> String {
    value
        .trim()
        .trim_matches('<')
        .trim_matches('>')
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn extract_url_host_key(value: &str) -> Option<String> {
    let normalized = normalize_url_key(value);
    let (_, rest) = normalized.split_once("://")?;
    let host = rest.split('/').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

pub async fn comparison_properties(
    workspace: &str,
    file: &str,
    old: u64,
    new: u64,
) -> Result<String, SvnError> {
    let target = normalize_workspace_diff_file(workspace, file)?;
    let range = format!("{old}:{new}");
    execute_svn(
        &[
            "diff",
            "--properties-only",
            "--depth",
            "empty",
            "-r",
            &range,
            "--",
            &normalize_svn_target(&target),
        ],
        Some(workspace),
    )
    .await
}

// A switch or relocation changes the working copy database. Cache only when
// we can identify that database, and bound both the lifetime and entry count.
async fn comparison_url(workspace: &str, scope: &str) -> Result<String, SvnError> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant, SystemTime};
    struct Entry {
        workspace: String,
        scope: String,
        modified: SystemTime,
        created: Instant,
        url: String,
    }
    static URLS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    let modified = Path::new(workspace)
        .ancestors()
        .find_map(|dir| fs::metadata(dir.join(".svn/wc.db")).ok()?.modified().ok());
    if let (Some(stamp), Ok(mut cache)) = (modified, URLS.lock()) {
        cache.retain(|entry| entry.created.elapsed() < Duration::from_secs(60));
        if let Some(entry) = cache
            .iter()
            .find(|e| e.workspace == workspace && e.scope == scope && e.modified == stamp)
        {
            return Ok(entry.url.clone());
        }
    }
    let target = normalize_svn_target(scope);
    let xml = execute_svn(&["info", "--xml", "--", &target], Some(workspace)).await?;
    let url = parse_info_xml(&xml)?.url;
    if let (Some(modified), Ok(mut cache)) = (modified, URLS.lock()) {
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push(Entry {
            workspace: workspace.into(),
            scope: scope.into(),
            modified,
            created: Instant::now(),
            url: url.clone(),
        });
    }
    Ok(url)
}

pub async fn comparison_paths(
    workspace: &str,
    scope: &str,
    old: u64,
    new: u64,
) -> Result<Vec<super::ComparisonPath>, SvnError> {
    if scope.starts_with("^/") {
        super::merge::validate_source(scope)?;
    } else if scope != "." {
        validate_scoped_target(workspace, scope)?;
    }
    // Resolve the scope once so the summary contains repository URLs even for
    // paths deleted from the working copy or located on another branch.
    let url = comparison_url(workspace, scope).await?;
    let range = format!("{old}:{new}");
    let target = format!("{url}@{new}");
    let summarize = |target: String| {
        let range = &range;
        async move {
            execute_svn(
                &["diff", "--summarize", "--xml", "-r", &range, "--", &target],
                Some(workspace),
            )
            .await
        }
    };
    let xml = match summarize(target).await {
        Ok(xml) => xml,
        Err(error) if error.to_string().contains("E160013") => {
            // Log history crosses copies. The current branch URL may not yet
            // exist at either selected revision. Resolve its historical URL
            // through the current node's peg before summarizing that history.
            let peg = format!("{url}@HEAD");
            let revision = new.to_string();
            let xml = execute_svn(
                &["info", "--xml", "-r", &revision, "--", &peg],
                Some(workspace),
            )
            .await?;
            let historical = parse_info_xml(&xml)?.url;
            summarize(format!("{historical}@{new}")).await?
        }
        Err(error) => return Err(error),
    };
    super::parser::comparison_paths(&xml, old, new)
}

pub async fn diff(
    workspace: &str,
    file: &str,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
) -> Result<DiffResult, SvnError> {
    diff_with_text_override(workspace, file, old_rev, new_rev, false).await
}

pub(super) async fn diff_with_text_override(
    workspace: &str,
    file: &str,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
    force_text: bool,
) -> Result<DiffResult, SvnError> {
    let diff_file = normalize_workspace_diff_file(workspace, file)?;
    let mut args = build_diff_args(&diff_file, old_rev, new_rev)?;
    if force_text {
        args.insert(1, "--force".to_string());
    }
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    // Most previews are tracked changes. Ask for their diff directly instead
    // of launching an extra status process for every selected file.
    let output = match execute_svn(&args_refs, Some(workspace)).await {
        Ok(output) => output,
        Err(error)
            if old_rev.is_none()
                && new_rev.is_none()
                && error.to_string().contains("E155010")
                && is_unversioned_file(workspace, &diff_file).await? =>
        {
            let file_path = resolve_workspace_file_path(workspace, &diff_file)?;
            let content = fs::read(&file_path)
                .map_err(|e| SvnError::CommandFailed(format!("无法读取未版本文件：{}", e)))?;
            let content = String::from_utf8_lossy(&content);
            return Ok(DiffResult {
                path: diff_file.clone(),
                diff: build_unversioned_file_diff(&diff_file, content.as_ref()),
                old_revision: 0,
                new_revision: 0,
            });
        }
        Err(error) => return Err(error),
    };

    let (result_old_rev, result_new_rev) = match (old_rev, new_rev) {
        (Some(old), Some(new)) => (old, new),
        (Some(change), None) => (change.saturating_sub(1), change),
        _ => (0, 0),
    };

    Ok(DiffResult {
        path: diff_file,
        diff: output,
        old_revision: result_old_rev,
        new_revision: result_new_rev,
    })
}

fn patch_output_has_conflicts(output: &str) -> bool {
    output.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("C ")
            || trimmed.contains(".svnpatch.rej")
            || trimmed.to_ascii_lowercase().contains("rejected hunk")
    })
}

pub async fn apply_patch(workspace: &str, patch: &str, reverse: bool) -> Result<String, SvnError> {
    if patch.trim().is_empty() {
        return Err(SvnError::InvalidArguments("补丁内容不能为空".to_string()));
    }

    let workspace_path = Path::new(workspace)
        .canonicalize()
        .map_err(|e| SvnError::CommandFailed(format!("无法访问工作副本目录：{}", e)))?;
    if !workspace_path.is_dir() {
        return Err(SvnError::InvalidArguments(
            "工作副本路径必须是目录".to_string(),
        ));
    }

    let patch_path = std::env::temp_dir().join(format!(
        "orcasvn-stash-{}-{}.patch",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));
    fs::write(&patch_path, patch)
        .map_err(|e| SvnError::CommandFailed(format!("无法创建临时补丁文件：{}", e)))?;

    let mut args = vec!["patch".to_string()];
    if reverse {
        args.push("--reverse-diff".to_string());
    }
    args.push(patch_path.to_string_lossy().into_owned());
    let workspace_cwd = workspace_path.to_string_lossy().into_owned();

    let mut dry_run_args = args.clone();
    dry_run_args.insert(1, "--dry-run".to_string());
    let dry_run_refs: Vec<&str> = dry_run_args.iter().map(|arg| arg.as_str()).collect();
    let dry_run = execute_svn(&dry_run_refs, Some(&workspace_cwd)).await;
    if let Ok(output) = &dry_run {
        if patch_output_has_conflicts(output) {
            let _ = fs::remove_file(&patch_path);
            return Err(SvnError::CommandFailed(
                "补丁与当前工作副本冲突，未应用任何更改".to_string(),
            ));
        }
    }
    if let Err(error) = dry_run {
        let _ = fs::remove_file(&patch_path);
        return Err(error);
    }

    let args_refs: Vec<&str> = args.iter().map(|arg| arg.as_str()).collect();
    let result = execute_svn(&args_refs, Some(&workspace_cwd))
        .await
        .and_then(|output| {
            if patch_output_has_conflicts(&output) {
                Err(SvnError::CommandFailed(
                    "补丁应用时发生冲突，贮藏记录已保留".to_string(),
                ))
            } else {
                Ok(output)
            }
        });
    let _ = fs::remove_file(&patch_path);
    result
}

pub async fn add(path: &str, files: &[String]) -> Result<String, SvnError> {
    let mut args: Vec<String> = vec!["add".to_string()];
    append_targets(&mut args, files);
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    execute_svn(&args_refs, Some(path)).await
}

pub async fn delete(path: &str, files: &[String]) -> Result<String, SvnError> {
    let mut args: Vec<String> = vec!["delete".to_string()];
    append_targets(&mut args, files);
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    execute_svn(&args_refs, Some(path)).await
}

pub async fn revert(path: &str, files: &[String]) -> Result<String, SvnError> {
    if files.is_empty() {
        return Err(SvnError::InvalidArguments(
            "Select at least one item to revert".into(),
        ));
    }
    let targets = files
        .iter()
        .map(|file| super::working_copy::local_target(path, file))
        .collect::<Result<Vec<_>, _>>()?;
    let mut args: Vec<String> = vec![
        "revert".into(),
        "--depth".into(),
        "infinity".into(),
        "--".into(),
    ];
    args.extend(targets);
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    execute_svn(&args_refs, Some(path)).await
}

pub async fn resolve(path: &str, files: &[String], strategy: &str) -> Result<String, SvnError> {
    if files.is_empty() || !matches!(strategy, "working" | "mine-full" | "theirs-full") {
        return Err(SvnError::InvalidArguments(
            "Select conflicts and a supported resolution strategy".into(),
        ));
    }
    let mut targets = Vec::new();
    for file in files {
        let target = super::working_copy::local_target(path, file)?;
        let xml = execute_svn(
            &["status", "--xml", "--depth", "empty", "--", &target],
            Some(path),
        )
        .await?;
        if !parse_status_xml(&xml)?
            .iter()
            .any(|entry| entry.status_code == "conflicted" || entry.prop_status == "conflicted")
        {
            return Err(SvnError::InvalidArguments(
                "The selected item no longer has a conflict".into(),
            ));
        }
        targets.push(target);
    }
    let mut args: Vec<String> = vec![
        "resolve".to_string(),
        "--accept".to_string(),
        strategy.to_string(),
    ];
    args.extend(["--depth".into(), "empty".into(), "--".into()]);
    args.extend(targets);
    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    execute_svn(&args_refs, Some(path)).await
}

pub async fn cleanup(path: &str) -> Result<String, SvnError> {
    let args = vec!["cleanup"];
    execute_svn(&args, Some(path)).await
}

#[cfg(test)]
mod tests {
    use super::{
        append_targets, append_unique_log_matches, build_diff_args, build_log_args,
        build_unversioned_file_diff, commit, log_entry_matches, log_entry_matches_dates,
        normalize_svn_path, normalize_svn_target, patch_output_has_conflicts,
    };
    use crate::svn::executor::SvnError;
    use crate::{SvnLogEntry, SvnLogPath};
    use std::collections::HashSet;

    #[test]
    fn target_arguments_are_separated_from_options() {
        let mut args = vec!["add".to_string()];
        append_targets(
            &mut args,
            &["-leading-dash.txt".to_string(), "src/main.rs".to_string()],
        );
        assert_eq!(args, ["add", "--", "-leading-dash.txt", "src/main.rs"]);
    }

    #[test]
    fn export_local_files_and_directories_without_metadata_or_overwrites() {
        use std::process::Command;
        let root = std::env::temp_dir().join(format!(
            "stonesvn-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let repo = root.join("repo");
        let wc = root.join("wc");
        assert!(Command::new("svnadmin")
            .arg("create")
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        let url = format!(
            "file:///{}",
            repo.to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        assert!(Command::new("svn")
            .args(["checkout", &url, wc.to_str().unwrap()])
            .output()
            .unwrap()
            .status
            .success());
        std::fs::create_dir(wc.join("folder")).unwrap();
        std::fs::write(wc.join("folder/a@b.txt"), "before").unwrap();
        for args in [vec!["add", "folder"], vec!["commit", "-m", "initial"]] {
            assert!(Command::new("svn")
                .args(args)
                .current_dir(&wc)
                .output()
                .unwrap()
                .status
                .success());
        }
        std::fs::write(wc.join("folder/a@b.txt"), "local changes").unwrap();
        std::fs::write(wc.join("folder/loose.txt"), "unversioned").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let run = |file: &str, destination: &std::path::Path| {
            runtime.block_on(super::export(
                wc.to_str().unwrap(),
                file,
                destination.to_str().unwrap(),
            ))
        };
        let exported = root.join("directory@export");
        run("folder", &exported).unwrap();
        assert_eq!(
            std::fs::read_to_string(exported.join("a@b.txt")).unwrap(),
            "local changes"
        );
        assert!(!exported.join(".svn").exists());
        assert!(!exported.join("loose.txt").exists());
        run("folder/a@b.txt", &root.join("single-file")).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("single-file/a@b.txt")).unwrap(),
            "local changes"
        );
        run(".", &root.join("whole-workspace")).unwrap();
        assert!(!root.join("whole-workspace/.svn").exists());
        assert!(run("folder", &exported).is_err());
        assert!(run("folder", &wc.join("folder/nested-export")).is_err());
        assert!(run("../repo", &root.join("outside")).is_err());
        assert!(run(".svn", &root.join("metadata")).is_err());
        let before = Command::new("svn")
            .args(["status"])
            .current_dir(&wc)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&before.stdout).contains("a@b.txt"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_targets_do_not_add_separator() {
        let mut args = vec!["commit".to_string()];
        append_targets(&mut args, &[]);
        assert_eq!(args, ["commit"]);
    }

    #[test]
    fn patch_conflicts_are_detected_before_pop_removes_the_entry() {
        assert!(patch_output_has_conflicts(
            "C         src/main.rs\n>         rejected hunk @@ -1 +1 @@"
        ));
        assert!(patch_output_has_conflicts("path/to/file.svnpatch.rej"));
        assert!(patch_output_has_conflicts("> rejected hunk @@ -2 +2 @@"));
        assert!(!patch_output_has_conflicts(
            "U         src/main.rs\n> applied hunk with offset 2"
        ));
    }

    #[test]
    fn commit_rejects_an_explicit_empty_file_list() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime");
        let result = runtime.block_on(commit(".", "message", Some(&[])));
        assert!(matches!(result, Err(SvnError::InvalidArguments(_))));
    }

    // Uses an isolated local repository; never touches a user's working copy.
    #[test]
    fn selected_commit_preserves_unselected_children_and_other_directories() {
        use std::process::Command;
        if Command::new("svnadmin").arg("--version").output().is_err() {
            eprintln!("Skipping local repository test: svnadmin is unavailable");
            return;
        }
        let directory = std::env::temp_dir().join(format!(
            "orcasvn-commit-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let repository = directory.join("repository");
        let wc = directory.join("wc");
        let created = Command::new("svnadmin")
            .arg("create")
            .arg(&repository)
            .output()
            .unwrap();
        assert!(created.status.success());
        let url = format!(
            "file:///{}",
            repository
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        let run = |args: &[&str]| {
            let output = Command::new("svn")
                .args(args)
                .current_dir(if wc.exists() { &wc } else { &directory })
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        run(&["checkout", &url, wc.to_str().unwrap()]);
        std::fs::create_dir_all(wc.join("A")).unwrap();
        std::fs::create_dir_all(wc.join("B")).unwrap();
        for name in ["A/selected.txt", "A/keep.txt", "B/keep.txt"] {
            std::fs::write(wc.join(name), "before").unwrap();
        }
        run(&["add", "A", "B"]);
        run(&["commit", "-m", "initial"]);
        for name in ["A/selected.txt", "A/keep.txt", "B/keep.txt"] {
            std::fs::write(wc.join(name), "after").unwrap();
        }
        run(&["propset", "test:property", "changed", "A"]);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(commit(
                wc.to_str().unwrap(),
                "directory properties only",
                Some(&["A".into()]),
            ))
            .unwrap();
        assert_eq!(
            run(&["propget", "-r", "HEAD", "test:property", "A"]).trim(),
            "changed"
        );
        assert_eq!(run(&["cat", "-r", "HEAD", "A/selected.txt"]), "before");
        assert!(run(&["status"]).contains("selected.txt"));
        run(&["update", "--depth", "empty", "."]);
        run(&["propset", "test:root", "root value", "."]);
        runtime
            .block_on(commit(
                wc.to_str().unwrap(),
                "root properties only",
                Some(&[".".into()]),
            ))
            .unwrap();
        assert_eq!(
            run(&["propget", "-r", "HEAD", "test:root", "."]).trim(),
            "root value"
        );
        assert_eq!(run(&["cat", "-r", "HEAD", "A/selected.txt"]), "before");
        runtime
            .block_on(commit(
                wc.to_str().unwrap(),
                "selected",
                Some(&["A".into(), "A/selected.txt".into()]),
            ))
            .unwrap();
        let remaining = run(&["status"]);
        assert!(remaining.contains("A/keep.txt") || remaining.contains("A\\keep.txt"));
        assert!(remaining.contains("B/keep.txt") || remaining.contains("B\\keep.txt"));
        assert!(!remaining.contains("selected.txt"));
        assert_eq!(run(&["cat", "-r", "HEAD", "A/keep.txt"]), "before");
        assert_eq!(run(&["cat", "-r", "HEAD", "A/selected.txt"]), "after");
        std::fs::create_dir(wc.join("A/new")).unwrap();
        std::fs::write(wc.join("A/new/chosen.txt"), "chosen").unwrap();
        std::fs::write(wc.join("A/new/excluded.txt"), "excluded").unwrap();
        run(&["add", "A/new"]);
        runtime
            .block_on(commit(
                wc.to_str().unwrap(),
                "new directory",
                Some(&["A/new".into(), "A/new/chosen.txt".into()]),
            ))
            .unwrap();
        assert!(run(&["status"]).contains("excluded.txt"));
        assert!(!run(&["list", "-r", "HEAD", "A/new"]).contains("excluded.txt"));
        std::fs::create_dir(wc.join("A/only-folder")).unwrap();
        std::fs::write(wc.join("A/only-folder/keep.txt"), "keep local").unwrap();
        run(&["add", "A/only-folder"]);
        runtime
            .block_on(commit(
                wc.to_str().unwrap(),
                "new directory only",
                Some(&["A/only-folder".into()]),
            ))
            .unwrap();
        assert!(run(&["list", "-r", "HEAD", "A/only-folder"]).is_empty());
        assert!(run(&["status", "A/only-folder"]).contains("keep.txt"));
        run(&["update"]);
        run(&["delete", "--force", "A"]);
        let partial_delete = runtime.block_on(commit(
            wc.to_str().unwrap(),
            "partial deletion",
            Some(&["A".into(), "A/selected.txt".into()]),
        ));
        assert!(matches!(partial_delete, Err(SvnError::InvalidArguments(_))));
        assert!(run(&["list", "-r", "HEAD", &url]).contains("A/"));
        let deletions = runtime
            .block_on(super::status(wc.to_str().unwrap()))
            .unwrap()
            .into_iter()
            .filter(|entry| {
                entry.path == "A" || entry.path.starts_with("A/") || entry.path.starts_with("A\\")
            })
            .map(|entry| entry.path)
            .collect::<Vec<_>>();
        runtime
            .block_on(commit(
                wc.to_str().unwrap(),
                "complete deletion",
                Some(&deletions),
            ))
            .unwrap();
        assert!(!run(&["list", "-r", "HEAD", &url]).contains("A/"));
        run(&["copy", "B", "C"]);
        let copied_directory = runtime.block_on(commit(
            wc.to_str().unwrap(),
            "copied directory",
            Some(&["C".into()]),
        ));
        assert!(matches!(
            copied_directory,
            Err(SvnError::InvalidArguments(_))
        ));
        assert!(!run(&["list", "-r", "HEAD", &url]).contains("C/"));
        // Exercise raw UI paths through every operation, including a literal
        // trailing @ and a similarly named file that must remain untouched.
        std::fs::write(wc.join("trailing"), "keep\n").unwrap();
        for name in ["report@2026.txt", "trailing@"] {
            std::fs::write(wc.join(name), "original\n").unwrap();
            runtime
                .block_on(super::add(wc.to_str().unwrap(), &[name.into()]))
                .unwrap();
            runtime
                .block_on(commit(
                    wc.to_str().unwrap(),
                    "at filename",
                    Some(&[name.into()]),
                ))
                .unwrap();
            let lines = runtime
                .block_on(crate::svn::blame(wc.to_str().unwrap(), name, None))
                .unwrap();
            assert_eq!(lines.len(), 1);
            let revision = run(&[
                "info",
                "--show-item",
                "last-changed-revision",
                "--",
                &format!("{name}@"),
            ])
            .trim()
            .parse()
            .unwrap();
            let history = runtime
                .block_on(super::file_log(wc.to_str().unwrap(), name, Some(21), None))
                .unwrap();
            assert_eq!(history.len(), 1, "file history must exclude other files");
            assert_eq!(history[0].revision, revision);
            assert_eq!(history[0].message, "at filename");
            let messages = runtime
                .block_on(super::log_messages(
                    wc.to_str().unwrap(),
                    Some(1),
                    Some(revision),
                ))
                .unwrap();
            assert_eq!(messages[0].revision, revision);
            assert_eq!(messages[0].message, "at filename");
            assert!(messages[0].changed_paths.is_empty());
            let cursor_history = runtime
                .block_on(super::file_log(
                    wc.to_str().unwrap(),
                    name,
                    Some(21),
                    Some(revision),
                ))
                .unwrap();
            assert_eq!(cursor_history.len(), 1);
            assert_eq!(cursor_history[0].revision, revision);
            let historical_diff = runtime
                .block_on(super::diff(
                    wc.to_str().unwrap(),
                    name,
                    Some(revision),
                    None,
                ))
                .unwrap();
            assert!(historical_diff.diff.contains("+original"));
            std::fs::write(wc.join(name), "modified\n").unwrap();
            let diff = runtime
                .block_on(super::diff(wc.to_str().unwrap(), name, None, None))
                .unwrap();
            assert!(diff.diff.contains("+modified"));
            runtime
                .block_on(super::revert(wc.to_str().unwrap(), &[name.into()]))
                .unwrap();
            assert_eq!(
                std::fs::read_to_string(wc.join(name)).unwrap(),
                "original\n"
            );
            runtime
                .block_on(super::delete(wc.to_str().unwrap(), &[name.into()]))
                .unwrap();
            runtime
                .block_on(commit(
                    wc.to_str().unwrap(),
                    "delete at filename",
                    Some(&[name.into()]),
                ))
                .unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(wc.join("trailing")).unwrap(),
            "keep\n"
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn diff_builds_working_copy_arguments() {
        assert_eq!(
            build_diff_args("src/main.rs", None, None).unwrap(),
            ["diff", "--", "src/main.rs"]
        );
    }

    #[test]
    fn diff_builds_revision_range_arguments() {
        assert_eq!(
            build_diff_args("src/main.rs", Some(10), Some(12)).unwrap(),
            ["diff", "-r", "10:12", "--", "src/main.rs"]
        );
    }

    #[test]
    fn diff_builds_change_arguments() {
        assert_eq!(
            build_diff_args("https://example.test/repo/file@12", Some(12), None).unwrap(),
            [
                "diff",
                "-c",
                "12",
                "--",
                "https://example.test/repo/file@12"
            ]
        );
    }

    #[test]
    fn diff_rejects_new_revision_without_old_revision() {
        assert!(matches!(
            build_diff_args("src/main.rs", None, Some(12)),
            Err(SvnError::InvalidArguments(_))
        ));
    }

    #[test]
    fn diff_escapes_peg_revision_marker_in_local_path() {
        assert_eq!(
            build_diff_args("src/name@domain.txt", None, None).unwrap(),
            ["diff", "--", "src/name@domain.txt"]
        );
        assert_eq!(
            build_diff_args("src/name@domain.txt@", Some(1), None).unwrap(),
            ["diff", "-c", "1", "--", "src/name@domain.txt@@"]
        );
        assert_eq!(
            normalize_svn_target("src/name@domain.txt"),
            "src/name@domain.txt@"
        );
        assert_eq!(
            normalize_svn_target("src/name@domain.txt@"),
            "src/name@domain.txt@@"
        );
    }

    #[test]
    fn diff_keeps_url_peg_revision() {
        assert_eq!(
            normalize_svn_target("https://example.test/repo/file@12"),
            "https://example.test/repo/file@12"
        );
    }

    #[test]
    fn normalizes_svn_paths_to_forward_slashes() {
        assert_eq!(normalize_svn_path("src\\main.rs"), "src/main.rs");
    }

    #[test]
    fn canonical_windows_paths_use_svn_syntax_and_keep_literal_at_signs() {
        assert_eq!(
            normalize_svn_target(r"\\?\C:\work\file@测试.txt"),
            "C:/work/file@测试.txt@"
        );
        assert_eq!(
            normalize_svn_target(r"\\?\UNC\server\share\folder"),
            "//server/share/folder"
        );
        assert_eq!(
            normalize_svn_path(r"\\?\C:\work\file@测试.txt"),
            "C:/work/file@测试.txt"
        );
    }

    #[test]
    fn keeps_relative_diff_target_normalized() {
        assert_eq!(
            super::normalize_workspace_diff_file(".", "src\\main.rs").unwrap(),
            "src/main.rs"
        );
    }

    #[test]
    fn unversioned_file_diff_is_rendered_as_added_file() {
        let diff = build_unversioned_file_diff("src/new.txt", "hello\nworld\n");

        assert!(diff.contains("Index: src/new.txt\n"));
        assert!(diff.contains("--- src/new.txt\t(nonexistent)\n"));
        assert!(diff.contains("+++ src/new.txt\t(working copy)\n"));
        assert!(diff.contains("@@ -0,0 +1,2 @@\n"));
        assert!(diff.contains("+hello\n+world\n"));
    }

    #[test]
    fn working_diff_reads_unversioned_files_inside_unversioned_directories() {
        use std::process::Command;
        let directory = std::env::temp_dir().join(format!(
            "orcasvn-unversioned-diff-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let repository = directory.join("repository");
        let wc = directory.join("wc");
        let output = Command::new("svnadmin")
            .arg("create")
            .arg(&repository)
            .output()
            .expect("svnadmin is required for this integration test");
        assert!(output.status.success());
        let url = format!(
            "file:///{}",
            repository
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        let run = |args: &[&str]| {
            let output = Command::new("svn").args(args).output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run(&["checkout", &url, wc.to_str().unwrap()]);
        let tracked = wc.join("tracked.txt");
        std::fs::write(&tracked, "base\n").unwrap();
        run(&["add", tracked.to_str().unwrap()]);
        run(&["commit", wc.to_str().unwrap(), "-m", "initial"]);
        std::fs::create_dir_all(wc.join("new@dir/nested")).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let workspace = wc.to_str().unwrap();
            for file in ["new.txt", "new@dir/nested/新文件.txt"] {
                std::fs::write(wc.join(file), "hello\n完整内容\n").unwrap();
                let result = super::diff(workspace, file, None, None).await.unwrap();
                assert!(
                    result.diff.contains("+hello\n+完整内容\n"),
                    "{}",
                    result.diff
                );
                assert!(result.diff.contains("@@ -0,0 +1,2 @@"));
                let preview = crate::svn::file_preview(workspace, file, None, None)
                    .await
                    .unwrap();
                assert_eq!(preview.preview_kind, "text");
                assert_eq!(preview.result.diff, result.diff);
            }
            assert!(super::diff(workspace, "tracked.txt", None, None)
                .await
                .unwrap()
                .diff
                .is_empty());
            std::fs::write(&tracked, "changed\n").unwrap();
            let changed = super::diff(workspace, "tracked.txt", None, None)
                .await
                .unwrap();
            assert!(changed.diff.contains("-base\n+changed\n"));
            let historical = super::diff(workspace, "tracked.txt", Some(1), Some(1))
                .await
                .unwrap();
            assert!(historical.diff.is_empty());
        });
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn log_keyword_does_not_match_changed_path_or_action_label() {
        let entry = SvnLogEntry {
            revision: 8,
            author: "mark_chen".to_string(),
            date: "2026-06-26T00:00:00Z".to_string(),
            message: "seed".to_string(),
            changed_paths: vec![SvnLogPath {
                path: "/trunk/add-file.txt".to_string(),
                action: "A".to_string(),
            }],
        };

        assert!(!log_entry_matches(&entry, Some("add"), None));
        assert!(!log_entry_matches(&entry, Some("新增"), None));
        assert!(!log_entry_matches(&entry, Some("mark"), None));
    }

    #[test]
    fn log_date_range_scans_newest_first_and_includes_end_day() {
        let args = build_log_args(None, None, None, Some("2026-06-01"), Some("2026-06-26"));
        assert_eq!(args[4], "{2026-06-26T23:59:59.999999}:{2026-06-01}");
        let next = build_log_args(
            Some(50),
            Some(99),
            None,
            Some("2026-06-01"),
            Some("2026-06-26"),
        );
        assert_eq!(next[6], "99:{2026-06-01}");
        let end_only = build_log_args(None, None, None, None, Some("2026-06-26"));
        assert_eq!(end_only[4], "{2026-06-26T23:59:59.999999}:1");
    }

    #[test]
    fn log_date_filter_excludes_revision_before_start_day() {
        let entry = SvnLogEntry {
            revision: 8,
            author: "author".to_string(),
            date: "2026-06-25T12:00:00Z".to_string(),
            message: "earlier".to_string(),
            changed_paths: Vec::new(),
        };
        assert!(!log_entry_matches_dates(&entry, Some("2026-06-26"), None));
        assert!(log_entry_matches_dates(&entry, None, Some("2026-06-26")));
    }

    #[test]
    fn log_keyword_matches_commit_message() {
        let entry = SvnLogEntry {
            revision: 4,
            author: "mark_chen".to_string(),
            date: "2026-04-12T00:00:00Z".to_string(),
            message: "conf: add api key".to_string(),
            changed_paths: Vec::new(),
        };

        assert!(log_entry_matches(&entry, Some("add"), None));
    }

    #[test]
    fn log_author_filter_matches_exact_author_case_insensitively() {
        let entry = SvnLogEntry {
            revision: 8,
            author: "mark_chen".to_string(),
            date: "2026-06-26T00:00:00Z".to_string(),
            message: "seed".to_string(),
            changed_paths: Vec::new(),
        };

        assert!(log_entry_matches(&entry, None, Some("MARK_CHEN")));
        assert!(!log_entry_matches(&entry, None, Some("other")));
    }

    #[test]
    fn filtered_log_discards_duplicate_revisions() {
        let entry = SvnLogEntry {
            revision: 8,
            author: "mark_chen".to_string(),
            date: "2026-06-26T00:00:00Z".to_string(),
            message: "seed".to_string(),
            changed_paths: Vec::new(),
        };
        let batch = vec![entry.clone(), entry];
        let mut matches = Vec::new();
        let mut seen_revisions = HashSet::new();

        let reached_limit = append_unique_log_matches(
            &mut matches,
            &mut seen_revisions,
            &batch,
            None,
            Some("mark_chen"),
            None,
        );

        assert!(!reached_limit);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].revision, 8);
    }
}

#[derive(Debug, Serialize)]
pub struct RepositoryEntry {
    pub url: String,
    pub name: String,
    pub is_directory: bool,
}

pub async fn browse_entries(
    url: &str,
    revision: Option<u64>,
) -> Result<Vec<RepositoryEntry>, SvnError> {
    let mut args = vec!["list".to_string()];
    if let Some(rev) = revision {
        args.extend(["-r".to_string(), rev.to_string()]);
    }
    args.extend(["--".to_string(), format!("{}@", url)]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = execute_svn(&refs, None).await?;
    output
        .lines()
        .map(|line| {
            let is_directory = line.ends_with('/');
            let name = line.strip_suffix('/').unwrap_or(line);
            Ok(RepositoryEntry {
                url: url_for_path(url, name)?,
                name: name.to_string(),
                is_directory,
            })
        })
        .collect()
}

#[cfg(windows)]
pub async fn explorer_status(path: &str) -> Result<Vec<crate::SvnStatus>, SvnError> {
    let xml = execute_svn(
        &["status", "--xml", "--verbose", "--ignore-externals"],
        Some(path),
    )
    .await?;
    parse_status_xml(&xml)
}
