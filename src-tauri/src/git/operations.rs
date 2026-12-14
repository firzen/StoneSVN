use super::{executor::*, parser::snapshot, state::*};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub(super) static MUTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
async fn upstream(path: &Path) -> Result<(String, String, String), String> {
    let branch = run(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]).await?;
    let remote = run(
        path,
        &["config", "--get", &format!("branch.{branch}.remote")],
    )
    .await
    .map_err(|_| "Configure a remote tracking branch before submitting".to_string())?;
    let target = run(
        path,
        &["config", "--get", &format!("branch.{branch}.merge")],
    )
    .await?;
    if remote == "." || remote.starts_with('-') || !target.starts_with("refs/heads/") {
        return Err("A server tracking branch is required".into());
    }
    Ok((branch, remote, target))
}
async fn remote_head(path: &Path, remote: &str, target: &str) -> Result<String, String> {
    let result = run(path, &["ls-remote", "--refs", remote, target]).await?;
    Ok(result.split_whitespace().next().unwrap_or("").to_owned())
}
/// A new remote branch may reuse history only when the server already accepted it.
/// No local commit outside that published history is implicitly included.
async fn server_contains(path: &Path, remote: &str, head: &str) -> Result<bool, String> {
    if head.is_empty() {
        return Ok(true);
    }
    let heads = run(path, &["ls-remote", "--heads", remote]).await?;
    for line in heads.lines() {
        let Some(tip) = line.split_whitespace().next() else {
            continue;
        };
        if !matches!(tip.len(), 40 | 64) || !tip.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid server commit identifier".into());
        }
        if tip == head {
            return Ok(true);
        }
        if run(path, &["cat-file", "-e", &format!("{tip}^{{commit}}")])
            .await
            .is_err()
        {
            // Fetch objects only: do not update a local branch or rewrite a ref.
            run(
                path,
                &["fetch", "--no-tags", "--no-write-fetch-head", remote, tip],
            )
            .await?;
        }
        if run(path, &["merge-base", "--is-ancestor", head, tip])
            .await
            .is_ok()
        {
            return Ok(true);
        }
    }
    Ok(false)
}
/// A retry pushes exactly the recorded object, never HEAD or all branches.
async fn upload(path: &Path, state: &mut State) -> Result<String, String> {
    let mut p = state.pending.clone().ok_or("No pending upload")?;
    let (active_branch, active_remote, active_target) = upstream(path).await?;
    if remote_identity(path, &active_remote).await? != p.remote_url {
        return Err("Remote URL changed; pending upload retained".into());
    }
    if active_branch != p.branch || active_remote != p.remote || active_target != p.target {
        return Err("Tracking branch changed outside StoneSVN; pending upload retained".into());
    }
    if !p.index_reconciled {
        let head = run(path, &["rev-parse", "--verify", "HEAD"])
            .await
            .unwrap_or_default();
        let parent = p.parent.as_deref().unwrap_or(&p.base);
        if head == parent {
            let expected = if parent.is_empty() {
                "0000000000000000000000000000000000000000"
            } else {
                parent
            };
            run(
                path,
                &[
                    "update-ref",
                    &format!("refs/heads/{}", p.branch),
                    &p.commit,
                    expected,
                ],
            )
            .await?;
        } else if head != p.commit {
            return Err("HEAD changed outside StoneSVN; recovery retained".into());
        }
        let mut reset = vec!["reset", "-q", "HEAD", "--"];
        reset.extend(p.files.iter().map(String::as_str));
        run(path, &reset).await?;
        p.index_reconciled = true;
        state.pending = Some(p.clone());
        save(path, state).await?;
    }
    let (branch, remote, target) = upstream(path).await?;
    if branch != p.branch
        || remote != p.remote
        || target != p.target
        || run(path, &["rev-parse", "HEAD"]).await? != p.commit
    {
        return Err("Repository changed outside StoneSVN; pending upload retained. Review its exact commit before continuing".into());
    }
    let before = remote_head(path, &remote, &target).await?;
    if before != p.commit {
        if before != p.base {
            return Err("Remote changed; update before retrying. Pending upload retained".into());
        }
        run(
            path,
            &[
                "push",
                "--porcelain",
                "--no-follow-tags",
                "--recurse-submodules=no",
                &remote,
                &format!("{}:{}", p.commit, target),
            ],
        )
        .await?;
    }
    if remote_head(path, &remote, &target).await? != p.commit {
        return Err(
            "Server has not confirmed the submitted commit; pending upload retained".into(),
        );
    }
    state.pending = None;
    save(path, state).await?;
    Ok(p.commit)
}
pub async fn submit(path: &Path, files: &[String], message: &str) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let path = root(path).await?;
    let _repository_lock = repository_lock(&path).await?;
    let mut state = load(&path).await?;
    if state.update.is_some() {
        return Err("Finish or abort the update first".into());
    }
    if state.pending.is_some() {
        let result = upload(&path, &mut state).await;
        let _ = fs::remove_file(git_path(&path, "stonesvn-index").await?);
        return result;
    }
    valid_files(files)?;
    let status = snapshot(&path).await?;
    if status.files.iter().any(|f| f.conflicted) {
        return Err("Resolve all conflicts first".into());
    }
    let mut expanded = files.to_vec();
    for entry in &status.files {
        if files.contains(&entry.path) {
            if let Some(old) = &entry.original_path {
                if !expanded.contains(old) {
                    expanded.push(old.clone());
                }
            }
        }
    }
    let files = &expanded;
    if message.trim().is_empty() {
        return Err("Commit message is required".into());
    }
    let (branch, remote, target) = upstream(&path).await?;
    let remote_fingerprint = remote_identity(&path, &remote).await?;
    let head = run(&path, &["rev-parse", "--verify", "HEAD"])
        .await
        .unwrap_or_default();
    let base = remote_head(&path, &remote, &target).await?;
    if base != head && !(base.is_empty() && server_contains(&path, &remote, &head).await?) {
        return Err("HEAD differs from the server. Update or publish external commits outside StoneSVN first; no extra commits will be uploaded".into());
    }
    // A private index preserves another tool's staging area and excludes it from this commit.
    let index = git_path(&path, "stonesvn-index").await?;
    if index.exists() {
        // A crash before journaling never moved HEAD. Retain the private snapshot, then retry.
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        fs::rename(&index, index.with_extension(format!("recovery-{stamp}")))
            .map_err(|e| e.to_string())?;
    }
    let private_lock = index.with_extension("lock");
    if private_lock.exists() {
        fs::remove_file(private_lock).map_err(|e| e.to_string())?;
    }
    let result = async {
        if head.is_empty() {
            run_env(&path, &["read-tree", "--empty"], Some(&index)).await?;
        } else {
            run_env(&path, &["read-tree", &head], Some(&index)).await?;
        }
        let mut args = vec!["add", "-A", "--"];
        args.extend(files.iter().map(String::as_str));
        run_env(&path, &args, Some(&index)).await?;
        let tree = String::from_utf8(run_env(&path, &["write-tree"], Some(&index)).await?)
            .map_err(|e| e.to_string())?
            .trim()
            .to_owned();
        if !head.is_empty() && tree == run(&path, &["rev-parse", "HEAD^{tree}"]).await? {
            return Err("Selected files contain no changes".into());
        }
        let mut commit_args = vec!["commit-tree", &tree];
        if run(&path, &["config", "--bool", "commit.gpgsign"])
            .await
            .unwrap_or_default()
            == "true"
        {
            commit_args.push("-S");
        }
        if !head.is_empty() {
            commit_args.extend(["-p", &head]);
        }
        commit_args.extend(["-m", message]);
        let commit = run(&path, &commit_args).await?;
        state.pending = Some(Pending {
            base: base.clone(),
            parent: Some(head.clone()),
            commit: commit.clone(),
            branch: branch.clone(),
            remote_url: remote_fingerprint,
            remote,
            target,
            files: files.to_vec(),
            index_reconciled: false,
        });
        // Journal before moving the ref, so a crash cannot make an unrecorded upload candidate.
        save(&path, &state).await?;
        upload(&path, &mut state).await
    }
    .await;
    let _ = fs::remove_file(index);
    result
}

