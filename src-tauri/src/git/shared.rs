//! Adapt Git data to the existing workspace screens. Git revisions remain full object IDs.
use super::{executor::*, operations, parser::snapshot, state};
use serde_json::{json, Value};
use std::{fs, path::Path};
fn string<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or("")
}
fn files(args: &Value) -> Vec<String> {
    args["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}
fn ok(output: String) -> Value {
    json!({"success":true,"output":output,"error":null})
}
async fn oid(path: &Path, revision: &Value) -> Result<String, String> {
    let value = revision.as_str().unwrap_or("HEAD");
    if value != "HEAD"
        && (value.len() < 7 || value.len() > 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Invalid Git commit identifier".into());
    }
    run(
        path,
        &["rev-parse", "--verify", &format!("{value}^{{commit}}")],
    )
    .await
}
async fn info(path: &Path) -> Result<Value, String> {
    let current = snapshot(path).await?;
    Ok(
        json!({"path":current.root,"url":current.remote,"repository_root":current.root,"revision":current.head,"node_kind":"dir","schedule":"normal","branch":current.branch}),
    )
}
async fn statuses(path: &Path) -> Result<Value, String> {
    let current = snapshot(path).await?;
    let mut result = vec![];
    for file in current.files {
        let code = if file.conflicted {
            "conflicted"
        } else if file.code == "??" {
            "unversioned"
        } else if file.code.contains('D') {
            "deleted"
        } else if file.code.contains('A') {
            "added"
        } else {
            "modified"
        };
        let original = file.original_path;
        result.push(json!({"path":file.path,"directory":false,"status":code,"status_code":code,"prop_status":"none","text_conflicted":file.conflicted,"tree_conflicted":false,"locked":false,"history":original.is_some(),"switched":false}));
        if let Some(old) = original {
            result.push(json!({"path":old,"directory":false,"status":"deleted","status_code":"deleted","prop_status":"none","locked":false,"history":true,"switched":false}));
        }
    }
    Ok(Value::Array(result))
}

// A NUL-delimited diff-tree stream alternates actions and paths. Only
// action positions can introduce a new commit, even for SHA-shaped names.
fn change_batches(bytes: &[u8]) -> Result<std::collections::HashMap<&str, Vec<Value>>, String> {
    let mut changes = std::collections::HashMap::<_, Vec<Value>>::new();
    let mut parts = bytes.split(|b| *b == 0).filter(|field| !field.is_empty());
    let mut current = None;
    while let Some(field) = parts.next() {
        let action = std::str::from_utf8(field).map_err(|_| "Invalid Git action")?;
        if matches!(action.len(), 40 | 64) && action.bytes().all(|b| b.is_ascii_hexdigit()) {
            current = Some(action);
            continue;
        }
        let file = std::str::from_utf8(parts.next().ok_or("Invalid Git change list")?)
            .map_err(|_| "Non-UTF-8 Git path")?;
        changes
            .entry(current.ok_or("Missing Git commit")?)
            .or_default()
            .push(json!({"action":action,"path":file}));
    }
    Ok(changes)
}

// Read one record at a time. A cursor may be on either side of a merge, so
// keep Git's topological order instead of restarting history at cursor^.
async fn history_page(
    path: &Path,
    args: &Value,
    incoming: bool,
) -> Result<Vec<super::LogEntry>, String> {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    let range = if incoming {
        "HEAD..@{upstream}"
    } else {
        "HEAD"
    };
    let cursor = string(args, "startRev");
    let limit = args["limit"].as_u64().unwrap_or(100).clamp(1, 1000) as usize;
    let keyword = string(args, "keyword").to_lowercase();
    let author = string(args, "author");
    let from = string(args, "dateFrom");
    let to = string(args, "dateTo");
    let mut command = vec!["log", "--topo-order", "--format=%H%x00%an%x00%aI%x00%B%x00"];
    let count = format!("--max-count={limit}");
    let bounded = cursor.is_empty()
        && keyword.is_empty()
        && author.is_empty()
        && from.is_empty()
        && to.is_empty();
    if bounded {
        command.push(&count);
    }
    command.extend([range, "--"]);
    let target = args["target"]
        .as_str()
        .unwrap_or_else(|| string(args, "file"));
    if !target.is_empty() {
        valid_files(&[target.into()])?;
        command.push(target);
    }
    let mut child = repository_command(path, &command, None)?
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut stderr = child.stderr.take().unwrap();
    let mut errors = Vec::new();
    let mut rows = Vec::new();
    let read = async {
        let mut after_cursor = cursor.is_empty();
        let mut record = Vec::new();
        loop {
            record.clear();
            for index in 0..4 {
                let n = stdout
                    .read_until(0, &mut record)
                    .await
                    .map_err(|e| e.to_string())?;
                if n == 0 || record.last() != Some(&0) {
                    if index == 0 && record.iter().all(u8::is_ascii_whitespace) {
                        return Ok::<_, String>(false);
                    }
                    return Err("Truncated Git history".into());
                }
            }
            let entry = super::parser::parse_history(&record)?
                .pop()
                .ok_or("Invalid Git history")?;
            if !after_cursor {
                after_cursor = entry.oid == cursor;
                continue;
            }
            if (!keyword.is_empty() && !entry.message.to_lowercase().contains(&keyword))
                || (!author.is_empty() && entry.author != author)
                || (!from.is_empty() && entry.date.as_str() < from)
                || (!to.is_empty() && entry.date.get(..10).unwrap_or("") > to)
            {
                continue;
            }
            rows.push(entry);
            if !bounded && rows.len() == limit {
                // Stop the producer before joining the stderr drain.
                let _ = child.start_kill();
                return Ok(true);
            }
        }
    };
    let (full, _) = tokio::try_join!(read, async {
        stderr
            .read_to_end(&mut errors)
            .await
            .map_err(|e| e.to_string())
    })?;
    let status = child.wait().await.map_err(|e| e.to_string())?;
    if !full && !status.success() {
        return Err(String::from_utf8_lossy(&errors).trim().to_string());
    }
    Ok(rows)
}

async fn logs(path: &Path, args: &Value, incoming: bool) -> Result<Value, String> {
    if run(path, &["rev-parse", "--verify", "HEAD"]).await.is_err() {
        return Ok(json!([]));
    }
    let entries = tokio::time::timeout(
        std::time::Duration::from_secs(180),
        history_page(path, args, incoming),
    )
    .await
    .map_err(|_| "Git history timed out")??;
    let bytes = if entries.is_empty() || args["messagesOnly"] == true {
        Vec::new()
    } else {
        let mut ids = String::new();
        for entry in &entries {
            if !matches!(entry.oid.len(), 40 | 64)
                || !entry.oid.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err("Invalid Git commit identifier".into());
            }
            ids.push_str(&entry.oid);
            ids.push('\n');
        }
        run_with_input(
            path,
            &[
                "diff-tree",
                "--stdin",
                "--root",
                "--first-parent",
                "-m",
                "--no-renames",
                "--no-abbrev",
                "-r",
                "--name-status",
                "-z",
            ],
            None,
            Some(ids.as_bytes()),
        )
        .await?
    };
    let mut changes = change_batches(&bytes)?;
    let mut result = Vec::with_capacity(entries.len());
    for entry in entries {
        let paths = changes.remove(entry.oid.as_str()).unwrap_or_default();
        result.push(json!({
            "revision":entry.oid, "author":entry.author, "date":entry.date,
            "message":entry.message, "changed_paths":paths
        }));
    }
    Ok(Value::Array(result))
}

fn checked_target(root: &Path, file: &str) -> Result<std::path::PathBuf, String> {
    if file != "." {
        valid_files(&[file.to_owned()])?;
    }
    let target = crate::resolve_workspace_child(root, file)?;
    let inspect = if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
        target.parent().ok_or("Invalid target")?
    } else {
        target.as_path()
    };
    let mut existing = inspect;
    while !existing.exists() {
        existing = existing.parent().ok_or("Invalid target")?;
    }
    if !fs::canonicalize(existing)
        .map_err(|e| e.to_string())?
        .starts_with(fs::canonicalize(root).map_err(|e| e.to_string())?)
    {
        return Err("Target leaves the workspace".into());
    }
    Ok(target)
}
async fn preview(path: &Path, args: &Value) -> Result<Value, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let file = string(args, "file");
    valid_files(&[file.into()])?;
    let working_target = checked_target(path, file)?;
    let working_bytes = || {
        if fs::symlink_metadata(&working_target).is_ok_and(|m| m.file_type().is_symlink()) {
            fs::read_link(&working_target)
                .map(|p| p.to_string_lossy().as_bytes().to_vec())
                .unwrap_or_default()
        } else {
            fs::read(&working_target).unwrap_or_default()
        }
    };
    let old = if args["oldRev"].is_string() {
        Some(oid(path, &args["oldRev"]).await?)
    } else {
        None
    };
    let new = if args["newRev"].is_string() {
        Some(oid(path, &args["newRev"]).await?)
    } else {
        None
    };
    let (diff, old_id, new_id, bytes) = if let Some(old) = old {
        let (before, after) = if let Some(new) = new {
            (old, new)
        } else {
            (
                run(path, &["rev-parse", &format!("{old}^1")])
                    .await
                    .unwrap_or_default(),
                old,
            )
        };
        let before_arg = if before.is_empty() {
            run(path, &["hash-object", "-w", "-t", "tree", "--stdin"]).await?
        } else {
            before.clone()
        };
        let diff = run(
            path,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                &before_arg,
                &after,
                "--",
                file,
            ],
        )
        .await?;
        let bytes = run_env(path, &["show", &format!("{after}:{file}")], None)
            .await
            .unwrap_or_default();
        (diff, before, after, bytes)
    } else {
        (
            operations::diff(path, file).await?,
            String::new(),
            run(path, &["rev-parse", "--verify", "HEAD"])
                .await
                .unwrap_or_default(),
            working_bytes(),
        )
    };
    let mime = match Path::new(file)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    };
    let image = mime.map(|mime| format!("data:{mime};base64,{}", STANDARD.encode(&bytes)));
    let kind = if path.join(file).is_dir() {
        "directory"
    } else if image.is_some() {
        "image"
    } else if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
        "binary"
    } else {
        "text"
    };
    Ok(
        json!({"path":file,"diff":diff,"old_revision":old_id,"new_revision":new_id,"preview_kind":kind,"image_data":image,"can_open":path.join(file).is_file() && !fs::symlink_metadata(&working_target).is_ok_and(|m|m.file_type().is_symlink())}),
    )
}
async fn compare_contents(path: &Path, args: &Value) -> Result<Value, String> {
    let file = string(args, "file");
    valid_files(&[file.into()])?;
    let target = checked_target(path, file)?;
    let old = if args["oldRev"].is_string() {
        Some(oid(path, &args["oldRev"]).await?)
    } else {
        None
    };
    let (before, after) = if let Some(old) = old {
        if args["newRev"].is_string() {
            (old, Some(oid(path, &args["newRev"]).await?))
        } else {
            (
                run(path, &["rev-parse", &format!("{old}^1")])
                    .await
                    .unwrap_or_default(),
                Some(old),
            )
        }
    } else {
        (
            run(path, &["rev-parse", "--verify", "HEAD"])
                .await
                .unwrap_or_default(),
            None,
        )
    };
    async fn text(path: &Path, revision: &str, file: &str) -> Result<String, String> {
        if revision.is_empty() {
            return Ok(String::new());
        }
        let entry = run(path, &["ls-tree", revision, "--", file]).await?;
        if entry.is_empty() {
            return Ok(String::new());
        }
        String::from_utf8(run_env(path, &["show", &format!("{revision}:{file}")], None).await?)
            .map_err(|error| error.to_string())
    }
    let original = text(path, &before, file).await?;
    let modified = if let Some(after) = after {
        text(path, &after, file).await?
    } else if fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        fs::read_link(&target)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .into_owned()
    } else {
        match fs::read_to_string(target) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error.to_string()),
        }
    };
    Ok(json!({"original":original,"modified":modified}))
}

