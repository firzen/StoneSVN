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
