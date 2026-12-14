use super::{executor::git_path, runtime};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn write_state(path: &Path, state: &State) -> Result<(), String> {
    runtime::atomic_write(path, &serde_json::to_vec(state).map_err(|e| e.to_string())?)
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct State {
    pub pending: Option<Pending>,
    pub update: Option<Update>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub base: String,
    /// Local ref before the recorded commit; differs from base for a new remote branch.
    #[serde(default)]
    pub parent: Option<String>,
    pub commit: String,
    pub branch: String,
    pub remote: String,
    pub remote_url: String,
    pub target: String,
    pub files: Vec<String>,
    #[serde(default)]
    pub index_reconciled: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update {
    pub branch: String,
    pub marker: String,
    pub backup: Option<String>,
    pub merged: Option<String>,
    pub base: String,
    pub incoming: String,
    pub stash: Option<String>,
    /// None is an older journal whose protection state must be inspected conservatively.
    #[serde(default)]
    pub protected_changes: Option<bool>,
    pub phase: String,
}
pub(super) async fn repository_lock(path: &Path) -> Result<fs::File, String> {
    use fs2::FileExt;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(git_path(path, "stonesvn-operation.lock").await?)
        .map_err(|e| e.to_string())?;
    file.try_lock_exclusive()
        .map_err(|_| "Another StoneSVN process is changing this repository")?;
    Ok(file)
}
async fn state_path(path: &Path) -> Result<PathBuf, String> {
    git_path(path, "stonesvn-state.json").await
}
pub(super) async fn load(path: &Path) -> Result<State, String> {
    match fs::read(state_path(path).await?) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("Invalid recovery state: {e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e.to_string()),
    }
}
pub(super) async fn save(path: &Path, state: &State) -> Result<(), String> {
    write_state(&state_path(path).await?, state)
}