pub async fn update(path: &Path, action: &str) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let path = root(path).await?;
    let _repository_lock = repository_lock(&path).await?;
    let mut state = load(&path).await?;
    if let Some(recovery) = &state.update {
        if run(&path, &["symbolic-ref", "--short", "HEAD"]).await? != recovery.branch {
            return Err(
                "Branch changed during recovery; return to the original branch first".into(),
            );
        }
    }
    if action == "start" {
        if state.update.is_some() {
            return Err("An update is already in progress".into());
        }
        for marker in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "rebase-merge",
            "rebase-apply",
        ] {
            if git_path(&path, marker).await?.exists() {
                return Err("Finish the operation started by another Git tool first".into());
            }
        }
        let (update_branch, remote, _) = upstream(&path).await?;
        run(&path, &["fetch", "--no-tags", &remote]).await?;
        let base = run(&path, &["rev-parse", "HEAD"]).await?;
        if let Some(p) = &state.pending {
            if p.commit != base {
                return Err("HEAD changed outside StoneSVN".into());
            }
        }
        let dirty = !run(&path, &["status", "--porcelain", "--untracked-files=all"])
            .await?
            .is_empty();
        let incoming = run(&path, &["rev-parse", "@{upstream}"]).await?;
        let marker = format!(
            "StoneSVN-recovery-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos()
        );
        state.update = Some(Update {
            branch: update_branch,
            marker,
            backup: None,
            merged: None,
            base,
            incoming,
            stash: None,
            protected_changes: Some(dirty),
            phase: "protect".into(),
        });
        save(&path, &state).await?;
        if dirty {
            run(
                &path,
                &[
                    "stash",
                    "push",
                    "--include-untracked",
                    "-m",
                    &state.update.as_ref().unwrap().marker,
                ],
            )
            .await?;
            state.update.as_mut().unwrap().stash =
                Some(find_recovery_stash(&path, state.update.as_ref().unwrap()).await?);
            if !snapshot(&path).await?.files.is_empty() {
                return Err("Local changes could not be fully protected; recovery retained".into());
            }
        }
        state.update.as_mut().unwrap().phase = "merge".into();
        save(&path, &state).await?;
        // Merge preserves all published history; no rebase or force push.
        run(
            &path,
            &[
                "-c",
                "core.editor=true",
                "merge",
                "--ff",
                "--commit",
                "--no-squash",
                "--no-autostash",
                "--no-overwrite-ignore",
                "--no-edit",
                &state.update.as_ref().unwrap().incoming,
            ],
        )
        .await?;
        state.update.as_mut().unwrap().merged =
            Some(checked_merge_result(&path, state.update.as_ref().unwrap()).await?);
        state.update.as_mut().unwrap().phase = "restore".into();
        save(&path, &state).await?;
    } else if action == "abort" {
        let recovery = state.update.clone().ok_or("No update to abort")?;
        if recovery.phase == "protect" {
            match find_recovery_stash(&path, &recovery).await {
                Ok(stash) => state.update.as_mut().unwrap().stash = Some(stash),
                Err(error) => {
                    // No merge has started. A clean protection phase needs no stash, and
                    // a failed stash creation can be cancelled without touching remaining files.
                    let unchanged_head = run(&path, &["rev-parse", "HEAD"]).await? == recovery.base;
                    if unchanged_head
                        && !git_path(&path, "MERGE_HEAD").await?.exists()
                        && (recovery.protected_changes == Some(false)
                            || !snapshot(&path).await?.files.is_empty())
                    {
                        state.update = None;
                        save(&path, &state).await?;
                        return Ok(
                            "Update cancelled before merging; local files were left unchanged"
                                .into(),
                        );
                    }
                    return Err(error);
                }
            }
            save(&path, &state).await?;
        }
        if matches!(
            recovery.phase.as_str(),
            "restore-conflict"
                | "restore-review"
                | "restore-applying"
                | "abort-reset"
                | "abort-review"
        ) {
            return abort_restoration(&path, &mut state).await;
        }
        if git_path(&path, "MERGE_HEAD").await?.exists() {
            run(&path, &["merge", "--abort"]).await?;
        } else if run(&path, &["rev-parse", "HEAD"]).await? != recovery.base {
            return Err("Update already advanced HEAD; finish restoring local changes".into());
        }
        state.update.as_mut().unwrap().phase = "restore".into();
        save(&path, &state).await?;
    } else if action == "finish-reviewed" {
        let recovery = state.update.clone().ok_or("No recovery to review")?;
        if !matches!(
            recovery.phase.as_str(),
            "restore-applying" | "restore-review"
        ) || snapshot(&path).await?.files.iter().any(|f| f.conflicted)
        {
            return Err("Resolve all conflicts before finishing recovery".into());
        }
        if let Some(pending) = state.pending.as_mut() {
            pending.commit = checked_merge_result(&path, &recovery).await?;
            pending.files = outgoing_files(&path, &recovery.incoming, &pending.commit).await?;
            pending.base = recovery.incoming;
        }
        state.update = None;
        save(&path, &state).await?;
        return Ok("Recovery reviewed; original stash retained".into());
    } else if action == "continue" {
        let recovery = state.update.clone().ok_or("No update to continue")?;
        if snapshot(&path).await?.files.iter().any(|f| f.conflicted) {
            return Err("Resolve all conflicts first".into());
        }
        if recovery.phase == "protect" {
            if recovery.protected_changes != Some(false) {
                state.update.as_mut().unwrap().stash =
                    Some(find_recovery_stash(&path, &recovery).await?);
            }
            if !snapshot(&path).await?.files.is_empty() {
                return Err("Review remaining local changes before continuing protection".into());
            }
            state.update.as_mut().unwrap().phase = "merge".into();
            save(&path, &state).await?;
            run(
                &path,
                &[
                    "-c",
                    "core.editor=true",
                    "merge",
                    "--ff",
                    "--commit",
                    "--no-squash",
                    "--no-autostash",
                    "--no-overwrite-ignore",
                    "--no-edit",
                    &recovery.incoming,
                ],
            )
            .await?;
        }
        if recovery.phase == "merge" && !git_path(&path, "MERGE_HEAD").await?.exists() {
            run(
                &path,
                &[
                    "-c",
                    "core.editor=true",
                    "merge",
                    "--ff",
                    "--commit",
                    "--no-squash",
                    "--no-autostash",
                    "--no-overwrite-ignore",
                    "--no-edit",
                    &recovery.incoming,
                ],
            )
            .await?;
        }
        if recovery.phase == "merge" && git_path(&path, "MERGE_HEAD").await?.exists() {
            run(&path, &["-c", "core.editor=true", "commit", "--no-edit"]).await?;
        }
        if recovery.phase == "restore-conflict" || recovery.phase == "restore-review" {
            if let Some(stash) = &recovery.stash {
                if let Err(error) = super::stash::restore_boundaries(
                    &path,
                    stash,
                    recovery
                        .merged
                        .as_deref()
                        .ok_or("Missing merged recovery state")?,
                )
                .await
                {
                    state.update.as_mut().unwrap().phase = "restore-review".into();
                    save(&path, &state).await?;
                    return Err(format!(
                        "Index recovery needs review; original stash retained: {error}"
                    ));
                }
            }
        }
        if matches!(
            recovery.phase.as_str(),
            "restore-applying" | "restore-review"
        ) {
            return Err(
                "Review the retained stash and recovered files, then explicitly finish recovery"
                    .into(),
            );
        }
        if recovery.phase == "restore-conflict" {
            if let Some(pending) = state.pending.as_mut() {
                pending.commit = checked_merge_result(&path, &recovery).await?;
                pending.files = outgoing_files(&path, &recovery.incoming, &pending.commit).await?;
                pending.base = recovery.incoming;
            }
            state.update = None;
            save(&path, &state).await?;
            return Ok("Local changes restored; recovery stash retained".into());
        }
        state.update.as_mut().unwrap().merged =
            Some(checked_merge_result(&path, state.update.as_ref().unwrap()).await?);
        state.update.as_mut().unwrap().phase = "restore".into();
        save(&path, &state).await?;
    } else {
        return Err("Invalid update action".into());
    }
    if let Some(stash) = state.update.as_ref().and_then(|u| u.stash.clone()) {
        state.update.as_mut().unwrap().phase = "restore-applying".into();
        save(&path, &state).await?;
        let mut failure = run(&path, &["stash", "apply", "--index", &stash])
            .await
            .err();
        if failure.is_some() {
            // --index can fail before applying any content when the remote changed a staged file.
            let files = snapshot(&path).await?.files;
            if !files.iter().any(|f| f.code != "??") {
                failure = run(&path, &["stash", "apply", &stash]).await.err();
            }
        }
        if let Err(index_error) = super::stash::restore_boundaries(
            &path,
            &stash,
            state
                .update
                .as_ref()
                .and_then(|u| u.merged.as_deref())
                .ok_or("Missing merged recovery state")?,
        )
        .await
        {
            failure = Some(match failure {
                Some(error) => format!("{error}; {index_error}"),
                None => index_error,
            });
        }
        let conflicts = snapshot(&path).await?.files.iter().any(|f| f.conflicted);
        if conflicts && failure.is_none() {
            failure = Some("Resolve recovered local-change conflicts before continuing".into());
        }
        if let Some(error) = failure {
            state.update.as_mut().unwrap().phase = if conflicts {
                "restore-conflict"
            } else {
                "restore-review"
            }
            .into();
            save(&path, &state).await?;
            return Err(format!(
                "Local-change recovery needs review; stash {stash} retained: {error}"
            ));
        }
        // Retain the stash as a recovery copy; never drop another tool's stash.
    }
    if snapshot(&path)
        .await?
        .files
        .iter()
        .any(|file| file.conflicted)
    {
        return Err("Unresolved Git conflicts remain; recovery state retained".into());
    }
    if action != "abort" {
        let merged = checked_merge_result(&path, state.update.as_ref().unwrap()).await?;
        if let Some(pending) = state.pending.as_mut() {
            pending.commit = merged;
            pending.base = state.update.as_ref().unwrap().incoming.clone();
            pending.files = outgoing_files(&path, &pending.base, &pending.commit).await?;
        }
    }
    state.update = None;
    save(&path, &state).await?;
    Ok("Updated; local changes restored".into())
}

