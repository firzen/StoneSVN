use crate::SvnStatus;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, Url};

static CACHE: Mutex<()> = Mutex::new(());
static ACTION: Mutex<Option<FinderAction>> = Mutex::new(None);

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    roots: BTreeMap<PathBuf, String>,
}

#[derive(Deserialize, Serialize)]
struct Badges {
    scanned_at: u64,
    paths: BTreeMap<PathBuf, Badge>,
}

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
enum Badge {
    Unversioned,
    Added,
    Modified,
    Deleted,
    Missing,
    Conflicted,
}

#[derive(Serialize)]
pub struct FinderAction {
    path: PathBuf,
    view: &'static str,
    files: Vec<String>,
    directory: Option<String>,
}

fn snapshot_path(app: &AppHandle) -> Option<PathBuf> {
    let resources = app.path().resource_dir().ok()?;
    if !resources.join("../PlugIns/StoneSVNFinder.appex").is_dir() {
        return None;
    }
    Some(
        app.path()
            .app_local_data_dir()
            .ok()?
            .join("Finder/workspaces.json"),
    )
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn write_json(path: &Path, snapshot: &impl Serialize) -> Result<(), String> {
    let directory = path.parent().ok_or("Invalid Finder cache location")?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let temporary = directory.join(format!(
        ".finder-{}-{}.tmp",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let bytes = serde_json::to_vec(snapshot).map_err(|error| error.to_string())?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    if let Err(error) = file.write_all(&bytes) {
        let _ = fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    let result = fs::rename(&temporary, path);
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map_err(|error| error.to_string())
}

fn remove_cache_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
pub async fn set_finder_workspaces(
    app: AppHandle,
    paths: Vec<PathBuf>,
    workspace: Option<PathBuf>,
    entries: Option<Vec<SvnStatus>>,
) -> Result<(), String> {
    let Some(cache) = snapshot_path(&app) else {
        return Ok(());
    };
    tokio::task::spawn_blocking(move || {
        let _guard = CACHE.lock().map_err(|error| error.to_string())?;
        if paths.is_empty() {
            if let Ok(mut action) = ACTION.lock() {
                *action = None;
            }
        }
        sync_cache(&cache, &paths, workspace.as_deref().zip(entries.as_deref()))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn sync_cache(
    cache: &Path,
    paths: &[PathBuf],
    scan: Option<(&Path, &[SvnStatus])>,
) -> Result<(), String> {
    let directory = cache.parent().ok_or("Invalid Finder cache location")?;
    let statuses = directory.join("statuses");
    remove_cache_file(&directory.join("status.json"))?;
    if paths.is_empty() {
        remove_cache_file(cache)?;
        return match fs::remove_dir_all(&statuses) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        };
    }
    let roots: BTreeSet<_> = paths
        .iter()
        .filter_map(|path| fs::canonicalize(path).ok())
        .filter(|root| {
            [".svn", "_svn"]
                .iter()
                .any(|name| root.join(name).join("wc.db").is_file())
        })
        .collect();
    let previous: Snapshot = read_json(cache).unwrap_or_default();
    let snapshot = Snapshot {
        roots: roots
            .into_iter()
            .map(|root| {
                let key = format!("{:x}.json", Sha256::digest(root.as_os_str().as_bytes()));
                (root, key)
            })
            .collect(),
    };
    if let Some((workspace, entries)) = scan {
        if let Some(key) = fs::canonicalize(workspace)
            .ok()
            .and_then(|root| snapshot.roots.get(&root))
        {
            let file = statuses.join(key);
            let badges = Badges::from_status(entries);
            if !read_json::<Badges>(&file).is_some_and(|previous| {
                previous.paths == badges.paths
                    && badges.scanned_at.saturating_sub(previous.scanned_at) < 60
            }) {
                write_json(&file, &badges)?;
            }
        }
    }
    if previous.roots != snapshot.roots {
        write_json(cache, &snapshot)?;
        for (root, key) in previous.roots {
            if !snapshot.roots.contains_key(&root) && !key.contains('/') && key.ends_with(".json") {
                remove_cache_file(&statuses.join(key))?;
            }
        }
    }
    Ok(())
}

impl Badges {
    fn from_status(entries: &[SvnStatus]) -> Self {
        let mut paths = BTreeMap::<PathBuf, Badge>::new();
        let mut directory_badges = BTreeMap::<PathBuf, Badge>::new();
        for entry in entries {
            let badge = match (entry.status_code.as_str(), entry.prop_status.as_str()) {
                ("conflicted", _) | (_, "conflicted") => Badge::Conflicted,
                ("missing", _) => Badge::Missing,
                ("deleted", _) => Badge::Deleted,
                ("added", _) => Badge::Added,
                ("modified" | "replaced", _) | (_, "modified") => Badge::Modified,
                ("unversioned", _) => Badge::Unversioned,
                _ => continue,
            };
            let relative = Path::new(&entry.path);
            if relative
                .components()
                .any(|part| !matches!(part, Component::CurDir | Component::Normal(_)))
            {
                continue;
            }
            paths.insert(relative.to_path_buf(), badge);
            for path in relative.ancestors().skip(1) {
                let path = if path.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    path
                };
                // A directory with changed descendants gets a badge as well.
                let badge = if badge >= Badge::Missing {
                    badge
                } else {
                    Badge::Modified
                };
                directory_badges
                    .entry(path.to_path_buf())
                    .and_modify(|current| *current = (*current).max(badge))
                    .or_insert(badge);
            }
        }
        for (path, badge) in directory_badges {
            paths
                .entry(path)
                .and_modify(|current| {
                    if badge == Badge::Conflicted {
                        *current = badge;
                    }
                })
                .or_insert(badge);
        }
        Self {
            scanned_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            paths,
        }
    }
}

fn action_from_url(url: &Url, registered: impl FnOnce(&Path) -> bool) -> Option<FinderAction> {
    let view = match (url.scheme(), url.host_str(), url.path()) {
        ("stonesvn-finder", Some("workspace"), "/workspace") => "workspace",
        ("stonesvn-finder", Some("workspace"), "/update") => "update",
        ("stonesvn-finder", Some("workspace"), "/commit") => "commit",
        ("stonesvn-finder", Some("workspace"), "/log") => "log",
        _ => return None,
    };
    let mut pairs = url.query_pairs();
    let (key, path) = pairs.next()?;
    if key != "path" || url.fragment().is_some() || !Path::new(path.as_ref()).is_absolute() {
        return None;
    }
    let path = fs::canonicalize(path.as_ref()).ok()?;
    if !path.is_dir() || !registered(&path) {
        return None;
    }
    let mut files = Vec::new();
    for (key, value) in pairs {
        if view == "workspace" || key != "target" || files.len() == 128 {
            return None;
        }
        let target = Path::new(value.as_ref());
        if target.as_os_str().is_empty()
            || !target
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        files.push(value.into_owned());
    }
    if view == "log" && files.len() > 1 {
        return None;
    }
    let directory =
        if matches!(view, "commit" | "update") && files.len() == 1 && path.join(&files[0]).is_dir()
        {
            files.first().cloned()
        } else {
            None
        };
    Some(FinderAction {
        path,
        view,
        files,
        directory,
    })
}

pub fn receive(app: &AppHandle, urls: Vec<Url>) -> bool {
    if !urls.iter().any(|url| url.scheme() == "stonesvn-finder") {
        return false;
    }
    let Some(cache) = snapshot_path(app) else {
        return false;
    };
    let snapshot: Snapshot = read_json(&cache).unwrap_or_default();
    let Some(action) = urls
        .iter()
        .find_map(|url| action_from_url(url, |path| snapshot.roots.contains_key(path)))
    else {
        return false;
    };
    if let Ok(mut pending) = ACTION.lock() {
        *pending = Some(action);
    }
    let _ = app.emit("finder-action", ());
    true
}

#[tauri::command]
pub fn take_finder_action() -> Option<FinderAction> {
    ACTION.lock().ok()?.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(path: &str, status: &str, property: &str) -> SvnStatus {
        serde_json::from_value(serde_json::json!({
            "path": path, "status": status, "status_code": status, "prop_status": property,
            "locked": false, "history": false, "switched": false
        }))
        .unwrap()
    }

    #[test]
    fn large_workspace_snapshot_updates_only_its_own_file() {
        let directory = std::env::temp_dir().join(format!(
            "stonesvn-finder-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let first = directory.join("first");
        let second = directory.join("second");
        for root in [&first, &second] {
            fs::create_dir_all(root.join(".svn")).unwrap();
            fs::write(root.join(".svn/wc.db"), "").unwrap();
        }
        let cache = directory.join("Finder/workspaces.json");
        let paths = [first.clone(), second.clone()];
        let large: Vec<_> = (0..20_000)
            .map(|n| status(&format!("dir/{n}.txt"), "modified", "none"))
            .collect();
        sync_cache(&cache, &paths, Some((&first, &large))).unwrap();
        let index: Snapshot = read_json(&cache).unwrap();
        let first_file = cache
            .parent()
            .unwrap()
            .join("statuses")
            .join(&index.roots[&fs::canonicalize(&first).unwrap()]);
        let before = fs::metadata(&first_file).unwrap().modified().unwrap();
        let started = std::time::Instant::now();
        sync_cache(
            &cache,
            &paths,
            Some((&second, &[status("a.txt", "added", "none")])),
        )
        .unwrap();
        eprintln!(
            "Second workspace update with 20,000 cached paths: {:?}",
            started.elapsed()
        );
        assert_eq!(
            fs::metadata(&first_file).unwrap().modified().unwrap(),
            before
        );
        assert_eq!(
            read_json::<Badges>(&first_file).unwrap().paths.len(),
            20_002
        );
        sync_cache(&cache, &[second], None).unwrap();
        assert!(!first_file.exists());
        sync_cache(&cache, &[], None).unwrap();
        assert!(!cache.exists());
        assert!(!cache.parent().unwrap().join("statuses").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn badges_preserve_explicit_status_and_propagate_conflicts_to_ancestor_folders() {
        let badges = Badges::from_status(&[
            status("added", "added", "none"),
            status("added/a.txt", "added", "none"),
            status("other", "normal", "modified"),
            status("other/settings.json", "normal", "conflicted"),
            status("../outside", "modified", "none"),
        ]);
        assert!(badges.paths[Path::new("added")] == Badge::Added);
        assert!(badges.paths[Path::new("other")] == Badge::Conflicted);
        assert!(badges.paths[Path::new(".")] == Badge::Conflicted);
        assert!(!badges.paths.contains_key(Path::new("../outside")));
    }

    #[test]
    fn finder_links_use_known_views_and_registered_paths() {
        let directory = fs::canonicalize(std::env::temp_dir()).unwrap();
        let mut url = Url::parse("stonesvn-finder://workspace/commit").unwrap();
        url.query_pairs_mut()
            .append_pair("path", directory.to_str().unwrap());
        let action = action_from_url(&url, |root| root == directory).unwrap();
        assert_eq!(action.path, directory);
        assert_eq!(action.view, "commit");
        assert!(action_from_url(&url, |_| false).is_none());
        url.query_pairs_mut().append_pair("target", "src/a+b @.txt");
        let scoped = action_from_url(&url, |_| true).unwrap();
        assert_eq!(scoped.files, ["src/a+b @.txt"]);
        url.query_pairs_mut().append_pair("target", "../outside");
        assert!(action_from_url(&url, |_| true).is_none());
        url.query_pairs_mut()
            .clear()
            .append_pair("path", directory.to_str().unwrap());
        url.set_path("/delete");
        assert!(action_from_url(&url, |_| true).is_none());
    }
}
