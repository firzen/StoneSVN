use super::executor::{execute_svn, SvnError};
use quick_xml::{events::Event, Reader};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Serialize)]
pub struct UpdatedFile {
    pub directory: bool,
    pub path: String,
    pub action: String,
    pub old_revision: u64,
    pub new_revision: u64,
    pub target: String,
}

#[derive(Serialize)]
pub struct UpdateResult {
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
    pub files: Vec<UpdatedFile>,
    pub warning: Option<String>,
}

#[derive(Default)]
struct Node {
    directory: bool,
    revision: u64,
    url: String,
    checksum: String,
}

fn parse_nodes(xml: &str) -> Result<BTreeMap<String, Node>, SvnError> {
    let mut reader = Reader::from_str(xml);
    let mut nodes = BTreeMap::new();
    let mut path = String::new();
    let mut node = Node::default();
    let mut in_url = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == b"entry" => {
                node = Node::default();
                for attr in e.attributes() {
                    let attr = attr.map_err(|e| SvnError::ParseError(e.to_string()))?;
                    let value = attr
                        .unescape_value()
                        .map_err(|e| SvnError::ParseError(e.to_string()))?;
                    match attr.key.as_ref() {
                        b"kind" => node.directory = value == "dir",
                        b"path" => path = value.into_owned(),
                        b"revision" => node.revision = value.parse().unwrap_or(0),
                        _ => {}
                    }
                }
                #[cfg(windows)]
                {
                    path = path.replace('\\', "/");
                }
            }
            Ok(Event::Start(e)) if e.name().as_ref() == b"checksum" => {
                node.checksum = reader
                    .read_text(e.name())
                    .map_err(|e| SvnError::ParseError(e.to_string()))?
                    .into_owned();
            }
            Ok(Event::Start(e)) if e.name().as_ref() == b"url" => in_url = true,
            Ok(Event::Text(e)) if in_url => {
                node.url = e
                    .unescape()
                    .map_err(|e| SvnError::ParseError(e.to_string()))?
                    .into_owned();
            }
            Ok(Event::End(e)) if e.name().as_ref() == b"url" => in_url = false,
            Ok(Event::End(e)) if e.name().as_ref() == b"entry" => {
                nodes.insert(path.clone(), std::mem::take(&mut node));
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(SvnError::ParseError(e.to_string())),
            _ => {}
        }
    }
    Ok(nodes)
}

async fn snapshot(path: &str) -> Result<BTreeMap<String, Node>, SvnError> {
    let xml = execute_svn(
        &["info", "--xml", "--depth", "infinity", "--", "."],
        Some(path),
    )
    .await?;
    parse_nodes(&xml)
}

// svn info already reports each BASE checksum in both update snapshots.
// Keep only references to changed files, never a copy of the user's working text.
#[derive(Clone)]
pub(super) struct LocalPair {
    pub path: String,
    pub original: PathBuf,
    pub modified: PathBuf,
    old: u64,
    new: u64,
}

type UpdatePairs = BTreeMap<String, LocalPair>;
static RECENT_UPDATES: Mutex<BTreeMap<String, UpdatePairs>> = Mutex::new(BTreeMap::new());

fn pristine(root: &Path, checksum: &str) -> Option<PathBuf> {
    if checksum.len() != 40 || !checksum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        root.join(".svn/pristine")
            .join(&checksum[..2])
            .join(format!("{checksum}.svn-base")),
    )
}