pub async fn diff(path: &Path, file: &str) -> Result<String, String> {
    valid_files(&[file.to_owned()])?;
    let bytes = if run(path, &["ls-files", "--error-unmatch", "--", file])
        .await
        .is_err()
    {
        run_env(
            path,
            &[
                "diff",
                "--no-index",
                "--",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
                file,
            ],
            None,
        )
        .await?
    } else {
        let base = match run(path, &["rev-parse", "--verify", "HEAD"]).await {
            Ok(head) => head,
            Err(_) => run(path, &["hash-object", "-w", "-t", "tree", "--stdin"]).await?,
        };
        run_env(
            path,
            &["diff", "--no-ext-diff", "--no-textconv", &base, "--", file],
            None,
        )
        .await?
    };
    // Unified patches require their final line ending; command metadata trimming corrupts them.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
pub async fn history(path: &Path) -> Result<Vec<super::parser::LogEntry>, String> {
    if run(path, &["rev-parse", "--verify", "HEAD"]).await.is_err() {
        return Ok(vec![]);
    }
    super::parser::parse_history(
        &run_env(
            path,
            &["log", "-100", "--format=%H%x00%an%x00%aI%x00%B%x00"],
            None,
        )
        .await?,
    )
}
fn valid_oid(oid: &str) -> Result<(), String> {
    if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("A full Git commit identifier is required".into());
    }
    Ok(())
}
pub async fn commit_diff(path: &Path, oid: &str) -> Result<String, String> {
    valid_oid(oid)?;
    run(
        path,
        &[
            "show",
            "--no-ext-diff",
            "--no-textconv",
            "--format=fuller",
            "--stat",
            "--patch",
            oid,
            "--",
        ],
    )
    .await
}
pub async fn restore_revision(path: &Path, oid: &str, file: &str) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    valid_oid(oid)?;
    if file != "." {
        valid_files(&[file.to_owned()])?;
    }
    if load(path).await?.update.is_some() {
        return Err("Finish update recovery first".into());
    }
    run(
        path,
        &["restore", "--source", oid, "--worktree", "--", file],
    )
    .await
}
pub async fn revert(path: &Path, files: &[String]) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    valid_files(files)?;
    if load(path).await?.update.is_some() {
        return Err("Finish recovery first".into());
    }
    let mut tracked = vec![];
    let mut additions = vec![];
    for file in files {
        if run(path, &["cat-file", "-e", &format!("HEAD:{file}")])
            .await
            .is_ok()
        {
            tracked.push(file.as_str());
        } else {
            additions.push(file.as_str());
        }
    }
    if !additions.is_empty() {
        let mut args = vec!["rm", "--cached", "--force", "--"];
        args.extend(additions);
        run(path, &args).await?;
    }
    if tracked.is_empty() {
        return Ok(String::new());
    }
    let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
    args.extend(tracked);
    run(path, &args).await
}
pub async fn resolve(path: &Path, files: &[String]) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    valid_files(files)?;
    let mut args = vec!["add", "-A", "--"];
    args.extend(files.iter().map(String::as_str));
    run(path, &args).await
}
pub async fn branch(path: &Path, name: &str, create: bool) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    let state = load(path).await?;
    if state.pending.is_some() || state.update.is_some() || !snapshot(path).await?.files.is_empty()
    {
        return Err("Finish pending operations and local changes before switching branches".into());
    }
    run(path, &["check-ref-format", "--branch", name]).await?;
    if create {
        let remote = match upstream(path).await {
            Ok((_, remote, _)) => Some(remote),
            Err(_) if run(path, &["remote", "get-url", "origin"]).await.is_ok() => {
                Some("origin".into())
            }
            Err(_) => None,
        };
        let output = run(path, &["switch", "-c", name]).await?;
        if let Some(remote) = remote {
            run(
                path,
                &[
                    "config",
                    "--local",
                    &format!("branch.{name}.remote"),
                    &remote,
                ],
            )
            .await?;
            run(
                path,
                &[
                    "config",
                    "--local",
                    &format!("branch.{name}.merge"),
                    &format!("refs/heads/{name}"),
                ],
            )
            .await?;
        }
        Ok(output)
    } else {
        run(path, &["switch", name]).await
    }
}
pub async fn create(path: &Path, url: Option<&str>) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    if let Some(url) = url {
        if url.starts_with('-') || url.is_empty() {
            return Err("Invalid clone URL".into());
        }
        let parent = path.parent().ok_or("Invalid destination")?;
        run(
            parent,
            &["clone", "--", url, path.to_str().ok_or("Invalid path")?],
        )
        .await
    } else {
        let absolute = std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path);
        if absolute
            .ancestors()
            .any(|p| p.join(".git").exists() || p.join(".svn").is_dir())
        {
            return Err("Destination already belongs to a repository".into());
        }
        fs::create_dir_all(path).map_err(|e| e.to_string())?;
        run(path, &["init"]).await
    }
}

