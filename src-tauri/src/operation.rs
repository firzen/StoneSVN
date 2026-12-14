//! Cancellation is scoped to an explicit UI task, never to unrelated SVN reads.
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, OnceLock};
use tokio::sync::watch;

pub const CANCELLED: &str = "STONE_SVN_OPERATION_CANCELLED";
static TASKS: OnceLock<Mutex<HashMap<String, watch::Sender<bool>>>> = OnceLock::new();

fn tasks() -> &'static Mutex<HashMap<String, watch::Sender<bool>>> {
    TASKS.get_or_init(Default::default)
}

pub fn begin(id: String) -> Result<(), String> {
    let mut tasks = tasks().lock().map_err(|e| e.to_string())?;
    if id.is_empty() || tasks.contains_key(&id) {
        return Err("Invalid or duplicate operation ID".into());
    }
    let (sender, _) = watch::channel(false);
    tasks.insert(id, sender);
    Ok(())
}

pub fn cancel(id: &str) -> Result<bool, String> {
    let tasks = tasks().lock().map_err(|e| e.to_string())?;
    if let Some(sender) = tasks.get(id) {
        sender.send_replace(true);
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn finish(id: &str) {
    if let Ok(mut tasks) = tasks().lock() {
        tasks.remove(id);
    }
}

struct Guard(String);
impl Drop for Guard {
    fn drop(&mut self) {
        finish(&self.0);
    }
}

pub async fn run<T>(
    id: Option<String>,
    work: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let _guard = id.clone().map(Guard);
    step(id, work).await
}

// Connection probes can prompt and retry before the mutation starts. Keep the
// cancellation signal for the whole UI task until run() or finish() consumes it.
pub async fn step<T>(
    id: Option<String>,
    work: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let Some(id) = id else { return work.await };
    let mut cancelled = tasks()
        .lock()
        .map_err(|e| e.to_string())?
        .get(&id)
        .ok_or("Operation not registered")?
        .subscribe();
    if *cancelled.borrow() {
        return Err(CANCELLED.into());
    }
    // Dropping work drops the executor's kill_on_drop child. Prefer a result
    // already available to cancellation; never relabel a known success.
    tokio::select! {
        biased;
        result = work => result,
        _ = cancelled.changed() => Err(CANCELLED.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_is_scoped_and_early_cancel_does_not_start_work() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                begin("early".into()).unwrap();
                begin("other".into()).unwrap();
                assert!(begin("early".into()).is_err());
                assert!(cancel("early").unwrap());
                let mut started = false;
                let result = run(Some("early".into()), async {
                    started = true;
                    Ok(())
                })
                .await;
                assert_eq!(result.unwrap_err(), CANCELLED);
                assert!(!started);
                assert_eq!(
                    run(Some("other".into()), async { Ok(42) }).await.unwrap(),
                    42
                );
                assert!(!cancel("early").unwrap());
                assert!(!cancel("other").unwrap());
            });
    }

    #[test]
    fn cancelling_running_work_drops_it_and_cleans_registry() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                begin("running".into()).unwrap();
                let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                struct DropFlag(std::sync::Arc<std::sync::atomic::AtomicBool>);
                impl Drop for DropFlag {
                    fn drop(&mut self) {
                        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                let signal = dropped.clone();
                let work = async move {
                    let _flag = DropFlag(signal);
                    tokio::task::yield_now().await;
                    cancel("running").unwrap();
                    std::future::pending::<Result<(), String>>().await
                };
                assert_eq!(
                    run(Some("running".into()), work).await.unwrap_err(),
                    CANCELLED
                );
                assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
                assert!(!cancel("running").unwrap());
            });
    }
}