fn remember_pairs(
    workspace: &str,
    output: &str,
    before: &BTreeMap<String, Node>,
    after: &BTreeMap<String, Node>,
) {
    let Some(root) = Path::new(workspace)
        .ancestors()
        .find(|p| p.join(".svn/wc.db").is_file())
    else {
        return;
    };
    let mut pairs = UpdatePairs::new();
    for (path, status) in notifications(output) {
        // Replacements, property changes and conflicts require repository semantics.
        if !matches!(status.as_slice(), b"U   " | b"G   ") {
            continue;
        }
        let (Some(old), Some(new)) = (before.get(&path), after.get(&path)) else {
            continue;
        };
        if old.url != new.url || old.checksum == new.checksum || new.directory {
            continue;
        }
        let (Some(original), Some(modified)) =
            (pristine(root, &old.checksum), pristine(root, &new.checksum))
        else {
            continue;
        };
        pairs.insert(
            format!("{}@{}", new.url, new.revision),
            LocalPair {
                path,
                original,
                modified,
                old: old.revision,
                new: new.revision,
            },
        );
    }
    if let Ok(mut recent) = RECENT_UPDATES.lock() {
        if recent.len() >= 8 && !recent.contains_key(workspace) {
            recent.pop_first();
        }
        recent.insert(workspace.to_owned(), pairs);
    }
}

pub(super) fn local_pair(workspace: &str, target: &str, old: u64, new: u64) -> Option<LocalPair> {
    let pair = RECENT_UPDATES
        .lock()
        .ok()?
        .get(workspace)?
        .get(target)?
        .clone();
    if (pair.old, pair.new) != (old, new) {
        return None;
    }
    // Cleanup may remove unreferenced pristines at any time.
    for path in [&pair.original, &pair.modified] {
        if !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        for dir in path.ancestors().skip(1).take(3) {
            if !dir.symlink_metadata().ok()?.is_dir() {
                return None;
            }
        }
    }
    Some(pair)
}

fn notifications(output: &str) -> BTreeMap<String, Vec<u8>> {
    let mut paths = BTreeMap::new();
    for line in output.lines() {
        let Some((status, path)) = super::progress::notification(line) else {
            continue;
        };
        let path = path.to_owned();
        #[cfg(windows)]
        let path = path.replace('\\', "/");
        paths.insert(path, status.to_vec());
    }
    paths
}

// After the update only changed nodes and their surviving ancestors are needed.
// Avoid serializing metadata for every unchanged file a second time.
async fn snapshot_changed(path: &str, output: &str) -> Result<BTreeMap<String, Node>, SvnError> {
    let changed = notifications(output);
    if changed.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut targets = std::collections::BTreeSet::from([".".to_string()]);
    let mut visited = std::collections::HashSet::new();
    for file in changed.keys() {
        let mut candidate = std::path::Path::new(file).to_path_buf();
        loop {
            // A previously visited directory already covered its ancestors.
            if candidate.as_os_str().is_empty() || !visited.insert(candidate.clone()) {
                break;
            }
            if std::fs::symlink_metadata(std::path::Path::new(path).join(&candidate)).is_ok() {
                targets.insert(candidate.to_string_lossy().into_owned());
            }
            if !candidate.pop() {
                break;
            }
        }
    }
    let targets: Vec<_> = targets
        .into_iter()
        .map(|target| super::operations::normalize_svn_target(&target))
        .collect();
    let mut nodes = BTreeMap::new();
    for group in targets.chunks(64) {
        let mut args = vec!["info", "--xml", "--depth", "empty", "--"];
        args.extend(group.iter().map(String::as_str));
        nodes.extend(parse_nodes(&execute_svn(&args, Some(path)).await?)?);
    }
    Ok(nodes)
}

