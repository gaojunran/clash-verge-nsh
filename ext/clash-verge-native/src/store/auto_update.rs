//! Scheduled subscription auto update (`docs/profiles-geo.md`).
//!
//! The timer runs on its own thread once per process, like the proxy guard. It
//! sleeps for `verge.yaml`'s `profile_auto_update_interval` minutes (0 disables
//! it; patching the interval wakes it and restarts the wait), then refreshes
//! every remote subscription whose `option.allow_auto_update` is on. Each run
//! replaces the status JSON the shell polls for notifications and card states.

use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use clash_verge_profile::PrfItem;
use serde::Serialize;
use tokio::sync::Notify;

use super::{Config, profiles};
use crate::render::ProfileSummary;

/// What one subscription's auto update did.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AutoUpdateResult {
    pub uid: String,
    pub name: String,
    pub success: bool,
    pub message: String,
    pub at: u64,
}

/// The latest timer run, as JSON for the shell.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AutoUpdateStatus {
    last_run_at: u64,
    results: Vec<AutoUpdateResult>,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

fn status_slot() -> &'static Mutex<AutoUpdateStatus> {
    static STATUS: OnceLock<Mutex<AutoUpdateStatus>> = OnceLock::new();
    STATUS.get_or_init(|| Mutex::new(AutoUpdateStatus::default()))
}

/// The configured interval in minutes, or `None` when the timer is off.
pub fn interval_minutes(store: &Config) -> Option<u64> {
    store
        .verge_snapshot()
        .profile_auto_update_interval
        .filter(|minutes| *minutes > 0)
}

/// The configured interval as a duration.
pub fn interval(store: &Config) -> Option<Duration> {
    interval_minutes(store).map(|minutes| Duration::from_secs(minutes.saturating_mul(60)))
}

/// Whether the timer should refresh this entry. Local entries and chain items
/// never participate; a remote subscription defaults to enabled, as upstream's
/// `allow_auto_update` does.
pub fn auto_update_enabled(item: &PrfItem) -> bool {
    item.itype.as_deref() == Some("remote")
        && item
            .option
            .as_ref()
            .and_then(|option| option.allow_auto_update)
            .unwrap_or(true)
}

/// The remote subscriptions due on the next tick, as `(uid, name)`.
pub fn due_profiles(store: &Config) -> Vec<(String, String)> {
    store
        .profiles_snapshot()
        .items
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|item| auto_update_enabled(item))
        .filter_map(|item| {
            Some((
                item.uid.as_ref()?.to_string(),
                item.name
                    .as_ref()
                    .map(|name| name.to_string())
                    .unwrap_or_default(),
            ))
        })
        .collect()
}

/// Refreshes every enabled subscription once, recording the batch result.
pub(crate) async fn run_tick_with<F, Fut>(store: &'static Config, update: F) -> AutoUpdateStatus
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<ProfileSummary, String>>,
{
    let due = due_profiles(store);
    let mut results = Vec::with_capacity(due.len());
    for (uid, name) in due {
        let at = now();
        match update(uid.clone()).await {
            Ok(_) => results.push(AutoUpdateResult {
                uid,
                name,
                success: true,
                message: String::new(),
                at,
            }),
            Err(message) => results.push(AutoUpdateResult {
                uid,
                name,
                success: false,
                message,
                at,
            }),
        }
    }
    let status = AutoUpdateStatus {
        last_run_at: now(),
        results,
    };
    *status_slot()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = status.clone();
    status
}

/// The timer loop: while an interval is configured, wait for it, then run one
/// tick; a wake from `patchVerge` restarts the wait so a new interval or 0 takes
/// effect at once.
pub async fn loop_with<F, Fut>(store: &'static Config, wake: Arc<Notify>, tick: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    loop_timed(wake, || interval(store), tick).await;
}

async fn loop_timed<F, Fut, D>(wake: Arc<Notify>, delay: D, tick: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = ()>,
    D: Fn() -> Option<Duration>,
{
    loop {
        match delay() {
            None => {
                wake.notified().await;
            }
            Some(delay) => {
                tokio::select! {
                    biased;
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(delay) => tick().await,
                }
            }
        }
    }
}

static STARTED: AtomicBool = AtomicBool::new(false);
static WAKE: OnceLock<Arc<Notify>> = OnceLock::new();

/// Starts the background timer once per process on its own runtime thread.
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let wake = WAKE.get_or_init(|| Arc::new(Notify::new())).clone();
    let store = crate::store::config();
    let spawned = std::thread::Builder::new()
        .name("profile-auto-update".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                eprintln!("profile auto update: could not build its runtime");
                return;
            };
            runtime.block_on(loop_with(store, wake, || async {
                run_tick_with(store, |uid| profiles::update_uid(store, uid)).await;
            }));
        });
    if let Err(error) = spawned {
        STARTED.store(false, Ordering::SeqCst);
        eprintln!("profile auto update: could not start its thread: {error}");
    }
}

/// Wakes the timer after `profile_auto_update_interval` changed.
pub fn wake() {
    if let Some(wake) = WAKE.get() {
        wake.notify_one();
    }
}