pub async fn configure_remote(path: &Path, url: &str, branch: &str) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    if url.is_empty() || url.starts_with('-') {
        return Err("Invalid remote URL".into());
    }
    let state = load(path).await?;
    if state.pending.is_some() || state.update.is_some() {
        return Err("Finish pending operations first".into());
    }
    run(path, &["check-ref-format", "--branch", branch]).await?;
    if run(path, &["remote", "get-url", "origin"]).await.is_ok() {
        run(path, &["remote", "set-url", "origin", url]).await?;
    } else {
        run(path, &["remote", "add", "origin", url]).await?;
    }
    let local = run(path, &["symbolic-ref", "--short", "HEAD"]).await?;
    run(
        path,
        &["config", &format!("branch.{local}.remote"), "origin"],
    )
    .await?;
    run(
        path,
        &[
            "config",
            &format!("branch.{local}.merge"),
            &format!("refs/heads/{branch}"),
        ],
    )
    .await
}

pub async fn configure_author(path: &Path, name: &str, email: &str) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    if name.trim().is_empty()
        || email.trim().is_empty()
        || name.contains(['\n', '\r'])
        || email.contains(['\n', '\r'])
    {
        return Err("Author name and email are required".into());
    }
    run(path, &["config", "--local", "user.name", name]).await?;
    run(path, &["config", "--local", "user.email", email]).await
}