fn updated_files(
    output: &str,
    before: &BTreeMap<String, Node>,
    after: &BTreeMap<String, Node>,
) -> Vec<UpdatedFile> {
    let mut files = BTreeMap::new();
    for (path, status) in notifications(output) {
        let old = before.get(&path);
        let new = after.get(&path);
        // Exclude progress messages and skipped paths, which have no node metadata.
        let Some(peg) = new.or(old) else {
            continue;
        };
        let action = if status.contains(&b'C') {
            "C"
        } else if old.is_none() && status[0] == b'A' {
            "A"
        } else if new.is_none() && status[0] == b'D' {
            "D"
        } else if status[0] == b'A' || status[0] == b'R' {
            "R"
        } else {
            "M"
        };
        // Missing sides use the surviving parent's BASE, never the workspace root's
        // potentially unrelated revision in a mixed-revision working copy.
        let parent_revision = |nodes: &BTreeMap<String, Node>| {
            let mut parent = std::path::Path::new(&path).parent();
            while let Some(dir) = parent {
                let key = if dir.as_os_str().is_empty() {
                    ".".into()
                } else {
                    dir.to_string_lossy().into_owned()
                };
                if let Some(node) = nodes.get(&key) {
                    return node.revision;
                }
                parent = dir.parent();
            }
            0
        };
        files.insert(
            path.clone(),
            UpdatedFile {
                directory: peg.directory,
                path: path.clone(),
                action: action.into(),
                old_revision: old
                    .map(|node| node.revision)
                    .unwrap_or_else(|| parent_revision(before)),
                new_revision: new
                    .map(|node| node.revision)
                    .unwrap_or_else(|| parent_revision(after)),
                target: format!("{}@{}", peg.url, peg.revision),
            },
        );
    }
    files.into_values().collect()
}

#[cfg(test)]
async fn update_with_result(
    path: &str,
    revision: Option<u64>,
    targets: &[String],
) -> Result<UpdateResult, SvnError> {
    update_result_with_progress(path, revision, targets, None).await
}

#[cfg(test)]
pub async fn update_result_with_progress(
    path: &str,
    revision: Option<u64>,
    targets: &[String],
    progress: Option<&super::progress::Progress>,
) -> Result<UpdateResult, SvnError> {
    let mutation = run_update(path, revision, targets, progress).await?;
    Ok(mutation.finish(path, progress).await)
}

pub struct UpdateMutation {
    before: BTreeMap<String, Node>,
    output: String,
}

pub(super) async fn switch_with_result(path: &str, url: &str) -> Result<UpdateResult, SvnError> {
    let before = snapshot(path).await?;
    let output = execute_svn(
        &[
            "switch",
            "--ignore-externals",
            "--",
            &format!("{url}@HEAD"),
            ".",
        ],
        Some(path),
    )
    .await?;
    Ok(UpdateMutation { before, output }.finish(path, None).await)
}

pub async fn run_update(
    path: &str,
    revision: Option<u64>,
    targets: &[String],
    progress: Option<&super::progress::Progress>,
) -> Result<UpdateMutation, SvnError> {
    if let Some(progress) = progress {
        progress.phase("scanning");
    }
    let before = snapshot(path).await?;
    if let Some(progress) = progress {
        progress.phase("updating");
    }
    let output = super::operations::update_with_progress(path, revision, targets, progress).await?;
    Ok(UpdateMutation { before, output })
}

