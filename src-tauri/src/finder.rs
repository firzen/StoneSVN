use crate::SvnStatus;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, Url};

static CACHE: Mutex<Option<(PathBuf, Badges)>> = Mutex::new(None);
static ACTION: Mutex<Option<FinderAction>> = Mutex::new(None);

#[derive(Default, Deserialize, Serialize)]
struct Snapshot {
    roots: BTreeMap<PathBuf, Option<Badges>>,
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
            .join("Finder/status.json"),
    )
}

fn read_snapshot(path: &Path) -> Snapshot {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_snapshot(path: &Path, snapshot: &Snapshot) -> Result<(), String> {
    let directory = path.parent().ok_or("Invalid Finder cache location")?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let temporary = directory.join(format!("status-{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec(snapshot).map_err(|error| error.to_string())?;
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn set_finder_workspaces(app: AppHandle, paths: Vec<PathBuf>) -> Result<(), String> {
    let Some(cache) = snapshot_path(&app) else {
        return Ok(());
    };
    tokio::task::spawn_blocking(move || {
        let roots: BTreeSet<_> = paths
            .iter()
            .filter_map(|path| fs::canonicalize(path).ok())
            .filter(|path| path.is_dir())
            .collect();
        let mut pending = CACHE.lock().map_err(|error| error.to_string())?;
        let mut snapshot = read_snapshot(&cache);
        if snapshot.roots.keys().eq(roots.iter()) {
            return Ok(());
        }
        snapshot.roots.retain(|root, _| roots.contains(root));
        for root in roots {
            snapshot.roots.entry(root).or_insert(None);
        }
        if let Some((root, badges)) = pending.take() {
            if let Some(entry) = snapshot.roots.get_mut(&root) {
                *entry = Some(badges);
            }
        }
        write_snapshot(&cache, &snapshot)
    })
    .await
    .map_err(|error| error.to_string())?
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
            paths.entry(path).or_insert(badge);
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

pub fn publish(app: &AppHandle, workspace: &str, entries: &[SvnStatus]) -> Result<(), String> {
    let Some(cache) = snapshot_path(app) else {
        return Ok(());
    };
    let root = fs::canonicalize(workspace).map_err(|error| error.to_string())?;
    let mut pending = CACHE.lock().map_err(|error| error.to_string())?;
    let mut snapshot = read_snapshot(&cache);
    if let Some(badges) = snapshot.roots.get_mut(&root) {
        *badges = Some(Badges::from_status(entries));
        write_snapshot(&cache, &snapshot)?;
    } else {
        *pending = Some((root, Badges::from_status(entries)));
    }
    Ok(())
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
    if key != "path"
        || pairs.next().is_some()
        || url.fragment().is_some()
        || !Path::new(path.as_ref()).is_absolute()
    {
        return None;
    }
    let path = fs::canonicalize(path.as_ref()).ok()?;
    (path.is_dir() && registered(&path)).then_some(FinderAction { path, view })
}

pub fn receive(app: &AppHandle, urls: Vec<Url>) -> bool {
    if !urls.iter().any(|url| url.scheme() == "stonesvn-finder") {
        return false;
    }
    let Some(cache) = snapshot_path(app) else {
        return false;
    };
    let snapshot = read_snapshot(&cache);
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
    fn badges_preserve_explicit_status_and_propagate_conflicts_to_ancestor_folders() {
        let badges = Badges::from_status(&[
            status("added", "added", "none"),
            status("added/a.txt", "added", "none"),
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
        url.set_path("/delete");
        assert!(action_from_url(&url, |_| true).is_none());
    }
}
