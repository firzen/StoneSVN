use std::path::{Component, Path, PathBuf};

pub fn disabled_marker() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("com.orcasvn.desktop")
            .join("explorer.disabled"),
    )
}

pub fn working_copy(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|dir| dir.join(".svn/wc.db").is_file())
}

pub fn valid(path: &Path) -> bool {
    path.is_absolute()
        && !path.components().any(|c| match c {
            Component::ParentDir => true,
            Component::Normal(name) => name.eq_ignore_ascii_case(".svn"),
            _ => false,
        })
}

pub fn applicable(view: &str, svn: bool, directory: bool, count: usize) -> bool {
    if count == 0 {
        return false;
    }
    match view {
        "workspace" => svn || (directory && count == 1),
        "checkout" => !svn && directory && count == 1,
        "log" | "properties" => svn && count == 1,
        "cleanup" => svn && directory && count == 1,
        "diff" => svn && !directory && count == 1,
        "update" | "commit" | "revert" | "add" => svn && (count == 1 || !directory),
        _ => false,
    }
}

// A short-lived hint only. The app always rechecks status before a mutation.
// Tabs and newlines cannot occur in Win32 file names.
pub fn hint_path() -> Option<PathBuf> {
    Some(disabled_marker()?.with_file_name("explorer.status"))
}

pub fn suggested(view: &str, paths: &[PathBuf], snapshot: &str) -> bool {
    let mut lines = snapshot.lines();
    let Some(root) = lines.next() else {
        return true;
    };
    let root = Path::new(root);
    if paths
        .iter()
        .any(|p| !p.starts_with(root) || working_copy(p) != Some(root))
    {
        return true;
    }
    let entries: Vec<_> = lines.filter_map(|line| line.split_once('\t')).collect();
    paths.iter().all(|p| {
        let relative = p.strip_prefix(root).unwrap();
        let unversioned = entries
            .iter()
            .any(|(kind, name)| *kind == "?" && relative == Path::new(name));
        match view {
            "add" => unversioned,
            "revert" => entries
                .iter()
                .any(|(kind, name)| *kind == "M" && Path::new(name).starts_with(relative)),
            _ => true,
        }
    })
}

pub fn overlay_directory() -> Option<PathBuf> {
    Some(hint_path()?.with_file_name("explorer-overlays-v2"))
}

pub fn overlay_key(path: &str) -> String {
    path.replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn overlay_snapshot_name(path: &str) -> String {
    // Stable across the app and Explorer processes.
    let hash = overlay_key(path)
        .bytes()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    format!("{hash:016x}.status")
}

pub fn overlay_workspace<'a>(roots: &'a [String], path: &str) -> Option<&'a str> {
    roots
        .iter()
        .filter(|root| {
            let root = overlay_key(root);
            path == root
                || path
                    .strip_prefix(&root)
                    .is_some_and(|suffix| suffix.starts_with('\\'))
        })
        .max_by_key(|root| root.len())
        .map(String::as_str)
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    #[test]
    fn overlay_snapshots_are_selected_only_for_registered_workspaces() {
        let roots = vec![
            "D:/svn/one".into(),
            "D:/svn/two".into(),
            "D:/svn/two/nested".into(),
        ];
        assert_eq!(
            overlay_workspace(&roots, &overlay_key("d:/SVN/ONE/a.txt")),
            Some("D:/svn/one")
        );
        assert_eq!(
            overlay_workspace(&roots, &overlay_key("D:/svn/two/nested/b.txt")),
            Some("D:/svn/two/nested")
        );
        assert_eq!(
            overlay_workspace(&roots, &overlay_key("D:/svn/one-other/a.txt")),
            None
        );
        assert_ne!(
            overlay_snapshot_name(&roots[0]),
            overlay_snapshot_name(&roots[1])
        );
        assert_eq!(
            overlay_snapshot_name(&roots[0]),
            overlay_snapshot_name("d:\\SVN\\ONE\\")
        );
    }
}
