// The menu consumes status hints. Only tests read them back in the app.
#[cfg_attr(not(test), allow(dead_code))]
#[path = "../explorer/src/selection.rs"]
mod selection;
use selection::*;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Emitter, Manager};

#[derive(serde::Serialize, Debug)]
pub struct Action {
    path: String,
    view: String,
    files: Vec<String>,
    directory: Option<String>,
}

fn parse(view: &str, paths: &[PathBuf]) -> Option<Action> {
    let first = paths.first()?;
    if !paths.iter().all(|p| valid(p) && p.exists()) {
        return None;
    }
    let directory = first.is_dir();
    let wc = working_copy(first);
    if !applicable(view, wc.is_some(), directory, paths.len()) {
        return None;
    }
    let root = wc.unwrap_or(first);
    let canonical = root.canonicalize().ok()?;
    let mut files = Vec::new();
    for path in paths {
        // Keep the original SVN path, but reject junctions leading outside this copy.
        if working_copy(path) != wc
            || !path.canonicalize().ok()?.starts_with(&canonical)
            || (paths.len() > 1 && path.is_dir())
        {
            return None;
        }
        if path != root {
            files.push(path.strip_prefix(root).ok()?.to_str()?.replace('\\', "/"));
        }
    }
    let directory = if directory {
        files.first().cloned()
    } else {
        None
    };
    Some(Action {
        path: root.to_str()?.into(),
        view: view.into(),
        files,
        directory,
    })
}

pub fn publish_status(path: &str, entries: &[crate::SvnStatus]) {
    let Some(file) = hint_path() else { return };
    if !explorer_enabled() {
        return;
    }
    let mut text = format!("{path}\n");
    for entry in entries {
        let kind = match entry.status_code.as_str() {
            "unversioned" => "?",
            "ignored" | "external" => continue,
            "normal" | "none" | ""
                if !matches!(entry.prop_status.as_str(), "modified" | "conflicted") =>
            {
                continue
            }
            _ => "M",
        };
        text.push_str(&format!("{kind}\t{}\n", entry.path));
        if text.len() > 262144 {
            let _ = std::fs::remove_file(file);
            return;
        }
    }
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(tmp, file);
    }
}

static REQUESTS: Mutex<VecDeque<Vec<String>>> = Mutex::new(VecDeque::new());

pub fn enqueue(args: Vec<String>) {
    REQUESTS.lock().unwrap().push_back(args);
}

pub fn receive(app: &tauri::AppHandle, args: Vec<String>, cwd: String) {
    let args: Vec<_> = args.into_iter().skip(1).collect();
    if args.first().is_some_and(|s| s == "--explorer") {
        enqueue(args);
    } else if let Some(path) =
        crate::launch_workspace_arg(args.into_iter().map(PathBuf::from), Path::new(&cwd))
    {
        enqueue(vec!["--launch".into(), "workspace".into(), path]);
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    let _ = app.emit("explorer-action", ());
}

#[tauri::command]
pub async fn take_explorer_action() -> Result<Option<Action>, &'static str> {
    let Some(args) = REQUESTS.lock().unwrap().pop_front() else {
        return Ok(None);
    };
    let [source, view, paths @ ..] = args.as_slice() else {
        return Err("invalid-selection");
    };
    if source == "--launch" {
        return Ok(Some(Action {
            view: view.clone(),
            path: paths.first().ok_or("invalid-selection")?.clone(),
            files: vec![],
            directory: None,
        }));
    }
    if disabled_marker().is_some_and(|p| p.exists()) {
        return Ok(None);
    }
    parse(view, &paths.iter().map(PathBuf::from).collect::<Vec<_>>())
        .map(Some)
        .ok_or("invalid-selection")
}

#[tauri::command]
pub fn explorer_enabled() -> bool {
    !disabled_marker().is_some_and(|p| p.exists())
}

