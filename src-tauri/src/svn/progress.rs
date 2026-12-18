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

impl Progress {
    pub fn new(channel: Channel<Event>, checkout_root: Option<String>) -> Self {
        Self {
            channel,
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
        let path = path.replace('\\', "/");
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
