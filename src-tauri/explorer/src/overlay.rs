use super::*;
use std::{
    collections::HashMap,
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

const ICONS: [&str; 3] = ["conflict", "modified", "normal"];
pub const COUNT: usize = ICONS.len();

#[derive(Default)]
struct Snapshot {
    checked: Option<Instant>,
    roots: Vec<String>,
    loaded: Option<(String, HashMap<String, usize>)>,
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);

fn read_snapshot(file: &Path) -> HashMap<String, usize> {
    let Some(text) = std::fs::File::open(file).ok().and_then(|file| {
        use std::io::Read;
        let mut text = String::new();
        file.take(8 * 1024 * 1024 + 1)
            .read_to_string(&mut text)
            .ok()?;
        (text.len() <= 8 * 1024 * 1024).then_some(text)
    }) else {
        return HashMap::new();
    };
    let mut lines = text.lines();
    let Some(root) = lines.next().map(PathBuf::from) else {
        return HashMap::new();
    };
    lines
        .filter_map(|line| {
            let (kind, relative) = line.split_once('\t')?;
            let kind = match kind {
                "C" => 0,
                "M" => 1,
                "N" => 2,
                _ => return None,
            };
            let path = if relative == "." {
                root.clone()
            } else {
                root.join(relative)
            };
            Some((overlay_key(&path.to_string_lossy()), kind))
        })
        .collect()
}

#[implement(IShellIconOverlayIdentifier)]
pub struct Overlay {
    _lease: Lease,
    kind: usize,
}

impl Overlay {
    pub fn create(kind: usize) -> IShellIconOverlayIdentifier {
        Self {
            _lease: Lease::new(),
            kind,
        }
        .into()
    }
}

impl IShellIconOverlayIdentifier_Impl for Overlay_Impl {
    fn IsMemberOf(&self, path: &PCWSTR, _: u32) -> Result<()> {
        if path.is_null() || disabled_marker().is_some_and(|marker| marker.exists()) {
            return Err(S_FALSE.into());
        }
        let path = unsafe { path.to_string() }.map_err(|_| Error::from(E_INVALIDARG))?;
        let mut guard = SNAPSHOT.lock().map_err(|_| Error::from(E_FAIL))?;
        let snapshot = guard.get_or_insert_with(Snapshot::default);
        if snapshot
            .checked
            .is_none_or(|time| time.elapsed() >= Duration::from_secs(2))
        {
            snapshot.checked = Some(Instant::now());
            snapshot.roots = overlay_directory()
                .and_then(|dir| std::fs::read_to_string(dir.join("workspaces")).ok())
                .map(|text| text.lines().map(str::to_owned).collect())
                .unwrap_or_default();
            snapshot.loaded = None;
        }
        let path = overlay_key(&path);
        let Some(root) = overlay_workspace(&snapshot.roots, &path).map(str::to_owned) else {
            return Err(S_FALSE.into());
        };
        if snapshot
            .loaded
            .as_ref()
            .is_none_or(|(loaded, _)| loaded != &root)
        {
            let entries = overlay_directory()
                .map(|dir| read_snapshot(&dir.join(overlay_snapshot_name(&root))))
                .unwrap_or_default();
            snapshot.loaded = Some((root, entries));
        }
        if snapshot
            .loaded
            .as_ref()
            .and_then(|(_, entries)| entries.get(&path))
            == Some(&self.kind)
        {
            Ok(())
        } else {
            Err(S_FALSE.into())
        }
    }

    fn GetOverlayInfo(
        &self,
        file: PWSTR,
        capacity: i32,
        index: *mut i32,
        flags: *mut u32,
    ) -> Result<()> {
        let icon = executable()?
            .with_file_name("explorer")
            .join(format!("overlay-small-{}.ico", ICONS[self.kind]));
        let wide: Vec<_> = icon.as_os_str().encode_wide().chain([0]).collect();
        if file.is_null()
            || index.is_null()
            || flags.is_null()
            || capacity < 0
            || wide.len() > capacity as usize
        {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), file.0, wide.len());
            *index = 0;
            *flags = 3; // ISIOI_ICONFILE | ISIOI_ICONINDEX
        }
        Ok(())
    }

    fn GetPriority(&self) -> Result<i32> {
        Ok(self.kind as i32)
    }
}