#[tauri::command]
pub fn set_explorer_enabled(enabled: bool) -> Result<(), String> {
    let marker = disabled_marker().ok_or("LOCALAPPDATA")?;
    if enabled {
        match std::fs::remove_file(marker) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    } else {
        if let Some(file) = hint_path() {
            let _ = std::fs::remove_file(file);
        }
        std::fs::create_dir_all(marker.parent().unwrap())
            .and_then(|_| std::fs::write(marker, []))
            .map_err(|e| e.to_string())
    }?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn explorer_scope() {
        let base = std::env::temp_dir().join(format!("stonesvn-explorer-{}", std::process::id()));
        let root = base.join("项目 @");
        let nested = root.join("src/nested");
        for dir in [&root, &nested] {
            fs::create_dir_all(dir.join(".svn")).unwrap();
            fs::write(dir.join(".svn/wc.db"), []).unwrap();
        }
        let files = [root.join("src/a@b"), root.join("-b c")];
        for f in &files {
            fs::write(f, []).unwrap();
        }
        assert_eq!(parse("commit", &files).unwrap().files, ["src/a@b", "-b c"]);
        assert_eq!(
            parse("commit", &[root.join("src")])
                .unwrap()
                .directory
                .as_deref(),
            Some("src")
        );
        assert!(parse("update", &[root.clone()]).unwrap().files.is_empty());
        assert!(parse("diff", &files).is_none());
        assert!(parse("checkout", &[base.clone()]).is_some());
        assert!(parse("checkout", &[root.clone()]).is_none());
        assert!(parse("revert", &[root.join(".svn/wc.db")]).is_none());
        assert!(parse("add", &[root.join("src/../-b c")]).is_none());
        fs::write(nested.join("file"), []).unwrap();
        assert!(parse("commit", &[files[0].clone(), nested.join("file")]).is_none());
        assert!(parse("unknown", &files).is_none());
        let snapshot = format!("{}\n?\tsrc/a@b\nM\t-b c\n", root.display());
        assert!(suggested("add", &files[..1], &snapshot));
        assert!(!suggested("add", &files, &snapshot));
        assert!(suggested("revert", &files[1..], &snapshot));
        assert!(!suggested("revert", &files[..1], &snapshot));
        fs::remove_dir_all(base).unwrap();
    }
}

#[cfg(windows)]
#[tauri::command]
pub async fn set_explorer_workspaces(paths: Vec<String>) -> Result<(), String> {
    use std::collections::BTreeMap;
    static SCAN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Some(directory) = overlay_directory() else {
        return Ok(());
    };
    let roots: Vec<_> = paths
        .into_iter()
        .filter(|path| {
            let path = Path::new(path);
            valid(path) && working_copy(path).is_some()
        })
        .collect();
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let manifest = directory.join("workspaces");
    let list = roots.join("\n");
    if std::fs::read_to_string(&manifest).ok().as_deref() != Some(&list) {
        let temp = directory.join("workspaces.tmp");
        std::fs::write(&temp, &list).map_err(|error| error.to_string())?;
        std::fs::rename(temp, &manifest).map_err(|error| error.to_string())?;
    }
    let Ok(_scan) = SCAN.try_lock() else {
        return Ok(());
    };
    if !explorer_enabled() {
        return Ok(());
    }
    for path in roots {
        if std::fs::read_to_string(&manifest).ok().as_deref() != Some(&list) {
            break;
        }
        let file = directory.join(overlay_snapshot_name(&path));
        if let Ok(entries) = crate::svn::explorer_status(&path).await {
            let mut rows = BTreeMap::new();
            for entry in entries {
                let rank = match (entry.status_code.as_str(), entry.prop_status.as_str()) {
                    ("conflicted", _) | (_, "conflicted") => 3,
                    ("normal", "modified") => 2,
                    ("normal", _) => 1,
                    (
                        "modified" | "added" | "deleted" | "missing" | "replaced" | "obstructed",
                        _,
                    ) => 2,
                    _ => continue,
                };
                let relative = entry.path.replace('\\', "/");
                let mut target = relative.as_str();
                loop {
                    rows.entry(target.to_owned())
                        .and_modify(|previous| *previous = rank.max(*previous))
                        .or_insert(rank);
                    if target == "." {
                        break;
                    }
                    target = target.rsplit_once('/').map_or(".", |(parent, _)| parent);
                }
            }
            let mut text = format!("{path}\n");
            for (relative, rank) in rows {
                text.push_str(&format!("{}\t{relative}\n", ["", "N", "M", "C"][rank]));
            }
            if text.len() <= 8 * 1024 * 1024
                && std::fs::read_to_string(&file).ok().as_deref() != Some(&text)
            {
                let tmp = file.with_extension(format!("{}.overlay.tmp", std::process::id()));
                if std::fs::create_dir_all(file.parent().unwrap()).is_ok()
                    && std::fs::write(&tmp, text).is_ok()
                    && std::fs::rename(tmp, &file).is_ok()
                {
                    use std::os::windows::ffi::OsStrExt;
                    use windows_sys::Win32::UI::Shell::{
                        SHChangeNotify, SHCNE_UPDATEDIR, SHCNF_PATHW,
                    };
                    let root: Vec<_> = Path::new(&path)
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect();
                    unsafe {
                        SHChangeNotify(
                            SHCNE_UPDATEDIR as i32,
                            SHCNF_PATHW,
                            root.as_ptr().cast(),
                            std::ptr::null(),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}
