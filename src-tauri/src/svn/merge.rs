use super::{
    executor::{execute_svn, SvnError},
    operations::info,
    parser::{parse_info_xml, parse_log_xml, parse_status_xml},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

fn invalid(reason: &str) -> SvnError {
    SvnError::InvalidArguments(reason.into())
}

pub(super) fn validate_source(source: &str) -> Result<(), SvnError> {
    let relative = source
        .strip_prefix("^/")
        .ok_or_else(|| invalid("Expected ^/ repository path"))?;
    if relative.is_empty()
        || relative.split('/').any(|p| matches!(p, "" | "." | ".."))
        || relative.contains(['\\', '?', '#'])
        || relative.chars().any(char::is_control)
        || relative.to_ascii_lowercase().contains("%2e")
    {
        return Err(invalid("Invalid repository path"));
    }
    Ok(())
}

pub async fn directories(path: &str, source: &str) -> Result<Vec<String>, SvnError> {
    if source != "^/" {
        validate_source(source)?;
    }
    let output = execute_svn(&["list", "--", &format!("{source}@HEAD")], Some(path)).await?;
    Ok(output
        .lines()
        .filter_map(|s| s.strip_suffix('/').map(String::from))
        .collect())
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub struct MergePlan {
    source: String,
    head: u64,
    target: String,
    base: u64,
    eligible: BTreeSet<u64>,
}

async fn revisions(path: &str, source: &str, kind: &str) -> Result<BTreeSet<u64>, SvnError> {
    let output = execute_svn(
        &["mergeinfo", "--show-revs", kind, "--", source, "."],
        Some(path),
    )
    .await?;
    output
        .lines()
        .map(|line| {
            line.trim()
                .trim_start_matches('r')
                .trim_end_matches('*')
                .parse()
                .map_err(|_| invalid("Invalid mergeinfo output"))
        })
        .collect()
}

// Merged history is only a display label. Do not fetch it on the critical
// path for picking revisions or for reviewing and executing a merge.
pub async fn merged_history(
    path: &str,
    source: &str,
    head: u64,
) -> Result<BTreeSet<u64>, SvnError> {
    validate_source(source)?;
    revisions(path, &format!("{source}@{head}"), "merged").await
}

pub async fn plan(path: &str, source: &str) -> Result<MergePlan, SvnError> {
    validate_source(source)?;
    let source_head = format!("{source}@HEAD");
    let args = ["info", "--xml", "-r", "HEAD", "--", &source_head];
    let (target, xml) = tokio::try_join!(info(path), execute_svn(&args, Some(path)))?;
    let remote = parse_info_xml(&xml)?;
    if remote.node_kind != "dir"
        || remote.repository_root != target.repository_root
        || remote.url == target.url
    {
        return Err(invalid("MERGE_SOURCE"));
    }
    let peg = format!("{source}@{}", remote.revision);
    let eligible = revisions(path, &peg, "eligible").await?;
    Ok(MergePlan {
        source: source.into(),
        head: remote.revision,
        target: target.url,
        base: target.revision,
        eligible,
    })
}

#[derive(Debug, Serialize)]
pub struct MergeResult {
    plan: MergePlan,
    output: String,
    missing: Vec<String>,
    source_log: Vec<crate::SvnLogEntry>,
}

pub(super) async fn check_working_copy(path: &str) -> Result<(), SvnError> {
    let xml = execute_svn(&["status", "--xml", "--ignore-externals"], Some(path)).await?;
    if parse_status_xml(&xml)?.iter().any(|s| {
        s.switched
            || s.tree_conflicted
            || s.prop_status == "conflicted"
            || s.prop_status == "modified"
            || !matches!(
                s.status_code.as_str(),
                "unversioned" | "external" | "ignored" | "normal" | "none"
            )
    }) {
        return Err(invalid("MERGE_DIRTY"));
    }
    Ok(())
}

pub async fn run(
    path: &str,
    expected: MergePlan,
    selected: Option<Vec<u64>>,
    preview: bool,
) -> Result<MergeResult, SvnError> {
    let current = plan(path, &expected.source).await?;
    // Refresh on preview without silently changing the destination. Writes
    // must still match the exact plan returned with the dry run.
    if current.target != expected.target || (!preview && current != expected) {
        return Err(invalid("MERGE_STALE"));
    }
    let selected = selected.map(|values| values.into_iter().collect::<BTreeSet<_>>());
    if current.eligible.is_empty()
        || selected
            .as_ref()
            .is_some_and(|picks| picks.is_empty() || !picks.is_subset(&current.eligible))
    {
        if preview {
            // Let the UI identify ineligible revisions without merging a subset.
            return Ok(MergeResult {
                plan: current,
                output: String::new(),
                missing: vec![],
                source_log: vec![],
            });
        }
        return Err(invalid("MERGE_STALE"));
    }
    if !preview {
        check_working_copy(path).await?;
    }
    let peg = format!("{}@{}", current.source, current.head);
    // Read every message before changing the working copy. Chunk explicit picks
    // to keep command lines bounded even for large merge-all operations.
    let mut source_log = Vec::new();
    if !preview {
        let picks: Vec<_> = selected
            .as_ref()
            .unwrap_or(&current.eligible)
            .iter()
            .copied()
            .collect();
        for chunk in picks.chunks(100) {
            let changes = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let xml =
                execute_svn(&["log", "--xml", "-c", &changes, "--", &peg], Some(path)).await?;
            source_log.extend(parse_log_xml(&xml)?);
        }
        source_log.sort_by_key(|entry| entry.revision);
    }
    let mut args = vec!["merge", "--accept", "postpone"];
    if preview {
        args.push("--dry-run")
    }
    let changes;
    if let Some(unique) = &selected {
        changes = unique
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if changes.len() > 24000 {
            return Err(invalid("MERGE_RANGE"));
        }
        args.extend(["-c", &changes]);
    }
    args.extend(["--", &peg, "."]);
    match execute_svn(&args, Some(path)).await {
        Ok(output) => Ok(MergeResult {
            plan: current,
            output,
            missing: vec![],
            source_log,
        }),
        Err(SvnError::CommandFailed(message)) if preview && message.contains("E195016:") => {
            // SVN refuses even a dry run with missing versioned nodes. Never
            // bypass tracking or restore local files to manufacture a preview.
            let xml = execute_svn(&["status", "--xml", "--ignore-externals"], Some(path)).await?;
            let missing: Vec<_> = parse_status_xml(&xml)?
                .into_iter()
                .filter(|s| s.status_code == "missing")
                .map(|s| s.path)
                .collect();
            if missing.is_empty() {
                return Err(SvnError::CommandFailed(message));
            }
            let picks = selected.as_ref().unwrap_or(&current.eligible);
            let mut source_log = Vec::new();
            if picks.len() <= 100 {
                let revisions = picks
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                if let Ok(entries) = execute_svn(
                    &["log", "--xml", "-v", "-c", &revisions, "--", &peg],
                    Some(path),
                )
                .await
                .and_then(|xml| parse_log_xml(&xml))
                {
                    source_log = entries;
                }
            }
            Ok(MergeResult {
                plan: current,
                output: String::new(),
                missing,
                source_log,
            })
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};
    #[tokio::test]
    async fn branch_merge_preview_selection_and_tracking() {
        if ["svn", "svnadmin"]
            .iter()
            .any(|bin| Command::new(bin).arg("--version").output().is_err())
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("stone-merge-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let repo = root.join("repo");
        assert!(Command::new("svnadmin")
            .arg("create")
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        let url = reqwest::Url::from_directory_path(&repo)
            .unwrap()
            .to_string();
        let svn = |args: &[&str]| {
            let out = Command::new("svn")
                .current_dir(&root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        svn(&["mkdir", &format!("{url}dev"), "-m", "init"]);
        svn(&[
            "copy",
            &format!("{url}dev"),
            &format!("{url}feature"),
            "-m",
            "branch",
        ]);
        svn(&["co", &format!("{url}feature"), "src"]);
        for name in ["a", "b", "c"] {
            let file = format!("src/{name}");
            fs::write(root.join(&file), name).unwrap();
            svn(&["add", &file]);
            svn(&["ci", "src", "-m", name]);
        }
        svn(&[
            "copy",
            &format!("{url}feature"),
            &format!("{url}tag"),
            "-m",
            "tag",
        ]);
        svn(&["co", &format!("{url}dev"), "dest"]);
        fs::write(root.join("dest/tracked.log"), "local").unwrap();
        svn(&["add", "dest/tracked.log"]);
        svn(&["ci", "dest", "-m", "tracked log"]);
        svn(&["up", "dest"]);
        let dest = root.join("dest");
        let path = dest.to_str().unwrap();
        let source = "^/feature";
        let changes = crate::svn::comparison_paths(path, source, 3, 5)
            .await
            .unwrap();
        assert!(changes
            .iter()
            .all(|change| change.status == "added" && !change.directory));
        let mut changes: Vec<_> = changes.into_iter().map(|change| change.target).collect();
        changes.sort();
        assert_eq!(
            changes,
            [format!("{url}feature/b@5"), format!("{url}feature/c@5")]
        );
        assert!(crate::svn::comparison_paths(path, ".", 3, 5)
            .await
            .unwrap()
            .is_empty());
        // A tag created after both selected revisions must follow copy history.
        let historical = crate::svn::comparison_paths(path, "^/tag", 3, 5)
            .await
            .unwrap();
        assert_eq!(historical.len(), 2);
        assert!(historical.iter().all(|e| e.target.contains("/feature/")));
        let b = historical
            .iter()
            .find(|e| e.target.contains("/b@"))
            .unwrap();
        let contents = crate::svn::compare_contents(path, &b.target, Some(3), Some(5))
            .await
            .unwrap();
        assert_eq!(contents.original, "");
        assert_eq!(contents.modified, "b");
        // The same scope must resolve to the new URL immediately after svn switch.
        svn(&["switch", &format!("{url}feature"), "dest"]);
        assert_eq!(
            crate::svn::comparison_paths(path, ".", 3, 5)
                .await
                .unwrap()
                .len(),
            2
        );
        svn(&["switch", &format!("{url}dev"), "dest"]);
        assert!(crate::svn::comparison_paths(path, ".", 3, 5)
            .await
            .unwrap()
            .is_empty());
        assert!(directories(path, "^/")
            .await
            .unwrap()
            .contains(&"feature".into()));
        assert!(plan(path, "^/dev").await.is_err());
        let get = || plan(path, source);
        let selected = Some(vec![3, 5]);
        fs::remove_file(dest.join("tracked.log")).unwrap();
        let fallback = run(path, get().await.unwrap(), selected.clone(), true)
            .await
            .unwrap();
        assert_eq!(fallback.missing, ["tracked.log"]);
        assert!(fallback.output.is_empty());
        assert_eq!(
            fallback
                .source_log
                .iter()
                .map(|e| e.revision)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([3, 5])
        );
        assert!(!dest.join("tracked.log").exists() && !dest.join("a").exists());
        assert!(run(path, fallback.plan, selected.clone(), false)
            .await
            .is_err());
        svn(&["revert", "dest/tracked.log"]);
        let old = get().await.unwrap();
        svn(&["mkdir", &format!("{url}unrelated"), "-m", "unrelated"]);
        let preview = run(path, old, selected.clone(), true).await.unwrap();
        assert!(preview.output.contains('a') && preview.output.contains('c'));
        assert!(!dest.join("a").exists());
        let result = run(path, preview.plan, selected, false).await.unwrap();
        assert_eq!(
            result
                .source_log
                .iter()
                .map(|e| (e.revision, e.message.as_str()))
                .collect::<Vec<_>>(),
            vec![(3, "a"), (5, "c")]
        );
        assert!(dest.join("a").exists() && dest.join("c").exists() && !dest.join("b").exists());
        let dirty = run(path, get().await.unwrap(), Some(vec![4]), true)
            .await
            .unwrap();
        assert!(dirty.output.contains('b'));
        assert!(!dest.join("b").exists());
        let err = run(path, dirty.plan, Some(vec![4]), false)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("MERGE_DIRTY"));
        assert!(!dest.join("b").exists());
        svn(&["ci", "dest", "-m", "picked"]);
        svn(&["up", "dest"]);
        let rejected = run(path, get().await.unwrap(), Some(vec![3, 4]), true)
            .await
            .unwrap();
        assert!(rejected.output.is_empty());
        let remaining = rejected.plan;
        assert!(remaining.eligible.contains(&4) && !remaining.eligible.contains(&3));
        assert!(merged_history(path, source, remaining.head)
            .await
            .unwrap()
            .contains(&3));
        let result = run(path, remaining, None, false).await.unwrap();
        assert_eq!(
            result
                .source_log
                .iter()
                .map(|e| (e.revision, e.message.as_str()))
                .collect::<Vec<_>>(),
            vec![(4, "b")]
        );
        assert!(dest.join("b").exists());
        svn(&["ci", "dest", "-m", "remaining"]);
        svn(&["up", "dest"]);
        fs::write(dest.join("a"), "target").unwrap();
        svn(&["ci", "dest", "-m", "target"]);
        svn(&["up", "dest"]);
        let stale = get().await.unwrap();
        fs::write(root.join("src/a"), "incoming").unwrap();
        svn(&["ci", "src", "-m", "source"]);
        assert!(run(path, stale, None, false).await.is_err());
        assert_eq!(fs::read_to_string(dest.join("a")).unwrap(), "target");
        let current = get().await.unwrap();
        let change = current.eligible.iter().next_back().copied().unwrap();
        run(path, current, Some(vec![change]), false).await.unwrap();
        let conflict = crate::svn::conflict_details(path, "a").await.unwrap();
        assert_eq!(conflict.local.as_deref(), Some("target"));
        assert_eq!(conflict.incoming.as_deref(), Some("incoming"));
        svn(&["mkdir", "src/empty"]);
        svn(&["ci", "src", "-m", "empty directory"]);
        let empty = crate::svn::comparison_paths(path, source, change, change + 1)
            .await
            .unwrap();
        assert_eq!(empty.len(), 1);
        assert!(empty[0].directory && empty[0].status == "added");
        svn(&["rm", "src/empty"]);
        svn(&["move", "src/b", "src/renamed"]);
        svn(&["propset", "review", "yes", "src/c"]);
        fs::write(root.join("src/image.bin"), [0, 255, 0, 128]).unwrap();
        svn(&["add", "src/image.bin"]);
        svn(&[
            "propset",
            "svn:mime-type",
            "application/octet-stream",
            "src/image.bin",
        ]);
        svn(&["ci", "src", "-m", "compare changes"]);
        let (old, new) = (change + 1, change + 2);
        let entries = crate::svn::comparison_paths(path, source, old, new)
            .await
            .unwrap();
        let entry = |name: &str| {
            entries
                .iter()
                .find(|e| e.target.contains(&format!("/{name}@")))
                .unwrap()
        };
        assert!(entry("empty").directory && entry("empty").status == "deleted");
        assert_eq!(entry("b").status, "deleted");
        assert_eq!(entry("renamed").status, "added");
        assert!(entry("c").properties_only);
        let patch = crate::svn::comparison_properties(path, &entry("c").target, old, new)
            .await
            .unwrap();
        assert!(patch.contains("review") && patch.contains("yes"));
        let binary =
            crate::svn::file_preview(path, &entry("image.bin").target, Some(old), Some(new))
                .await
                .unwrap();
        assert_eq!(binary.preview_kind, "binary");
        fs::remove_dir_all(root).unwrap();
    }
}
