//! Shared-page stashes retain the selected index delta independently of working changes.
use super::{executor::*, operations::MUTATION, runtime, state};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
pub struct Selection {
    pub path: String,
    pub ranges: Vec<(usize, usize)>,
}
#[derive(Serialize, Deserialize)]
pub struct IndexDelta {
    pub patch: String,
    pub token: String,
}
fn read_index(path: &Path) -> Result<Vec<u8>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}
struct TemporaryIndex {
    lock: Option<fs::File>,
    files: Vec<PathBuf>,
}
impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        self.lock.take();
        for path in &self.files {
            let _ = fs::remove_file(path);
        }
    }
}
const INDEX_LOCK_MARKER: &[u8] = b"StoneSVN stash index lock v1\n";
fn index_lock(path: &Path) -> Result<fs::File, String> {
    use std::io::Write;
    // The repository operation lock is already held, so another StoneSVN
    // process cannot own this marker. Never remove another Git tool's lock.
    if fs::read(path).is_ok_and(|bytes| bytes == INDEX_LOCK_MARKER) {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    let mut lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Another tool is changing the Git index")?;
    if let Err(error) = lock
        .write_all(INDEX_LOCK_MARKER)
        .and_then(|_| lock.sync_all())
    {
        drop(lock);
        let _ = fs::remove_file(path);
        return Err(error.to_string());
    }
    Ok(lock)
}
fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn range(header: &str) -> Result<(usize, usize), String> {
    let value = header
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.strip_prefix('-'))
        .ok_or("Invalid stash hunk")?;
    let mut parts = value.split(',');
    let start = parts
        .next()
        .unwrap()
        .parse()
        .map_err(|_| "Invalid stash hunk")?;
    let count = parts
        .next()
        .unwrap_or("1")
        .parse()
        .map_err(|_| "Invalid stash hunk")?;
    Ok((start, count))
}
fn touches(a: (usize, usize), b: (usize, usize)) -> bool {
    if a.1 == 0 || b.1 == 0 {
        a.0 == b.0
            || (a.0 >= b.0 && a.0 < b.0.saturating_add(b.1))
            || (b.0 >= a.0 && b.0 < a.0.saturating_add(a.1))
    } else {
        a.0 < b.0.saturating_add(b.1) && b.0 < a.0.saturating_add(a.1)
    }
}
pub async fn prepare(path: &Path, selection: Vec<Selection>) -> Result<IndexDelta, String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _lock = state::repository_lock(path).await?;
    let index = git_path(path, "index").await?;
    let token = fingerprint(&read_index(&index)?);
    let mut selected = String::new();
    for item in selection {
        valid_files(&[item.path.clone()])?;
        let diff = run_env(
            path,
            &[
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "--binary",
                "--full-index",
                "--unified=0",
                "--",
                &item.path,
            ],
            None,
        )
        .await?;
        let diff = String::from_utf8(diff).map_err(|_| "Invalid Git patch encoding")?;
        let lines: Vec<&str> = diff.split_inclusive('\n').collect();
        let starts: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.starts_with("@@ ").then_some(i))
            .collect();
        if starts.is_empty() {
            if !diff.is_empty() {
                return Err("This staged file cannot be partially stashed; preserve it outside StoneSVN first".into());
            }
            continue;
        }
        let mut hunks = String::new();
        for (i, start) in starts.iter().enumerate() {
            let staged = range(lines[*start])?;
            if item.ranges.iter().any(|r| touches(staged, *r)) {
                // Do not hide an unselected part of one indivisible staged edit.
                let contained = item.ranges.iter().any(|r| {
                    r.0 <= staged.0 && r.0.saturating_add(r.1) >= staged.0.saturating_add(staged.1)
                });
                if !contained {
                    return Err("Selected hunks overlap only part of a staged edit; select that complete edit before stashing".into());
                }
                hunks.push_str(
                    &lines[*start..starts.get(i + 1).copied().unwrap_or(lines.len())].concat(),
                );
            }
        }
        if !hunks.is_empty() {
            selected.push_str(&lines[..starts[0]].concat());
            selected.push_str(&hunks);
        }
    }
    if fingerprint(&read_index(&git_path(path, "index").await?)?) != token {
        return Err("Staging changed externally; refresh before stashing".into());
    }
    Ok(IndexDelta {
        patch: selected,
        token,
    })
}
pub async fn apply(
    path: &Path,
    patch: &str,
    delta: IndexDelta,
    reverse: bool,
) -> Result<(), String> {
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| "Another Git operation is running")?;
    let _lock = state::repository_lock(path).await?;
    if state::load(path).await?.update.is_some() {
        return Err("Finish update recovery before changing stashes".into());
    }
    let index = git_path(path, "index").await?;
    let lock_path = index.with_extension("lock");
    let private = git_path(path, "stonesvn-stash-index").await?;
    let working_patch = git_path(path, "stonesvn-stash-work.patch").await?;
    let index_patch = git_path(path, "stonesvn-stash-index.patch").await?;
    let lock = index_lock(&lock_path)?;
    let _temporary = TemporaryIndex {
        lock: Some(lock),
        files: vec![
            lock_path,
            private.clone(),
            private.with_extension("lock"),
            working_patch.clone(),
            index_patch.clone(),
        ],
    };
    let original = read_index(&index)?;
    if reverse && fingerprint(&original) != delta.token {
        return Err("Staging changed externally; refresh before stashing".into());
    }
    let result = async {
        if original.is_empty() {
            run_env(path, &["read-tree", "--empty"], Some(&private)).await?;
        } else {
            fs::write(&private, &original).map_err(|e| e.to_string())?;
        }
        fs::write(&working_patch, patch).map_err(|e| e.to_string())?;
        fs::write(&index_patch, &delta.patch).map_err(|e| e.to_string())?;
        let workfile = working_patch.to_str().ok_or("Invalid stash patch path")?;
        let stagefile = index_patch.to_str().ok_or("Invalid stash patch path")?;
        if !delta.patch.is_empty() {
            let mut args = vec!["apply", "--cached", "--unidiff-zero"];
            if reverse {
                args.push("--reverse");
            }
            args.extend(["--", stagefile]);
            if let Err(error) = run_env(path, &args, Some(&private)).await {
                if reverse {
                    return Err(error);
                }
                // A failed hide may have changed the worktree but left the original
                // index. Accept that already-restored delta without overwriting it.
                fs::write(&private, &original).map_err(|e| e.to_string())?;
                run_env(
                    path,
                    &[
                        "apply",
                        "--cached",
                        "--unidiff-zero",
                        "--reverse",
                        "--check",
                        "--",
                        stagefile,
                    ],
                    Some(&private),
                )
                .await
                .map_err(|_| error)?;
            }
        }
        if !patch.is_empty() {
            let mut args = vec!["apply", "--check"];
            if reverse {
                args.push("--reverse");
            }
            args.extend(["--", workfile]);
            match run_env(path, &args, None).await {
                Ok(_) => {
                    args.retain(|a| *a != "--check");
                    run_env(path, &args, None).await?;
                }
                Err(error) => {
                    // Finish an interrupted hide/apply whose worktree half landed.
                    // The inverse must match exactly; otherwise keep both states intact.
                    if reverse {
                        args.retain(|a| *a != "--reverse");
                    } else {
                        args.insert(1, "--reverse");
                    }
                    run_env(path, &args, None).await.map_err(|_| error)?;
                }
            }
        }
        if !delta.patch.is_empty() {
            runtime::atomic_write(&index, &fs::read(&private).map_err(|e| e.to_string())?)?;
        }
        Ok(())
    }
    .await;
    result
}