fn orient_recovery_markers(text: String) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut result = String::new();
    let mut index = 0;
    while index < lines.len() {
        if !lines[index].starts_with("<<<<<<< ") {
            result.push_str(lines[index]);
            index += 1;
            continue;
        }
        let start = index;
        let (mut base, mut split, mut end) = (None, None, None);
        for (next, line) in lines.iter().enumerate().skip(start + 1) {
            if line.starts_with("<<<<<<< ") {
                break;
            }
            if line.starts_with("||||||| ") {
                base = Some(next);
            }
            if line.trim_end_matches(['\r', '\n']) == "=======" {
                split = Some(next);
            }
            if line.starts_with(">>>>>>> ") {
                end = Some(next);
                break;
            }
        }
        if let (Some(split), Some(end)) = (split, end) {
            if base.is_none_or(|base| base < split) {
                result.push_str("<<<<<<<");
                result.push_str(&lines[end][7..]);
                result.push_str(&lines[split + 1..end].concat());
                if let Some(base) = base {
                    result.push_str(&lines[base..split].concat());
                }
                result.push_str(lines[split]);
                result.push_str(&lines[start + 1..base.unwrap_or(split)].concat());
                result.push_str(">>>>>>>");
                result.push_str(&lines[start][7..]);
                index = end + 1;
                continue;
            }
        }
        result.push_str(lines[index]);
        index += 1;
    }
    result
}