pub async fn invoke(command: &str, args: Value) -> Result<Value, String> {
    let path_text = args["workspacePath"]
        .as_str()
        .or(args["path"].as_str())
        .ok_or("Workspace path is required")?;
    if command == "svn_checkout" {
        return Ok(ok(operations::create(
            Path::new(path_text),
            args["url"].as_str().filter(|s| !s.is_empty()),
        )
        .await?));
    }
    let root = root(Path::new(path_text)).await?;
    let path = root.as_path();
    match command {
        "svn_compare_contents" => compare_contents(path, &args).await,
        "svn_status" => statuses(path).await,
        "svn_stash_prepare" => Ok(serde_json::to_value(
            super::stash::prepare(
                path,
                serde_json::from_value(args["selection"].clone()).map_err(|e| e.to_string())?,
            )
            .await?,
        )
        .map_err(|e| e.to_string())?),
        "svn_stash_apply" => {
            super::stash::apply(
                path,
                string(&args, "patch"),
                serde_json::from_value(args["index"].clone()).map_err(|e| e.to_string())?,
                args["reverse"].as_bool().unwrap_or(false),
            )
            .await?;
            Ok(ok(String::new()))
        }
        "svn_info" | "svn_remote_info" => info(path).await,
        "svn_local_revision" => Ok(json!(run(path, &["rev-parse", "--verify", "HEAD"])
            .await
            .unwrap_or_default())),
        "svn_current_user" => Ok(
            json!({"username":run(path,&["config","user.name"]).await.unwrap_or_default(),"realm":"Git"}),
        ),
        "svn_log" => logs(path, &args, false).await,
        "svn_incoming_state" | "svn_incoming_logs" => {
            let branch = run(path, &["symbolic-ref", "--short", "HEAD"]).await?;
            if let Ok(remote) = run(
                path,
                &["config", "--get", &format!("branch.{branch}.remote")],
            )
            .await
            {
                run(path, &["fetch", "--no-tags", &remote]).await?;
            }
            let revision = run(path, &["rev-parse", "--verify", "@{upstream}"])
                .await
                .unwrap_or_default();
            if revision.is_empty() {
                return Ok(if command == "svn_incoming_logs" {
                    json!([])
                } else {
                    json!({"revision":"","logs":[],"total":0})
                });
            }
            let entries = logs(path, &args, true).await?;
            if command == "svn_incoming_logs" {
                Ok(entries)
            } else {
                let total = run(path, &["rev-list", "--count", "HEAD..@{upstream}"])
                    .await?
                    .parse::<u64>()
                    .map_err(|e| e.to_string())?;
                Ok(json!({"revision":revision,"logs":entries,"total":total}))
            }
        }
        "svn_commit" => Ok(ok(operations::submit(
            path,
            &files(&args),
            string(&args, "message"),
        )
        .await?)),
        "svn_update" => {
            let before = run(path, &["rev-parse", "HEAD"]).await?;
            let output =
                operations::update(path, args["action"].as_str().unwrap_or("start")).await?;
            let after = run(path, &["rev-parse", "HEAD"]).await?;
            let changed = run_env(
                path,
                &[
                    "diff",
                    "--name-status",
                    "--no-renames",
                    "-z",
                    &before,
                    &after,
                    "--",
                ],
                None,
            )
            .await?;
            let mut parts = changed.split(|b| *b == 0).filter(|s| !s.is_empty());
            let mut changes = vec![];
            while let Some(action) = parts.next() {
                let file = parts.next().ok_or("Invalid update change list")?;
                let file = String::from_utf8(file.to_vec()).map_err(|_| "Non-UTF-8 Git path")?;
                changes.push(json!({"path":file,"action":String::from_utf8_lossy(action),"old_revision":before,"new_revision":after,"target":file}));
            }
            Ok(json!({"success":true,"output":output,"error":null,"warning":null,"files":changes}))
        }
        "svn_comparison_paths" => {
            let old = oid(path, &args["oldRev"]).await?;
            let new = oid(path, &args["newRev"]).await?;
            let scope = string(&args, "scope");
            if scope != "." {
                valid_files(&[scope.into()])?;
            }
            let output = run(
                path,
                &[
                    "--literal-pathspecs",
                    "diff",
                    "--name-status",
                    "--no-renames",
                    "-z",
                    &old,
                    &new,
                    "--",
                    scope,
                ],
            )
            .await?;
            let mut fields = output.split_terminator('\0');
            let mut changes = Vec::new();
            while let Some(action) = fields.next() {
                let target = fields.next().ok_or("Invalid comparison change list")?;
                let status = match action {
                    "A" => "added",
                    "D" => "deleted",
                    "T" => "replaced",
                    _ => "modified",
                };
                changes.push(json!({"target":target,"status":status,"directory":false,"properties_only":false}));
            }
            Ok(json!(changes))
        }
        "svn_diff" | "svn_file_preview" => preview(path, &args).await,
        "svn_property_details" => {
            let file = string(&args, "file");
            let target = checked_target(path, file)?;
            let metadata = fs::symlink_metadata(&target).ok();
            let tracked = file == "." || !run(path, &["ls-files", "--", file]).await?.is_empty();
            let mut details = info(path).await?;
            details["path"] = json!(file);
            details["node_kind"] = json!(if target.is_dir() { "dir" } else { "file" });
            Ok(
                json!({"info":if tracked{details}else{Value::Null},"directory":target.is_dir(),"link_target":fs::read_link(&target).ok().map(|p|p.to_string_lossy().into_owned()),"size":metadata.as_ref().map(|m|m.len()),"modified":metadata.and_then(|m|m.modified().ok()).map(chrono::DateTime::<chrono::Utc>::from).map(|d|d.to_rfc3339()),"editable":false,"properties":[]}),
            )
        }
        "svn_move" => Ok(ok(operations::move_target(
            path,
            string(&args, "source"),
            string(&args, "destination"),
        )
        .await?)),
        "svn_delete" => Ok(ok(operations::delete_targets(path, &files(&args)).await?)),
        "svn_export_revision" => {
            let commit = oid(path, &args["revision"]).await?;
            let destination = Path::new(string(&args, "destination"));
            if destination.exists()
                && fs::read_dir(destination)
                    .map_err(|e| e.to_string())?
                    .next()
                    .is_some()
            {
                return Err("Export destination must be empty".into());
            }
            fs::create_dir_all(destination).map_err(|e| e.to_string())?;
            let bytes = run_env(path, &["archive", "--format=tar", &commit], None).await?;
            tar::Archive::new(bytes.as_slice())
                .unpack(destination)
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "svn_export" => {
            let file = string(&args, "file");
            let source = checked_target(path, file)?;
            let destination = Path::new(string(&args, "destination"));
            if fs::canonicalize(destination)
                .ok()
                .is_some_and(|p| p == source)
            {
                return Err("Export destination must differ from the source".into());
            }
            if source.is_file() {
                fs::copy(source, destination).map_err(|e| e.to_string())?;
            } else {
                fs::create_dir_all(destination).map_err(|e| e.to_string())?;
                let names = run_env(path, &["ls-files", "-z", "--", file], None).await?;
                for name in names.split(|b| *b == 0).filter(|s| !s.is_empty()) {
                    let name = std::str::from_utf8(name).map_err(|_| "Non-UTF-8 Git path")?;
                    let relative = if file == "." {
                        name
                    } else {
                        name.strip_prefix(&format!("{file}/"))
                            .ok_or("Invalid export path")?
                    };
                    let target = destination.join(relative);
                    let source = crate::resolve_workspace_child(path, name)?;
                    if fs::symlink_metadata(&source).is_ok_and(|m| m.file_type().is_symlink()) {
                        return Err("Export symbolic links separately".into());
                    }
                    if source.is_file() {
                        fs::create_dir_all(target.parent().ok_or("Invalid export target")?)
                            .map_err(|e| e.to_string())?;
                        fs::copy(source, target).map_err(|e| e.to_string())?;
                    }
                }
            }
            Ok(ok(String::new()))
        }
        "svn_apply_patch" => {
            let patch = string(&args, "patch");
            let private = git_path(path, "stonesvn-apply.patch").await?;
            let _lock = state::repository_lock(path).await?;
            let patch = if patch.ends_with('\n') {
                patch.to_owned()
            } else {
                format!("{patch}\n")
            };
            fs::write(&private, patch).map_err(|e| e.to_string())?;
            let mut command = vec!["apply"];
            if args["reverse"].as_bool().unwrap_or(false) {
                command.push("--reverse");
            }
            command.push("--");
            command.push(private.to_str().ok_or("Invalid patch path")?);
            let result = run(path, &command).await;
            let _ = fs::remove_file(private);
            Ok(ok(result?))
        }
        "svn_add" => Ok(ok(String::new())), // Selection is committed from a private index; no manual staging step.
        "svn_revert_preview" => {
            let all = statuses(path).await?;
            let file = string(&args, "file");
            Ok(json!(all
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| {
                    let p = s["path"].as_str().unwrap_or("");
                    (file == "." || p == file || p.starts_with(&format!("{file}/")))
                        && s["status_code"] != "unversioned"
                })
                .collect::<Vec<_>>()))
        }
        "svn_revert" => {
            let mut selected = vec![];
            let all = statuses(path).await?;
            for f in files(&args) {
                for entry in all.as_array().unwrap() {
                    let name = entry["path"].as_str().unwrap();
                    if entry["status_code"] != "unversioned"
                        && (f == "." || name == f || name.starts_with(&format!("{f}/")))
                    {
                        selected.push(name.to_owned());
                    }
                }
            }
            Ok(ok(operations::revert(path, &selected).await?))
        }
        "svn_restore_file_revision" => {
            let file = string(&args, "file");
            if snapshot(path).await?.files.iter().any(|entry| {
                file == "." || entry.path == file || entry.path.starts_with(&format!("{file}/"))
            }) {
                return Err("Restore requires a target without local changes".into());
            }
            let commit = oid(path, &args["revision"]).await?;
            Ok(ok(operations::restore_revision(
                path,
                &commit,
                string(&args, "file"),
            )
            .await?))
        }
        "svn_resolve" => Ok(ok(operations::resolve(path, &files(&args)).await?)),
        "svn_conflict_details" => {
            serde_json::to_value(operations::conflict_details(path, string(&args, "file")).await?)
                .map_err(|e| e.to_string())
        }
        "svn_apply_conflict" => {
            let resolution =
                serde_json::from_value(args["resolution"].clone()).map_err(|e| e.to_string())?;
            Ok(json!(
                operations::apply_conflict(path, string(&args, "file"), resolution).await?
            ))
        }
        "repository_state" => {
            serde_json::to_value(state::load(path).await?).map_err(|e| e.to_string())
        }
        _ => Err(format!(
            "Git does not support this SVN-specific operation: {command}"
        )),
    }
}

/// The host's shared stash handler must validate Git paths without asking SVN.
pub async fn is_unversioned(path: &Path, file: &str) -> Result<bool, String> {
    valid_files(&[file.to_owned()])?;
    if !run_env(path, &["ls-files", "-z", "--", file], None)
        .await?
        .is_empty()
    {
        return Ok(false);
    }
    let prefix = format!("{}/", file.trim_end_matches('/'));
    let untracked = snapshot(path).await?.files.into_iter().any(|entry| {
        entry.code == "??"
            && (entry.path.trim_end_matches('/') == file.trim_end_matches('/')
                || entry.path.starts_with(&prefix))
    });
    if untracked {
        return Ok(true);
    }
    let target = checked_target(path, file)?;
    Ok(target.is_dir()
        && fs::read_dir(target)
            .map_err(|e| e.to_string())?
            .next()
            .is_none())
}