/// Rebuild the protected index against the updated HEAD, preserving conflict entries
/// from the worktree merge while keeping unrelated unstaged edits out of the index.
pub(super) async fn restore_boundaries(
    path: &Path,
    stash: &str,
    baseline: &str,
) -> Result<(), String> {
    let index = git_path(path, "index").await?;
    let lock_path = index.with_extension("lock");
    let expected = git_path(path, "stonesvn-recovery-expected-index").await?;
    let candidate = git_path(path, "stonesvn-recovery-candidate-index").await?;
    let patchfile = git_path(path, "stonesvn-recovery-index.patch").await?;
    let lock = index_lock(&lock_path)?;
    let _temporary = TemporaryIndex {
        lock: Some(lock),
        files: vec![
            lock_path,
            expected.clone(),
            candidate.clone(),
            expected.with_extension("lock"),
            candidate.with_extension("lock"),
            patchfile.clone(),
        ],
    };
    fs::write(&candidate, read_index(&index)?).map_err(|e| e.to_string())?;
    run_env(path, &["read-tree", baseline], Some(&expected)).await?;
    let before = format!("{stash}^1");
    let staged = format!("{stash}^2");
    let patch = run_env(
        path,
        &[
            "diff",
            "--binary",
            "--full-index",
            "--no-ext-diff",
            "--no-textconv",
            &before,
            &staged,
        ],
        None,
    )
    .await?;
    if !patch.is_empty() {
        fs::write(&patchfile, &patch).map_err(|e| e.to_string())?;
        if let Err(error) = run_env(
            path,
            &[
                "apply",
                "--cached",
                "--3way",
                "--",
                patchfile.to_str().ok_or("Invalid recovery path")?,
            ],
            Some(&expected),
        )
        .await
        {
            if run_env(path, &["ls-files", "--unmerged", "-z"], Some(&expected))
                .await?
                .is_empty()
            {
                return Err(error);
            }
        }
    }
    let actual = super::parser::snapshot(path).await?;
    let conflicts: std::collections::HashSet<String> = actual
        .files
        .iter()
        .filter(|file| file.conflicted)
        .map(|file| file.path.clone())
        .collect();
    let mut affected: std::collections::BTreeSet<String> = actual
        .files
        .into_iter()
        .filter(|file| file.code != "??")
        .map(|file| file.path)
        .collect();
    for revision in [stash, &staged] {
        let names = run_env(
            path,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                &before,
                revision,
            ],
            None,
        )
        .await?;
        for name in names
            .split(|byte| *byte == 0)
            .filter(|name| !name.is_empty())
        {
            affected.insert(String::from_utf8(name.to_vec()).map_err(|_| "Non-UTF-8 Git path")?);
        }
    }
    for file in affected {
        if conflicts.contains(&file) {
            continue;
        }
        valid_files(&[file.clone()])?;
        let entries = run_env(
            path,
            &["ls-files", "--stage", "-z", "--", &file],
            Some(&expected),
        )
        .await?;
        if entries.is_empty() {
            run_env(
                path,
                &["update-index", "--force-remove", "--", &file],
                Some(&candidate),
            )
            .await?;
        } else {
            let entry = std::str::from_utf8(&entries).map_err(|_| "Non-UTF-8 Git index entry")?;
            let metadata = entry
                .split_once('\t')
                .ok_or("Invalid Git index entry")?
                .0
                .split_whitespace()
                .collect::<Vec<_>>();
            let (mode, object) = if metadata.len() == 3 && metadata[2] == "0" {
                (metadata[0].to_owned(), metadata[1].to_owned())
            } else {
                // Restore the user's original staged side at overlapping edits,
                // while retaining clean server edits elsewhere in the same file.
                let mut local = None;
                for record in entries
                    .split(|byte| *byte == 0)
                    .filter(|record| !record.is_empty())
                {
                    let record =
                        std::str::from_utf8(record).map_err(|_| "Invalid Git index entry")?;
                    let fields = record
                        .split_once('\t')
                        .ok_or("Invalid Git index entry")?
                        .0
                        .split_whitespace()
                        .collect::<Vec<_>>();
                    if fields.len() == 3 && fields[2] == "3" {
                        local = Some((fields[0].to_owned(), fields[1].to_owned()));
                    }
                }
                let Some((mode, local_object)) = local else {
                    run_env(
                        path,
                        &["update-index", "--force-remove", "--", &file],
                        Some(&candidate),
                    )
                    .await?;
                    continue;
                };
                let mut contents = Vec::new();
                for stage in [3, 1, 2] {
                    let value = run_env(
                        path,
                        &["show", &format!(":{stage}:{file}")],
                        Some(&expected),
                    )
                    .await
                    .unwrap_or_default();
                    if value.contains(&0) {
                        return Err("Review binary staging conflicts before continuing; original stash retained".into());
                    }
                    contents.push(value);
                }
                let paths = [
                    expected.with_extension("local"),
                    expected.with_extension("base"),
                    expected.with_extension("server"),
                ];
                let _files = TemporaryIndex {
                    lock: None,
                    files: paths.to_vec(),
                };
                for (target, content) in paths.iter().zip(contents) {
                    fs::write(target, content).map_err(|e| e.to_string())?;
                }
                let merged = run_env(
                    path,
                    &[
                        "merge-file",
                        "--ours",
                        "-p",
                        paths[0].to_str().ok_or("Invalid recovery path")?,
                        paths[1].to_str().ok_or("Invalid recovery path")?,
                        paths[2].to_str().ok_or("Invalid recovery path")?,
                    ],
                    None,
                )
                .await?;
                fs::write(&paths[0], merged).map_err(|e| e.to_string())?;
                let object = run(
                    path,
                    &[
                        "hash-object",
                        "-w",
                        "--",
                        paths[0].to_str().ok_or("Invalid recovery path")?,
                    ],
                )
                .await?;
                let _ = local_object;
                (mode, object)
            };
            let cacheinfo = format!("{},{},{}", mode, object, file);
            run_env(
                path,
                &["update-index", "--add", "--cacheinfo", &cacheinfo],
                Some(&candidate),
            )
            .await?;
        }
    }
    runtime::atomic_write(&index, &fs::read(candidate).map_err(|e| e.to_string())?)
}