impl UpdateMutation {
    pub async fn finish(
        self,
        path: &str,
        progress: Option<&super::progress::Progress>,
    ) -> UpdateResult {
        let Self { before, output } = self;
        if let Some(progress) = progress {
            progress.phase("finalizing");
        }
        // A metadata failure after a successful mutation must not report the update as failed.
        let (files, warning) = match snapshot_changed(path, &output).await {
            Ok(after) => {
                remember_pairs(path, &output, &before, &after);
                (updated_files(&output, &before, &after), None)
            }
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        UpdateResult {
            success: true,
            output,
            error: None,
            files,
            warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_update_lists_actual_changes_and_previews_additions_and_deletions() {
        use std::{fs, process::Command};
        let root = std::env::temp_dir().join(format!(
            "stonesvn-update-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let run = |program: &str, args: &[&str], cwd: &std::path::Path| {
            let output = Command::new(program)
                .args(args)
                .current_dir(cwd)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run("svnadmin", &["create", "repo"], &root);
        let url = tauri::Url::from_directory_path(root.join("repo"))
            .unwrap()
            .to_string();
        run("svn", &["checkout", &url, "author"], &root);
        let author = root.join("author");
        fs::write(author.join("中文 @.txt"), "before\n").unwrap();
        fs::write(author.join("gone.txt"), "deleted content\n").unwrap();
        fs::write(author.join("unchanged.txt"), "unchanged\n").unwrap();
        run(
            "svn",
            &["add", "--", "中文 @.txt@", "gone.txt", "unchanged.txt"],
            &author,
        );
        run("svn", &["commit", "-m", "initial"], &author);
        run("svn", &["checkout", &url, "reader"], &root);
        fs::write(author.join("中文 @.txt"), "after\n").unwrap();
        fs::write(author.join("new.txt"), "added content\n").unwrap();
        run("svn", &["add", "new.txt"], &author);
        run("svn", &["delete", "gone.txt"], &author);
        run("svn", &["commit", "-m", "changes"], &author);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let reader = root.join("reader");
            let workspace = reader.to_str().unwrap();
            let scoped_reader = root.join("scoped-reader");
            run(
                "svn",
                &["checkout", "-r", "1", &url, "scoped-reader"],
                &root,
            );
            let scoped_path = scoped_reader.to_str().unwrap();
            let targets = ["中文 @.txt".to_string()];
            let scoped_update = update_with_result(scoped_path, None, &targets)
                .await
                .unwrap();
            assert!(scoped_update.warning.is_none());
            assert_eq!(scoped_update.files.len(), 1, "{}", scoped_update.output);
            assert_eq!(
                fs::read_to_string(scoped_reader.join("中文 @.txt")).unwrap(),
                "after\n"
            );
            assert!(scoped_reader.join("gone.txt").exists());
            assert!(!scoped_reader.join("new.txt").exists());
            let changed = &scoped_update.files[0];
            let target = &changed.target;
            let pair = local_pair(scoped_path, target, 1, 2).unwrap();
            assert!(local_pair(scoped_path, target, 0, 2).is_none());
            let expected = super::super::operations::diff(scoped_path, target, Some(1), Some(2))
                .await
                .unwrap();
            fs::write(scoped_reader.join("中文 @.txt"), "local edit\n").unwrap();
            fs::rename(root.join("repo"), root.join("offline")).unwrap();
            let preview = super::super::file_preview(scoped_path, target, Some(1), Some(2))
                .await
                .unwrap();
            assert_eq!(preview.result.diff, expected.diff);
            let contents = super::super::compare_contents(scoped_path, target, Some(1), Some(2))
                .await
                .unwrap();
            assert_eq!(contents.original, "before\n");
            assert_eq!(contents.modified, "after\n");
            fs::rename(root.join("offline"), root.join("repo")).unwrap();
            fs::rename(&pair.original, root.join("removed-base")).unwrap();
            assert!(local_pair(scoped_path, target, 1, 2).is_none());
            let fallback = super::super::file_preview(scoped_path, target, Some(1), Some(2))
                .await
                .unwrap();
            assert_eq!(fallback.result.diff, expected.diff);
            let scoped_log = super::super::operations::log(
                scoped_path,
                Some("中文 @.txt"),
                Some(10),
                Some(2),
                Some(1),
                Some("changes"),
                None,
                None,
                None,
            )
            .await
            .unwrap();
            assert_eq!(scoped_log.len(), 1);
            assert_eq!(scoped_log[0].revision, 2);
            use super::super::progress::Progress;
            use std::sync::{Arc, Mutex};
            use tauri::ipc::{Channel, InvokeResponseBody};
            let events = Arc::new(Mutex::new(Vec::new()));
            let captured = events.clone();
            let sink = Channel::new(move |message| {
                let InvokeResponseBody::Json(json) = message else {
                    panic!("expected JSON")
                };
                captured
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str::<serde_json::Value>(&json).unwrap());
                Ok(())
            });
            let checkout_path = root.join("streamed");
            let checkout_path = checkout_path.to_str().unwrap();
            let checkout_progress = Progress::new(sink.clone(), Some(checkout_path.to_owned()));
            let checkout_output = super::super::checkout_with_progress(
                &url,
                checkout_path,
                None,
                Some(&checkout_progress),
            )
            .await
            .unwrap();
            let checkout_events = std::mem::take(&mut *events.lock().unwrap());
            assert!(
                checkout_events.iter().any(|event| {
                    event["items"].as_array().is_some_and(|items| {
                        items
                            .iter()
                            .any(|item| item["action"] == "added" && item["path"] == "中文 @.txt")
                    })
                }),
                "root={checkout_path:?}, output={checkout_output:?}, events={checkout_events:?}"
            );
            let progress = Progress::new(sink, None);
            let result = update_result_with_progress(workspace, None, &[], Some(&progress))
                .await
                .unwrap();
            let events = events.lock().unwrap();
            assert_eq!(events.first().unwrap()["phase"], "scanning");
            assert_eq!(events.last().unwrap()["phase"], "finalizing");
            for (action, path) in [
                ("added", "new.txt"),
                ("updated", "中文 @.txt"),
                ("deleted", "gone.txt"),
            ] {
                assert!(events
                    .iter()
                    .filter_map(|event| event["items"].as_array())
                    .flatten()
                    .any(|item| item["action"] == action && item["path"] == path));
            }
            drop(events);
            assert!(result.warning.is_none());
            assert_eq!(result.files.len(), 3, "{}", result.output);
            let scoped = snapshot_changed(workspace, &result.output).await.unwrap();
            assert!(!scoped.contains_key("unchanged.txt"));
            assert_eq!(scoped.len(), 3); // root, modified file, added file
            assert!(snapshot_changed(workspace, "At revision 2.\n")
                .await
                .unwrap()
                .is_empty());
            for file in &result.files {
                let expected = match file.path.as_str() {
                    "new.txt" => "A",
                    "gone.txt" => "D",
                    _ => "M",
                };
                assert_eq!(file.action, expected);
                let preview = super::super::preview::file_preview(
                    workspace,
                    &file.target,
                    Some(file.old_revision),
                    Some(file.new_revision),
                )
                .await
                .unwrap();
                assert!(!preview.result.diff.is_empty(), "{}", file.path);
            }
            assert!(update_with_result(workspace, None, &[])
                .await
                .unwrap()
                .files
                .is_empty());
        });
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn update_results_preserve_directory_kind_for_added_and_deleted_nodes() {
        let before = parse_nodes(r#"<info><entry kind="dir" path="old" revision="1"><url>file:///repo/old</url></entry></info>"#).unwrap();
        let after = parse_nodes(r#"<info><entry kind="dir" path="new" revision="2"><url>file:///repo/new</url></entry></info>"#).unwrap();
        let files = updated_files("D    old\nA    new\n", &before, &after);
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|file| file.directory));
    }

    #[test]
    fn notifications_use_node_revisions_and_handle_properties_add_delete_and_conflict() {
        let before = parse_nodes(r#"<info><entry path="." revision="9"><url>file:///repo</url></entry><entry path="中文 @.txt" revision="2"><url>file:///repo/name%20@.txt</url></entry><entry path="gone" revision="3"><url>file:///repo/gone</url></entry></info>"#).unwrap();
        let after = parse_nodes(r#"<info><entry path="." revision="10"><url>file:///repo</url></entry><entry path="中文 @.txt" revision="10"><url>file:///repo/name%20@.txt</url></entry><entry path="new" revision="10"><url>file:///repo/new</url></entry></info>"#).unwrap();
        let files = updated_files(
            "Updating '.':\n U   中文 @.txt\nD    gone\nA    new\nUpdated to revision 10.\n",
            &before,
            &after,
        );
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].action, "D");
        assert_eq!(files[0].target, "file:///repo/gone@3");
        assert_eq!(files[0].new_revision, 10);
        assert_eq!(files[1].action, "A");
        assert_eq!(files[1].old_revision, 9);
        assert_eq!(files[2].action, "M");
        assert_eq!(files[2].old_revision, 2);
        assert_eq!(
            updated_files("C    中文 @.txt\n", &before, &after)[0].action,
            "C"
        );
        assert!(updated_files("At revision 10.\n", &after, &after).is_empty());
    }
}
