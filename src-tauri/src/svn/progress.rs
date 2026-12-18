use std::{path::Path, sync::Mutex};

use serde::Serialize;
use tauri::ipc::Channel;

#[derive(Clone, Serialize)]
pub struct Item {
    action: &'static str,
    path: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    Phase { phase: &'static str },
    Items { items: Vec<Item> },
}

pub struct Progress {
    channel: Channel<Event>,
    checkout_root: Option<String>,
    #[cfg(windows)]
    resolved_root: Option<String>,
    pending: Mutex<Vec<Item>>,
}

pub(super) fn notification(line: &str) -> Option<(&[u8], &str)> {
    let bytes = line.as_bytes();
    if bytes.len() < 6
        || bytes[4] != b' '
        || !bytes[..4].iter().all(|b| b" ADUCGERB".contains(b))
        || !bytes[..4].iter().any(|b| b"ADUCGER".contains(b))
    {
        return None;
    }
    Some((&bytes[..4], &line[5..]))
}

// SVN may expand a Windows short directory name or change the case of the
// TEMP directory. Resolve the parent once, before the checkout creates its root.
#[cfg(windows)]
fn windows_root(root: &str) -> String {
    let path = Path::new(root);
    let canonical = path
        .canonicalize()
        .ok()
        .or_else(|| Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?)));
    super::operations::normalize_svn_path(&canonical.as_deref().unwrap_or(path).to_string_lossy())
}

#[cfg(any(windows, test))]
fn strip_windows_root<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let root = root.trim_end_matches('/');
    if !path.get(..root.len())?.eq_ignore_ascii_case(root) {
        return None;
    }
    let tail = &path[root.len()..];
    if tail.is_empty() {
        Some(".")
    } else {
        tail.strip_prefix('/')
    }
}

impl Progress {
    pub fn new(channel: Channel<Event>, checkout_root: Option<String>) -> Self {
        Self {
            channel,
            #[cfg(windows)]
            resolved_root: checkout_root.as_deref().map(windows_root),
            checkout_root,
            pending: Mutex::new(Vec::new()),
        }
    }

    pub fn phase(&self, phase: &'static str) {
        self.flush();
        let _ = self.channel.send(Event::Phase { phase });
    }

    pub(super) fn line(&self, line: &str) {
        let (action, path) = if let Some((status, path)) = notification(line) {
            let action = if status.contains(&b'C') {
                "conflict"
            } else {
                match (status[0], status[1]) {
                    (b'A', _) => "added",
                    (b'D', _) => "deleted",
                    (b'R', _) => "replaced",
                    (b'E', _) => "existing",
                    (b'G', _) | (_, b'G') => "merged",
                    _ => "updated",
                }
            };
            (action, path)
        } else if let Some(path) = line
            .strip_prefix("Restored '")
            .and_then(|line| line.strip_suffix('\''))
        {
            ("restored", path)
        } else {
            return;
        };
        let path = self
            .checkout_root
            .as_deref()
            .and_then(|root| Path::new(path).strip_prefix(root).ok())
            .map(|path| {
                if path.as_os_str().is_empty() {
                    ".".into()
                } else {
                    path.to_string_lossy().into_owned()
                }
            })
            .unwrap_or_else(|| path.to_owned());
        #[cfg(windows)]
        let path = {
            let path = super::operations::normalize_svn_path(&path);
            self.resolved_root
                .as_deref()
                .and_then(|root| strip_windows_root(&path, root))
                .map(str::to_owned)
                .unwrap_or(path)
        };
        let mut pending = self.pending.lock().unwrap();
        pending.push(Item { action, path });
        if pending.len() >= 100 {
            drop(pending);
            self.flush();
        }
    }

    pub fn flush(&self) {
        let items = std::mem::take(&mut *self.pending.lock().unwrap());
        if !items.is_empty() {
            let _ = self.channel.send(Event::Items { items });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::strip_windows_root;

    #[test]
    fn windows_checkout_preserves_file_case_and_directory_boundaries() {
        let root = "C:/Users/Runner/Temp/wc";
        assert_eq!(
            strip_windows_root("C:/Users/runner/TEMP/wc/中文 @.TxT", root),
            Some("中文 @.TxT")
        );
        assert_eq!(
            strip_windows_root("C:/Users/runner/TEMP/wc-other/file", root),
            None
        );
    }
}