/// The latest run as JSON (`lastRunAt`, `results`), empty before the first tick.
pub fn status_json() -> String {
    let status = status_slot()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone();
    serde_json::to_string(&status).unwrap_or_else(|_| "{}".into())
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::{
            Arc, Mutex as StdMutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use super::{due_profiles, interval, run_tick_with};
    use crate::store::{Config, Paths, ensure_defaults};

    fn store_at(tmp: &Path) -> Config {
        let paths = Paths::at(tmp);
        ensure_defaults(&paths).expect("the first launch creates its files");
        Config::at(paths)
    }

    fn write_profiles(paths: &Paths) {
        std::fs::write(
            paths.profiles_index(),
            "current: Rone\nitems:\n\
             - uid: Rone\n  type: remote\n  name: One\n  file: Rone.yaml\n  url: http://127.0.0.1/one.yaml\n  option:\n    allow_auto_update: true\n\
             - uid: Rtwo\n  type: remote\n  name: Two\n  file: Rtwo.yaml\n  url: http://127.0.0.1/two.yaml\n  option:\n    allow_auto_update: false\n\
             - uid: Rdefault\n  type: remote\n  name: Default\n  file: Rdefault.yaml\n  url: http://127.0.0.1/default.yaml\n\
             - uid: Llocal\n  type: local\n  name: Local\n  file: Llocal.yaml\n",
        )
        .expect("profiles.yaml");
    }

    #[test]
    fn due_profiles_only_lists_enabled_remote_subscriptions() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("defaults");
        write_profiles(&paths);
        let store = Config::at(paths);
        let uids: Vec<_> = due_profiles(&store).into_iter().map(|(uid, _)| uid).collect();
        assert_eq!(uids, ["Rone", "Rdefault"]);
    }

    #[tokio::test]
    async fn a_tick_updates_each_due_subscription_and_records_results() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("defaults");
        write_profiles(&paths);
        let store: &'static Config = Box::leak(Box::new(Config::at(paths)));
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let seen = Arc::clone(&calls);

        let status = run_tick_with(store, move |uid| {
            let calls = Arc::clone(&seen);
            async move {
                calls.lock().unwrap().push(uid.clone());
                if uid == "Rdefault" {
                    Err("status 404".to_string())
                } else {
                    Ok(crate::render::summary_at(store))
                }
            }
        })
        .await;

        assert_eq!(calls.lock().unwrap().as_slice(), &["Rone", "Rdefault"]);
        assert!(status.last_run_at > 0);
        assert_eq!(status.results.len(), 2);
        assert_eq!(status.results[0].uid, "Rone");
        assert_eq!(status.results[0].name, "One");
        assert!(status.results[0].success);
        assert!(!status.results[1].success);
        assert_eq!(status.results[1].message, "status 404");
    }

    #[tokio::test]
    async fn toggling_auto_update_persists_the_option_and_changes_due_profiles() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("defaults");
        write_profiles(&paths);
        let store = Config::at(paths.clone());

        let summary = crate::store::profiles::set_auto_update(&store, "Rdefault".into(), false)
            .await
            .expect("the option saves");
        let entry = summary
            .items
            .iter()
            .find(|item| item.uid == "Rdefault")
            .expect("the entry is in the summary");
        assert!(!entry.auto_update);
        let uids: Vec<_> = due_profiles(&store).into_iter().map(|(uid, _)| uid).collect();
        assert_eq!(uids, ["Rone"]);
        let raw = std::fs::read_to_string(paths.profiles_index()).expect("profiles.yaml");
        assert!(raw.contains("allow_auto_update: false"), "{raw}");

        let reloaded = Config::at(paths);
        let uids: Vec<_> = due_profiles(&reloaded).into_iter().map(|(uid, _)| uid).collect();
        assert_eq!(uids, ["Rone"], "the choice survives a restart");

        let error = crate::store::profiles::set_auto_update(&store, "Llocal".into(), false)
            .await
            .expect_err("local profiles have no auto update toggle");
        assert!(error.contains("not a remote subscription"), "{error}");
    }

    #[tokio::test]
    async fn interval_reads_the_verge_field_and_zero_turns_it_off() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        assert_eq!(interval(&store), None);
        store
            .patch_verge(&crate::store::verge::IVerge {
                profile_auto_update_interval: Some(30),
                ..Default::default()
            })
            .await
            .expect("interval saved");
        assert_eq!(interval(&store), Some(std::time::Duration::from_secs(30 * 60)));
        store
            .patch_verge(&crate::store::verge::IVerge {
                profile_auto_update_interval: Some(0),
                ..Default::default()
            })
            .await
            .expect("interval cleared");
        assert_eq!(interval(&store), None);
    }

    #[tokio::test(start_paused = true)]
    async fn loop_ticks_on_the_interval_and_restarts_when_woken() {
        let minutes = Arc::new(StdMutex::new(1u64));
        let delays = Arc::clone(&minutes);
        let wake = Arc::new(tokio::sync::Notify::new());
        let ticks = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&ticks);
        let handle = tokio::spawn(super::loop_timed(
            wake.clone(),
            move || {
                let value = *delays.lock().unwrap();
                (value > 0).then(|| std::time::Duration::from_secs(value * 60))
            },
            move || {
                let counted = Arc::clone(&counted);
                async move {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
            },
        ));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(ticks.load(Ordering::SeqCst), 0);

        tokio::time::advance(std::time::Duration::from_secs(60)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(ticks.load(Ordering::SeqCst), 1, "ticks after one minute");

        // Changing the interval wakes the loop and restarts the wait with it.
        *minutes.lock().unwrap() = 2;
        wake.notify_one();
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        tokio::time::advance(std::time::Duration::from_secs(60)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(ticks.load(Ordering::SeqCst), 1, "the new two-minute wait restarted");
        tokio::time::advance(std::time::Duration::from_secs(60)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(ticks.load(Ordering::SeqCst), 2);

        *minutes.lock().unwrap() = 0;
        wake.notify_one();
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        tokio::time::advance(std::time::Duration::from_secs(600)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(ticks.load(Ordering::SeqCst), 2, "off stops ticking");
        handle.abort();
    }
}
