use super::executor::{execute_svn, SvnError};
use super::operations::{info, url_for_path};
use super::parser::{parse_incoming_status_xml, parse_log_xml};
use crate::SvnLogEntry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

fn affects_pending(changed: &str, action: &str, pending: &str, subtree: bool) -> bool {
    changed == pending
        || (subtree
            && changed
                .strip_prefix(pending)
                .is_some_and(|s| s.starts_with('/')))
        || (matches!(action, "A" | "D" | "R")
            && pending
                .strip_prefix(changed)
                .is_some_and(|s| s.starts_with('/')))
}

fn needs_url_history_target(relative: &str) -> bool {
    relative
        .rsplit('/')
        .next()
        .unwrap_or(relative)
        .rsplit_once('@')
        .is_some_and(|(path, _)| path.ends_with([' ', '.']))
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct IncomingPath {
    url: String,
    base: u64,
    subtree: bool,
    root_url: String,
    relative: String,
}

// Keep only the newest display rows, sharing their heavy file lists between
// the preview, final count and subsequent checks.
type Rows = BTreeMap<u64, Arc<SvnLogEntry>>;

#[derive(Default, Clone)]
struct Snapshot {
    revision: u64,
    logs: Rows,
    total: usize,
}

#[derive(PartialEq)]
struct Key {
    path: String,
    repository: String,
    limit: usize,
    pending: Vec<IncomingPath>,
}

#[derive(Default)]
pub struct HistoryCache {
    // One active workspace. A new request supersedes a cancelled scan even
    // when the latter has already started parsing its last page.
    inner: Mutex<History>,
}

#[derive(Default)]
struct History {
    active: String,
    displayed: Option<(String, Snapshot)>,
    complete: Option<(String, Arc<Key>, Snapshot)>,
}

#[derive(serde::Serialize)]
pub struct IncomingState {
    pub revision: u64,
    pub logs: Vec<SvnLogEntry>,
    pub total: usize,
    pub snapshot: String,
    pub counts: BTreeMap<u64, usize>,
}

impl Snapshot {
    fn summary(&self, id: &str) -> IncomingState {
        IncomingState {
            revision: self.revision,
            total: self.total,
            snapshot: id.to_owned(),
            counts: self
                .logs
                .iter()
                .map(|(rev, log)| (*rev, log.changed_paths.len()))
                .collect(),
            logs: self
                .logs
                .values()
                .rev()
                .map(|log| SvnLogEntry {
                    revision: log.revision,
                    author: log.author.clone(),
                    date: log.date.clone(),
                    message: log.message.clone(),
                    changed_paths: Vec::new(),
                })
                .collect(),
        }
    }
}

impl HistoryCache {
    pub fn paths(&self, id: &str, revision: u64) -> Option<Vec<crate::SvnLogPath>> {
        let history = self.inner.lock().ok()?;
        let (token, snapshot) = history.displayed.as_ref()?;
        if token != id {
            return None;
        }
        let log = snapshot.logs.get(&revision)?.clone();
        drop(history);
        Some(log.changed_paths.clone())
    }

    pub async fn check(
        &self,
        path: &str,
        limit: u32,
        selection: &[String],
        id: &str,
        previous: Option<&str>,
        mut progress: impl FnMut(IncomingState),
    ) -> Result<IncomingState, SvnError> {
        let cached = {
            let mut history = self.inner.lock().unwrap();
            history.active = id.into();
            history
                .complete
                .as_ref()
                .filter(|(token, _, _)| Some(token.as_str()) == previous)
                .map(|(_, key, snapshot)| (key.clone(), snapshot.clone()))
        };
        let prior_key = cached.as_ref().map(|(key, _)| key.clone());
        let (key, result) = scan(path, limit, selection, cached, |preview| {
            let mut history = self.inner.lock().unwrap();
            if history.active != id {
                return;
            }
            if !preview.logs.is_empty() {
                history.displayed = Some((id.into(), preview.clone()));
            }
            drop(history);
            progress(preview.summary(id));
        })
        .await?;
        // Preserve the token on cache hits so an open file list stays mounted.
        if let (Some(old), Some(new), Some(token)) = (prior_key, &key, previous) {
            if Arc::ptr_eq(&old, new) {
                return Ok(result.summary(token));
            }
        }
        let mut history = self.inner.lock().unwrap();
        if history.active == id {
            history.displayed = Some((id.into(), result.clone()));
            history.complete = key.map(|key| (id.into(), key, result.clone()));
        }
        Ok(result.summary(id))
    }
}

pub async fn incoming_logs(path: &str, limit: u32) -> Result<Vec<SvnLogEntry>, SvnError> {
    let (_, result) = scan(path, limit, &[], None, |_| {}).await?;
    Ok(result
        .logs
        .into_values()
        .rev()
        .map(Arc::unwrap_or_clone)
        .collect())
}

#[cfg(test)]
async fn incoming_state(path: &str, limit: u32) -> Result<IncomingState, SvnError> {
    Ok(scan(path, limit, &[], None, |_| {})
        .await?
        .1
        .summary("test"))
}

/// Compare repository state with each node's BASE, never the root revision alone.
async fn scan(
    path: &str,
    limit: u32,
    selection: &[String],
    cached: Option<(Arc<Key>, Snapshot)>,
    mut progress: impl FnMut(&Snapshot),
) -> Result<(Option<Arc<Key>>, Snapshot), SvnError> {
    let limit = limit.max(1) as usize;
    let xml = execute_svn(
        &[
            "status",
            "--xml",
            "--show-updates",
            "--ignore-externals",
            "--",
            ".",
        ],
        Some(path),
    )
    .await?;
    let (head, mut entries) = parse_incoming_status_xml(&xml)?;
    // Keep switched ancestors for URL resolution even outside the selection.
    let selected: HashSet<_> = selection.iter().map(String::as_str).collect();
    if !selected.is_empty() {
        for entry in &mut entries {
            entry.incoming &= std::path::Path::new(&entry.path)
                .ancestors()
                .filter_map(|path| path.to_str())
                .any(|path| selected.contains(path));
        }
    }
    if !entries.iter().any(|entry| entry.incoming) {
        return Ok((
            None,
            Snapshot {
                revision: head,
                ..Default::default()
            },
        ));
    }
    if cached.is_none() {
        progress(&Snapshot {
            revision: head,
            ..Default::default()
        });
    }
    let workspace = info(path).await?;
    let mut roots = vec![(String::new(), workspace.url.clone())];
    for entry in entries.iter().filter(|entry| entry.switched) {
        let target = super::operations::normalize_svn_target(&entry.path);
        let xml = execute_svn(&["info", "--xml", "--", &target], Some(path)).await?;
        roots.push((entry.path.clone(), super::parser::parse_info_xml(&xml)?.url));
    }
    roots.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
    let mut pending = Vec::new();
    for entry in entries.iter().filter(|entry| entry.incoming) {
        let (root, url) = roots
            .iter()
            .find(|(root, _)| {
                root.is_empty()
                    || entry.path == *root
                    || entry.path.starts_with(&format!("{root}/"))
            })
            .unwrap();
        let relative = entry
            .path
            .strip_prefix(root)
            .unwrap()
            .trim_start_matches('/');
        pending.push(IncomingPath {
            url: url_for_path(url, relative)?,
            base: entry.base,
            subtree: entry.subtree,
            root_url: url.clone(),
            relative: relative.to_string(),
        });
    }
    // Remote status can enumerate the same files in a different order on every call.
    pending.sort_unstable();
    let key = Arc::new(Key {
        path: path.into(),
        repository: workspace.repository_root.clone(),
        limit,
        pending,
    });
    let pending = &key.pending;
    // Reuse only an exact node/BASE/URL match. Additions and replacements
    // have creation boundaries which must be rediscovered when HEAD moves.
    let mut previous = None;
    if let Some((old, state)) = cached {
        if old == key {
            if state.revision == head {
                return Ok((Some(old), state));
            }
            if state.revision < head {
                previous = Some(state);
            }
        }
        progress(&Snapshot {
            revision: head,
            ..Default::default()
        });
    }
    if roots.len() != 1 || pending.iter().any(|node| node.base == 0 || node.subtree) {
        previous = None;
    }
    let mut result = Snapshot {
        revision: head,
        ..Default::default()
    };
    let pending_urls: HashSet<_> = pending.iter().map(|node| node.url.as_str()).collect();
    let mut previewed = false;
    let mut revisions = HashSet::new();
    // Query the working-copy URLs, rather than requiring access to logs for
    // the repository root. Include switched subtrees under their actual URLs.
    let mut queries = Vec::new();
    let mut query_urls: Vec<_> = roots.into_iter().map(|(_, url)| url).collect();
    query_urls.sort();
    query_urls.dedup();
    for query_url in query_urls {
        let scoped: Vec<_> = pending
            .iter()
            .filter(|node| node.root_url == query_url)
            .collect();
        let existing: Vec<_> = scoped
            .iter()
            .copied()
            .filter(|node| node.base > 0)
            .collect();
        if !existing.is_empty() {
            queries.push((query_url.clone(), Vec::new(), existing));
        }
        let mut missing = Vec::new();
        for node in scoped.into_iter().filter(|node| node.base == 0) {
            // SVN canonicalizes the part before the last @ as a local path,
            // even for relative log targets. On Windows that trims spaces or
            // dots before @. Use the escaped full URL for these special names.
            if needs_url_history_target(&node.relative) {
                queries.push((node.url.clone(), Vec::new(), vec![node]));
            } else {
                missing.push(node);
            }
        }
        for batch in missing.chunks(64) {
            // SVN accepts multiple relative paths below one URL. Batch missing
            // nodes so a large incoming addition needs one history walk rather
            // than a separate network round trip for every file. Keep their
            // history independent of existing nodes' BASE revisions.
            let mut targets: Vec<_> = batch
                .iter()
                .map(|node| {
                    if node.relative.is_empty() {
                        ".".to_string()
                    } else {
                        node.relative.clone()
                    }
                })
                .collect();
            targets.sort();
            targets.dedup();
            queries.push((query_url.clone(), targets, batch.to_vec()));
        }
    }
    let mut queries = queries.into_iter().peekable();
    while let Some((query_url, targets, mut scoped)) = queries.next() {
        let Some(min_base) = scoped.iter().map(|node| node.base).min() else {
            continue;
        };
        let mut start = head;
        let min_base = previous.as_ref().map_or(min_base, |state| state.revision);
        let mut exact = HashMap::new();
        for node in &scoped {
            exact
                .entry(node.url.as_str())
                .and_modify(|base: &mut u64| *base = (*base).min(node.base))
                .or_insert(node.base);
        }
        let subtrees: Vec<_> = scoped.iter().copied().filter(|node| node.subtree).collect();
        let mut created = false;
        // Walk all pages for the exact count, retaining only the newest
        // display entries per query. Pin pages to the status HEAD.
        while start > min_base {
            let range = format!("{start}:{}", min_base + 1);
            let target = format!("{query_url}@{head}");
            let mut args = vec![
                "log",
                "--xml",
                "--verbose",
                "--limit",
                "100",
                "-r",
                &range,
                "--",
                &target,
            ];
            args.extend(targets.iter().map(String::as_str));
            let xml = execute_svn(&args, Some(path)).await?;
            let logs = parse_log_xml(&xml)?;
            if logs.is_empty() {
                break;
            }
            let mut exhausted = logs.len() < 100;
            start = logs.last().unwrap().revision.saturating_sub(1);
            for mut log in logs {
                let mut incoming = false;
                for changed in &log.changed_paths {
                    let url = url_for_path(&workspace.repository_root, &changed.path)?;
                    created |=
                        changed.action == "A" && affects_pending(&url, "A", &query_url, false);
                    if !incoming {
                        // Missing nodes drop out of scoped at their creation boundary.
                        // Existing files use constant-time lookup for ordinary edits.
                        incoming = if !targets.is_empty()
                            || matches!(changed.action.as_str(), "A" | "D" | "R")
                        {
                            scoped.iter().any(|node| {
                                log.revision > node.base
                                    && affects_pending(
                                        &url,
                                        &changed.action,
                                        &node.url,
                                        node.subtree,
                                    )
                            })
                        } else {
                            exact
                                .get(url.as_str())
                                .is_some_and(|base| log.revision > *base)
                                || subtrees.iter().any(|node| {
                                    log.revision > node.base
                                        && affects_pending(&url, &changed.action, &node.url, true)
                                })
                        };
                    }
                    if !targets.is_empty() && matches!(changed.action.as_str(), "A" | "R") {
                        // Each missing node has its own creation boundary. An
                        // earlier incarnation of that path is not incoming.
                        scoped.retain(|node| !affects_pending(&url, "A", &node.url, false));
                    }
                }
                exhausted |= created || scoped.is_empty();
                if incoming && revisions.insert(log.revision) {
                    if !selection.is_empty() {
                        // A single revision can also touch unrelated projects.
                        let mut paths = Vec::new();
                        for change in log.changed_paths {
                            let url = url_for_path(&workspace.repository_root, &change.path)?;
                            if pending_urls.contains(url.as_str())
                                || pending.iter().any(|node| {
                                    affects_pending(&url, &change.action, &node.url, node.subtree)
                                })
                            {
                                paths.push(change);
                            }
                        }
                        log.changed_paths = paths;
                    }
                    result.logs.insert(log.revision, Arc::new(log));
                    if result.logs.len() > limit {
                        result.logs.pop_first();
                    }
                }
            }
            result.total = revisions.len();
            if !previewed
                && result.total > 0
                && (queries.peek().is_some() || (!exhausted && start > min_base))
            {
                progress(&result);
                previewed = true;
            }
            if exhausted {
                break;
            }
        }
        if created {
            previous = None;
        }
    }
    if let Some(old) = previous {
        result.total += old.total;
        for (revision, log) in old.logs.into_iter().rev() {
            if result.logs.len() >= limit {
                break;
            }
            result.logs.insert(revision, log);
        }
    }
    Ok((Some(key), result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn fixture_directory() -> std::path::PathBuf {
        static SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "stonesvn-incoming-{}-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn run_fixture(root: &Path, cwd: &Path, program: &str, args: &[&str], input: Option<&Path>) {
        // Files avoid a full stdout/stderr pipe blocking the child while the
        // parent polls its deadline. Keep them outside the working copies.
        let stdout = root.join("command.stdout");
        let stderr = root.join("command.stderr");
        let mut command = Command::new(program);
        command.current_dir(cwd);
        if program == "svn" {
            command.arg("--non-interactive");
        }
        command.args(args);
        command.stdin(match input {
            Some(path) => Stdio::from(std::fs::File::open(path).unwrap()),
            None => Stdio::null(),
        });
        command.stdout(std::fs::File::create(&stdout).unwrap());
        command.stderr(std::fs::File::create(&stderr).unwrap());
        let mut child = command.spawn().expect("SVN test tools are required");
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if started.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(
            status.is_some_and(|status| status.success()),
            "{program} {args:?} in {}: {status:?}\n{}\n{}",
            cwd.display(),
            std::fs::read_to_string(&stdout).unwrap_or_default(),
            std::fs::read_to_string(&stderr).unwrap_or_default()
        );
    }

    #[test]
    fn relative_history_targets_preserve_names_before_at() {
        for path in ["another @ file.txt", "dir/name.@file.txt", "dir/a @name"] {
            assert!(needs_url_history_target(path), "{path}");
        }
        for path in [
            "normal.txt",
            "文件 0@%.txt",
            "dir @name/file.txt",
            "a@b.txt",
        ] {
            assert!(!needs_url_history_target(path), "{path}");
        }
    }

    #[test]
    fn incoming_logs_follow_each_nodes_base_revision() {
        let directory = fixture_directory();
        let repository = directory.join("repo");
        let wc = directory.join("wc");
        let other = directory.join("other");
        run_fixture(
            &directory,
            &directory,
            "svnadmin",
            &["create", repository.to_str().unwrap()],
            None,
        );
        let url = tauri::Url::from_file_path(&repository).unwrap().to_string();
        let run = |cwd: &Path, args: &[&str]| run_fixture(&directory, cwd, "svn", args, None);
        run(&directory, &["checkout", &url, "wc"]);
        for name in ["自己.txt", "远端@文件.txt", "remove.txt", "props.txt"] {
            std::fs::write(wc.join(name), "base\n").unwrap();
        }
        run(&wc, &["add", "--force", "--", "."]);
        run(&wc, &["commit", "-m", "initial"]);
        run(&wc, &["update"]);
        run(&directory, &["checkout", &url, "other"]);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            std::fs::write(wc.join("自己.txt"), "own commit\n").unwrap();
            run(&wc, &["commit", "-m", "own"]); // r2, root still r1
            assert_eq!(info(wc.to_str().unwrap()).await.unwrap().revision, 1);
            assert!(incoming_logs(wc.to_str().unwrap(), 50)
                .await
                .unwrap()
                .is_empty());

            // The same author on a second working copy must still be detected.
            std::fs::write(other.join("远端@文件.txt"), "remote\n").unwrap();
            run(&other, &["commit", "-m", "remote"]); // r3
            std::fs::write(wc.join("自己.txt"), "newer own commit\n").unwrap();
            run(&wc, &["commit", "-m", "own again"]); // r4
            let logs = incoming_logs(wc.to_str().unwrap(), 1).await.unwrap();
            assert_eq!(logs.iter().map(|l| l.revision).collect::<Vec<_>>(), vec![3]);

            run(&other, &["delete", "remove.txt"]);
            run(&other, &["commit", "-m", "delete"]); // r5
            std::fs::create_dir(other.join("新目录@test")).unwrap();
            std::fs::write(other.join("新目录@test/new.txt"), "new\n").unwrap();
            run(&other, &["add", "新目录@test@"]);
            run(&other, &["commit", "-m", "add"]); // r6
            run(&other, &["propset", "test:incoming", "yes", "props.txt"]);
            run(&other, &["commit", "-m", "property"]); // r7
            std::fs::write(wc.join("props.txt"), "local uncommitted\n").unwrap();
            let logs = incoming_logs(wc.to_str().unwrap(), 50).await.unwrap();
            assert_eq!(
                logs.iter().map(|l| l.revision).collect::<Vec<_>>(),
                vec![7, 6, 5, 3]
            );
            run(&wc, &["update"]);
            assert!(incoming_logs(wc.to_str().unwrap(), 50)
                .await
                .unwrap()
                .is_empty());
            assert_eq!(
                std::fs::read_to_string(wc.join("props.txt")).unwrap(),
                "local uncommitted\n"
            );

            // A newer root revision must not hide an older incoming file.
            std::fs::write(other.join("远端@文件.txt"), "remote again\n").unwrap();
            run(&other, &["commit", "-m", "remote again"]); // r8
            run(&wc, &["update", "--depth", "empty", "."]);
            run(&wc, &["propset", "test:root", "yes", "."]);
            run(&wc, &["commit", "--depth", "empty", ".", "-m", "own root"]); // r9
            assert_eq!(info(wc.to_str().unwrap()).await.unwrap().revision, 9);
            let logs = incoming_logs(wc.to_str().unwrap(), 50).await.unwrap();
            assert_eq!(logs.iter().map(|l| l.revision).collect::<Vec<_>>(), vec![8]);

            // Switched subtrees must use their effective repository paths.
            run(&other, &["update"]);
            std::fs::create_dir(other.join("dir")).unwrap();
            std::fs::write(other.join("dir/nested.txt"), "base\n").unwrap();
            run(&other, &["add", "dir"]);
            run(&other, &["commit", "-m", "directory"]); // r10
            run(
                &other,
                &[
                    "copy",
                    &format!("{url}/dir"),
                    &format!("{url}/branch"),
                    "-m",
                    "branch",
                ],
            ); // r11
            run(&wc, &["update"]);
            run(&wc, &["switch", &format!("{url}/branch"), "dir"]);
            run(&other, &["update"]);
            std::fs::write(other.join("branch/nested.txt"), "remote switched\n").unwrap();
            run(&other, &["commit", "-m", "switched change"]); // r12
            let logs = incoming_logs(wc.to_str().unwrap(), 50).await.unwrap();
            assert_eq!(
                logs.iter().map(|l| l.revision).collect::<Vec<_>>(),
                vec![12]
            );
            run(&wc, &["update"]);
            assert!(incoming_logs(wc.to_str().unwrap(), 50)
                .await
                .unwrap()
                .is_empty());

            // Batch multiple new paths, including nested directories, URL
            // escapes, and enough files to require a second bounded batch.
            run(&other, &["update"]);
            std::fs::create_dir(other.join("新增 @% directory")).unwrap();
            for index in 0..70 {
                std::fs::write(
                    other.join(format!("新增 @% directory/文件 {index}@%.txt")),
                    "new\n",
                )
                .unwrap();
            }
            run(&other, &["add", "--force", "--", "."]);
            run(&other, &["commit", "-m", "many incoming additions"]); // r13
            std::fs::write(other.join("another @ file.txt"), "new\n").unwrap();
            run(&other, &["add", "--force", "--", "."]);
            run(&other, &["commit", "-m", "another incoming addition"]); // r14
            let state = incoming_state(wc.to_str().unwrap(), 50).await.unwrap();
            assert_eq!(state.total, 2); // New-path batches share the same revisions.
            assert_eq!(
                state.logs.iter().map(|l| l.revision).collect::<Vec<_>>(),
                vec![14, 13]
            );
            let logs = incoming_logs(wc.to_str().unwrap(), 1).await.unwrap();
            assert_eq!(
                logs.iter().map(|l| l.revision).collect::<Vec<_>>(),
                vec![14]
            );
            run(&wc, &["update"]);
            assert!(incoming_logs(wc.to_str().unwrap(), 50)
                .await
                .unwrap()
                .is_empty());
        });
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn incoming_count_exceeds_display_limit_and_history_page_size() {
        let directory = fixture_directory();
        let repository = directory.join("repo");
        let wc = directory.join("wc");
        run_fixture(
            &directory,
            &directory,
            "svnadmin",
            &["create", repository.to_str().unwrap()],
            None,
        );
        // Load real history in one subprocess instead of 106 working-copy
        // commits. Both paths change in each revision, testing deduplication
        // as well as traversal beyond the 100-entry log page boundary.
        let dump = directory.join("history.dump");
        let mut file = std::fs::File::create(&dump).unwrap();
        writeln!(file, "SVN-fs-dump-format-version: 2\n").unwrap();
        for revision in 0..=106 {
            writeln!(file, "Revision-number: {revision}\nProp-content-length: 10\nContent-length: 10\n\nPROPS-END\n").unwrap();
            if revision == 0 {
                continue;
            }
            for name in ["远端@文件.txt", "props.txt"] {
                let text = format!("remote {revision}\n");
                let action = if revision == 1 { "add" } else { "change" };
                write!(file, "Node-path: {name}\nNode-kind: file\nNode-action: {action}\nText-content-length: {}\nContent-length: {}\n\n{text}\n", text.len(), text.len()).unwrap();
            }
        }
        drop(file);
        run_fixture(
            &directory,
            &directory,
            "svnadmin",
            &["load", "--quiet", repository.to_str().unwrap()],
            Some(&dump),
        );
        let url = tauri::Url::from_file_path(&repository).unwrap().to_string();
        let run = |cwd: &Path, args: &[&str]| run_fixture(&directory, cwd, "svn", args, None);
        run(&directory, &["checkout", "-r", "1", &url, "wc"]);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let cache = HistoryCache::default();
            let path = wc.to_str().unwrap();
            let mut previews = Vec::new();
            let state = cache
                .check(path, 50, &[], "first", None, |preview| {
                    previews.push(preview)
                })
                .await
                .unwrap();
            assert_eq!(previews.len(), 2);
            assert_eq!(previews[0].revision, 106);
            assert!(previews[0].logs.is_empty());
            assert_eq!(previews[1].logs.len(), 50);
            assert_eq!(previews[1].total, 100);
            assert_eq!(state.counts[&106], 2);
            assert!(state.logs[0].changed_paths.is_empty());
            assert_eq!(cache.paths("first", 106).unwrap().len(), 2);
            assert!(cache.paths("wrong", 106).is_none());
            let hit = cache
                .check(path, 50, &[], "second", Some("first"), |_| {
                    panic!("unexpected history scan")
                })
                .await
                .unwrap();
            assert_eq!(hit.snapshot, "first");
            assert_eq!(hit.total, 105);
            assert_eq!(state.total, 105);
            assert_eq!(state.logs.len(), 50);
            assert_eq!(state.logs.first().unwrap().revision, 106);
            assert_eq!(state.logs.last().unwrap().revision, 57);
            let state = incoming_state(wc.to_str().unwrap(), 1).await.unwrap();
            assert_eq!(state.total, 105);
            assert_eq!(state.logs.len(), 1);
            assert_eq!(state.logs[0].revision, 106);
            run(&directory, &["checkout", &url, "peer"]);
            std::fs::write(directory.join("peer/props.txt"), "newer").unwrap();
            run(&directory, &["commit", "peer", "-m", "increment"]);
            let incremental = cache
                .check(path, 50, &[], "third", Some("first"), |preview| {
                    assert!(preview.logs.is_empty())
                })
                .await
                .unwrap();
            assert_eq!(incremental.total, 106);
            assert_eq!(incremental.logs[0].revision, 107);
            assert_eq!(incremental.logs[49].revision, 58);
            assert_eq!(cache.paths("third", 106).unwrap().len(), 2);
            let scoped = cache
                .check(path, 50, &["远端@文件.txt".into()], "scoped", None, |_| {})
                .await
                .unwrap();
            assert_eq!(scoped.total, 105);
            assert_eq!(scoped.logs[0].revision, 106);
            assert_eq!(scoped.counts[&106], 1);
            assert_eq!(
                cache.paths("scoped", 106).unwrap()[0].path,
                "/远端@文件.txt"
            );
            run(&wc, &["update"]);
            assert_eq!(
                incoming_state(wc.to_str().unwrap(), 50)
                    .await
                    .unwrap()
                    .total,
                0
            );
        });
        std::fs::remove_dir_all(directory).unwrap();
    }
}