pub async fn conflict_details(
    path: &Path,
    file: &str,
) -> Result<crate::svn::ConflictDetails, String> {
    use sha2::{Digest, Sha256};
    valid_files(&[file.to_owned()])?;
    let root = root(path).await?;
    let target = crate::resolve_workspace_child(&root, file)?;
    crate::validate_restore_target(
        &fs::canonicalize(&root).map_err(|e| e.to_string())?,
        &target,
    )?;
    if fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("Resolve symbolic-link conflicts outside the text editor".into());
    }
    let stages = run_env(&root, &["ls-files", "--unmerged", "-z", "--", file], None).await?;
    if stages.is_empty() {
        return Err("File is no longer conflicted".into());
    }
    let working = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.to_string()),
    };
    let mut digest = Sha256::new();
    digest.update(&stages);
    digest.update(&working);
    let text = |bytes: Vec<u8>| -> Option<String> {
        if bytes.len() > 2 * 1024 * 1024 || bytes.contains(&0) {
            None
        } else {
            String::from_utf8(bytes).ok()
        }
    };
    let base = run_env(&root, &["show", &format!(":1:{file}")], None)
        .await
        .ok()
        .and_then(text);
    let local = run_env(&root, &["show", &format!(":2:{file}")], None)
        .await
        .ok()
        .and_then(text);
    let incoming = run_env(&root, &["show", &format!(":3:{file}")], None)
        .await
        .ok()
        .and_then(text);
    // Stash application calls the updated server tree "ours" and the protected
    // user's edits "theirs". Preserve the shared conflict UI's user-facing sides.
    let recovering_local_changes = load(&root).await?.update.is_some_and(|update| {
        update.phase.starts_with("restore") || update.phase == "abort-review"
    });
    let (local, incoming) = if recovering_local_changes {
        (incoming, local)
    } else {
        (local, incoming)
    };
    let working = text(working).map(|working| {
        if recovering_local_changes {
            orient_recovery_markers(working)
        } else {
            working
        }
    });
    Ok(crate::svn::ConflictDetails {
        text: true,
        base,
        local,
        incoming,
        working,
        token: format!("{:x}", digest.finalize()),
        ..Default::default()
    })
}
pub async fn apply_conflict(
    path: &Path,
    file: &str,
    resolution: crate::svn::ConflictResolution,
) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _repository_lock = repository_lock(path).await?;
    let details = conflict_details(path, file).await?;
    if details.token != resolution.token {
        return Err("Conflict changed externally; reload before applying".into());
    }
    if let Some(text) = resolution.text {
        if text.lines().any(|line| {
            line.starts_with("<<<<<<< ")
                || line.starts_with("=======")
                || line.starts_with(">>>>>>> ")
        }) {
            return Err("Conflict markers remain".into());
        }
        fs::write(path.join(file), text).map_err(|e| e.to_string())?;
    } else if !resolution.manual_text {
        return Err("Review the conflict result first".into());
    }
    run(path, &["add", "-A", "--", file]).await
}

async fn find_recovery_stash(path: &Path, recovery: &Update) -> Result<String, String> {
    let list = run(path, &["stash", "list", "--format=%H%x09%gs"]).await?;
    for line in list.lines() {
        if let Some((oid, subject)) = line.split_once('\t') {
            if subject.ends_with(&recovery.marker) {
                let parents = run(path, &["show", "-s", "--format=%P", oid]).await?;
                if parents.split_whitespace().next() == Some(recovery.base.as_str()) {
                    return Ok(oid.into());
                }
            }
        }
    }
    Err("Protection was interrupted before a recovery stash was recorded; local files were retained. Inspect Git stash before retrying".into())
}
async fn abort_restoration(path: &Path, state: &mut State) -> Result<String, String> {
    let recovery = state.update.clone().ok_or("No recovery to abort")?;
    let head = run(path, &["rev-parse", "HEAD"]).await?;
    let parents = run(path, &["show", "-s", "--format=%P", "HEAD"]).await?;
    if head != recovery.base
        && head != recovery.incoming
        && parents.split_whitespace().collect::<Vec<_>>()
            != vec![recovery.base.as_str(), recovery.incoming.as_str()]
    {
        return Err("HEAD changed outside the update; automatic abort is blocked".into());
    }
    let files = snapshot(path).await?.files;
    let backup = if let Some(backup) = &recovery.backup {
        PathBuf::from(backup)
    } else {
        let backup = git_path(path, &format!("stonesvn-abort-{}", recovery.marker)).await?;
        fs::create_dir_all(&backup).map_err(|e| e.to_string())?;
        let output =
            fs::File::create(backup.join("working-tree.tar")).map_err(|e| e.to_string())?;
        let mut archive = tar::Builder::new(output);
        archive.follow_symlinks(false);
        for file in &files {
            valid_files(&[file.path.clone()])?;
            let source = path.join(&file.path);
            if let Ok(metadata) = fs::symlink_metadata(&source) {
                if metadata.is_dir() {
                    return Err("Abort requires manual recovery for a modified submodule".into());
                }
                archive
                    .append_path_with_name(&source, &file.path)
                    .map_err(|e| e.to_string())?;
            }
        }
        archive
            .into_inner()
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())?;
        fs::copy(git_path(path, "index").await?, backup.join("index"))
            .map_err(|e| e.to_string())?;
        fs::write(
            backup.join("files.json"),
            serde_json::to_vec(&files.iter().map(|f| &f.path).collect::<Vec<_>>())
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        state.update.as_mut().unwrap().backup = Some(backup.to_string_lossy().into_owned());
        state.update.as_mut().unwrap().phase = "abort-reset".into();
        save(path, state).await?;
        for file in &files {
            if file.code == "??" {
                let destination = backup.join("untracked").join(&file.path);
                fs::create_dir_all(destination.parent().ok_or("Invalid backup path")?)
                    .map_err(|e| e.to_string())?;
                fs::rename(path.join(&file.path), destination).map_err(|e| e.to_string())?;
            }
        }
        backup
    };
    run(path, &["reset", "--hard", &recovery.base]).await?;
    if let Some(stash) = &recovery.stash {
        let applied = run(path, &["stash", "apply", "--index", stash]).await;
        let boundaries = super::stash::restore_boundaries(path, stash, &recovery.base).await;
        if let Err(error) = applied.and(boundaries) {
            state.update.as_mut().unwrap().phase = "abort-review".into();
            save(path, state).await?;
            return Err(format!(
                "Abort recovery needs review; current files saved in {}: {error}",
                backup.display()
            ));
        }
    }
    fn restore_extra(directory: &Path, root: &Path, source: &Path) -> Result<(), String> {
        if !source.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let p = entry.path();
            if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
                restore_extra(directory, root, &p)?;
            } else {
                let target = root.join(p.strip_prefix(directory).map_err(|e| e.to_string())?);
                if fs::symlink_metadata(&target).is_err() {
                    fs::create_dir_all(target.parent().ok_or("Invalid recovery path")?)
                        .map_err(|e| e.to_string())?;
                    fs::rename(&p, target).map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }
    restore_extra(&backup.join("untracked"), path, &backup.join("untracked"))?;
    state.update = None;
    save(path, state).await?;
    Ok(format!(
        "Update aborted; original local changes restored. Conflict work retained in {}",
        backup.display()
    ))
}

async fn checked_merge_result(path: &Path, recovery: &Update) -> Result<String, String> {
    let head = run(path, &["rev-parse", "HEAD"]).await?;
    if let Some(expected) = &recovery.merged {
        if head == *expected {
            return Ok(head);
        } else {
            return Err(
                "HEAD changed outside StoneSVN during recovery; pending upload retained".into(),
            );
        }
    }
    let parents = run(path, &["show", "-s", "--format=%P", "HEAD"]).await?;
    if head == recovery.base
        || head == recovery.incoming
        || parents.split_whitespace().collect::<Vec<_>>()
            == vec![recovery.base.as_str(), recovery.incoming.as_str()]
    {
        Ok(head)
    } else {
        Err("Unexpected commits appeared during update; automatic upload blocked".into())
    }
}

async fn remote_identity(path: &Path, remote: &str) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let fetch = run(path, &["remote", "get-url", remote]).await?;
    let push = run(path, &["remote", "get-url", "--push", "--all", remote]).await?;
    if push.lines().count() != 1 || push != fetch {
        return Err("StoneSVN requires one identical fetch and push URL so the receiving server can be verified".into());
    }
    Ok(format!("{:x}", Sha256::digest(fetch.as_bytes())))
}

async fn outgoing_files(path: &Path, base: &str, commit: &str) -> Result<Vec<String>, String> {
    run_env(
        path,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            base,
            commit,
            "--",
        ],
        None,
    )
    .await?
    .split(|b| *b == 0)
    .filter(|s| !s.is_empty())
    .map(|s| {
        String::from_utf8(s.to_vec()).map_err(|_| "Non-UTF-8 Git paths are unsupported".into())
    })
    .collect()
}

pub async fn move_target(path: &Path, source: &str, destination: &str) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _lock = repository_lock(path).await?;
    valid_files(&[source.into(), destination.into()])?;
    if load(path).await?.update.is_some() {
        return Err("Finish update recovery first".into());
    }
    crate::resolve_workspace_child(path, source)?;
    crate::resolve_workspace_child(path, destination)?;
    run(path, &["mv", "--", source, destination]).await
}
pub async fn delete_targets(path: &Path, files: &[String]) -> Result<String, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _lock = repository_lock(path).await?;
    valid_files(files)?;
    if load(path).await?.update.is_some() {
        return Err("Finish update recovery first".into());
    }
    let mut args = vec!["rm", "-r", "--force", "--"];
    args.extend(files.iter().map(String::as_str));
    run(path, &args).await
}
