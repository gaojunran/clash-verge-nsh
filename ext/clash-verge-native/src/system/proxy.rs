//! The system proxy switch (`docs/system.md`).
//!
//! Upstream's `sysopt.rs` owns a pair of targets, a PAC script, a guard and the
//! lifecycle around the core. This increment covers the smallest real switch: the
//! global proxy at `127.0.0.1:<config.yaml mixed-port>`, with upstream's Linux
//! bypass list and `verge.yaml`'s `enable_system_proxy` field. After a set the
//! Linux path reads the state back through the same `sysproxy` crate, because
//! `gsettings` failures are otherwise invisible (the crate only checks that the
//! command spawned, not that it exited successfully).

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::{Mutex, Notify};

use crate::store::{Config, verge::IVerge};

const PROXY_HOST: &str = "127.0.0.1";
const DEFAULT_BYPASS: &str = "localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1";
const BYPASS_SEPARATOR: &str = ",";

/// Serializes OS proxy writes so a port-change sync cannot race a switch press.
static PROXY_LOCK: Mutex<()> = Mutex::const_new(());

/// Upstream's `sysopt::format_bypass` (`src-tauri/src/core/sysopt.rs:276`).
pub fn format_bypass(use_default: bool, custom_bypass: &str) -> String {
    if custom_bypass.is_empty() {
        DEFAULT_BYPASS.into()
    } else if use_default {
        format!("{DEFAULT_BYPASS}{BYPASS_SEPARATOR}{custom_bypass}")
    } else {
        custom_bypass.into()
    }
}

/// The bypass list `verge.yaml` asks for.
pub fn bypass_for(verge: &IVerge) -> String {
    format_bypass(
        verge.use_default_bypass.unwrap_or(true),
        verge.system_proxy_bypass.as_deref().unwrap_or(""),
    )
}

/// The mixed port this app renders and runs (`config.yaml`, `IClashTemp`).
///
/// Upstream resolves `MixedPort::desired` from `verge_mixed_port` first, but in
/// this app the settings page edits `config.yaml`'s `mixed-port` and the
/// renderer follows it (`render/mod.rs`), so that is the port the proxy must
/// point at.
pub fn mixed_port(store: &Config) -> u16 {
    store.clash_snapshot().get_client_info().mixed_port
}

/// The target passed to `sysproxy` for one side of the switch.
pub fn proxy_for(port: u16, bypass: &str, enable: bool) -> sysproxy::Sysproxy {
    sysproxy::Sysproxy {
        host: PROXY_HOST.into(),
        port,
        bypass: bypass.into(),
        enable,
    }
}

/// Applies the target and, on Linux, proves the OS state changed.
fn apply_native(port: u16, bypass: String, enable: bool) -> Result<(), String> {
    let proxy = proxy_for(port, &bypass, enable);
    proxy.set_system_proxy().map_err(|error| {
        format!(
            "could not {} the system proxy: {error}",
            if enable { "set" } else { "clear" }
        )
    })?;

    // `sysproxy`'s Linux setters only spawn `gsettings`; a missing session bus or
    // a failed write leaves the old state and still returns Ok. Read it back.
    let actual = sysproxy::Sysproxy::get_system_proxy().map_err(|error| {
        format!("the system proxy was written but could not be read back: {error}")
    })?;
    let matches =
        actual.enable == enable && (!enable || (actual.host == PROXY_HOST && actual.port == port));
    if !matches {
        return Err(format!(
            "the system proxy did not change: wanted enable={enable} host={PROXY_HOST} port={port}, read back enable={} host={} port={}",
            actual.enable, actual.host, actual.port
        ));
    }
    Ok(())
}

async fn apply_os(port: u16, bypass: String, enable: bool) -> Result<(), String> {
    let _guard = PROXY_LOCK.lock().await;
    tokio::task::spawn_blocking(move || apply_native(port, bypass, enable))
        .await
        .map_err(|error| format!("the system proxy task did not finish: {error}"))?
}

/// Flips the switch: write the OS proxy first, then `verge.yaml`, and put the
/// OS back if the save fails.
async fn set_enabled_using<F, Fut>(store: &Config, enabled: bool, apply: F) -> Result<(), String>
where
    F: Fn(u16, String, bool) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    let previous = verge.enable_system_proxy.unwrap_or(false);
    let port = mixed_port(store);
    let bypass = bypass_for(&verge);

    apply(port, bypass.clone(), enabled).await?;

    let patch = IVerge {
        enable_system_proxy: Some(enabled),
        ..Default::default()
    };
    if let Err(error) = store.patch_verge(&patch).await {
        let _ = apply(port, bypass, previous).await;
        return Err(error);
    }
    Ok(())
}

pub async fn enable(store: &Config, enabled: bool) -> Result<(), String> {
    set_enabled_using(store, enabled, |port, bypass, enable| async move {
        apply_os(port, bypass, enable).await
    })
    .await
}

/// Re-points an enabled system proxy after the core's mixed port changed.
async fn sync_using<F, Fut>(store: &Config, apply: F) -> Result<(), String>
where
    F: Fn(u16, String, bool) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    if !verge.enable_system_proxy.unwrap_or(false) {
        return Ok(());
    }
    apply(mixed_port(store), bypass_for(&verge), true).await
}

/// Called after `config.yaml` changes its `mixed-port`: keeps the OS proxy
/// pointing at the port the core will bind. A disabled switch is left alone.
pub async fn sync_system_proxy(store: &Config) -> Result<(), String> {
    sync_using(store, |port, bypass, enable| async move {
        apply_os(port, bypass, enable).await
    })
    .await
}

/// Upstream's guard interval (`proxy_guard_duration`), at least one second.
pub fn guard_interval(store: &Config) -> Duration {
    let seconds = store
        .verge_snapshot()
        .proxy_guard_duration
        .unwrap_or(30)
        .max(1);
    Duration::from_secs(seconds)
}

/// The guard only rewrites the OS proxy while both switches are on.
fn guard_enabled(store: &Config) -> bool {
    let verge = store.verge_snapshot();
    verge.enable_system_proxy.unwrap_or(false) && verge.enable_proxy_guard.unwrap_or(false)
}

/// Re-applies the system proxy once, if the guard is active. Returns whether
/// the OS was touched. The applier is a parameter so tests can record calls.
pub async fn reapply_guard_with<F, Fut>(store: &Config, apply: F) -> Result<bool, String>
where
    F: Fn(u16, String, bool) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    if !verge.enable_system_proxy.unwrap_or(false) || !verge.enable_proxy_guard.unwrap_or(false) {
        return Ok(false);
    }
    apply(mixed_port(store), bypass_for(&verge), true).await?;
    Ok(true)
}

/// The timer loop: applies at once when both switches are on, then every
/// `proxy_guard_duration` seconds, waking early when the settings change.
pub async fn guard_loop_with<F, Fut>(store: &'static Config, wake: Arc<Notify>, apply: F)
where
    F: Fn(u16, String, bool) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    loop {
        if guard_enabled(store) {
            if let Err(error) = reapply_guard_with(store, &apply).await {
                eprintln!("proxy guard: {error}");
            }
            tokio::select! {
                _ = tokio::time::sleep(guard_interval(store)) => {}
                _ = wake.notified() => {}
            }
        } else {
            wake.notified().await;
        }
    }
}

static GUARD_STARTED: AtomicBool = AtomicBool::new(false);
static GUARD_WAKE: OnceLock<Arc<Notify>> = OnceLock::new();

/// Starts the background guard once per process on its own runtime thread.
/// Called when the shell mounts; it does not need the UI reactive runtime.
pub fn start_proxy_guard() {
    if GUARD_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let wake = GUARD_WAKE.get_or_init(|| Arc::new(Notify::new())).clone();
    let store = crate::store::config();
    let spawned = std::thread::Builder::new()
        .name("proxy-guard".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                eprintln!("proxy guard: could not build its runtime");
                return;
            };
            runtime.block_on(guard_loop_with(
                store,
                wake,
                |port, bypass, enable| async move { apply_os(port, bypass, enable).await },
            ));
        });
    if let Err(error) = spawned {
        GUARD_STARTED.store(false, Ordering::SeqCst);
        eprintln!("proxy guard: could not start its thread: {error}");
    }
}

/// Wakes the guard task after `verge.yaml` changed so a new interval or a
/// switched-off guard takes effect at once.
pub fn wake_proxy_guard() {
    if let Some(wake) = GUARD_WAKE.get() {
        wake.notify_one();
    }
}

pub async fn enable_system_proxy(enabled: bool) -> Result<(), String> {
    enable(crate::store::config(), enabled).await
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex as StdMutex};

    use super::{
        DEFAULT_BYPASS, bypass_for, format_bypass, guard_interval, mixed_port, reapply_guard_with,
        sync_using,
    };
    use crate::store::{Config, Paths, ensure_defaults, io, verge::IVerge};
    use sysproxy::Sysproxy;

    fn store_at(tmp: &Path) -> Config {
        let paths = Paths::at(tmp);
        ensure_defaults(&paths).expect("the first launch creates its files");
        Config::at(paths)
    }

    fn read_verge(store: &Config) -> IVerge {
        io::read_yaml(&store.paths().verge()).expect("verge.yaml parses")
    }

    #[test]
    fn the_bypass_list_follows_the_verge_settings_like_upstream() {
        assert_eq!(format_bypass(true, ""), DEFAULT_BYPASS);
        assert_eq!(format_bypass(false, ""), DEFAULT_BYPASS);
        assert_eq!(
            format_bypass(true, "corp.local"),
            format!("{DEFAULT_BYPASS},corp.local")
        );
        assert_eq!(format_bypass(false, "corp.local"), "corp.local");

        let mut verge = IVerge::default();
        verge.use_default_bypass = Some(true);
        verge.system_proxy_bypass = Some("corp.local".into());
        assert_eq!(bypass_for(&verge), format!("{DEFAULT_BYPASS},corp.local"));
    }

    #[tokio::test]
    async fn toggling_applies_the_configured_port_bypass_and_writes_verge() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        let _ = store
            .patch_verge(&IVerge {
                use_default_bypass: Some(false),
                system_proxy_bypass: Some("corp.local".into()),
                ..Default::default()
            })
            .await
            .expect("the bypass patch is saved");

        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = {
            let calls = Arc::clone(&calls);
            move |port: u16, bypass: String, enable: bool| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push((port, bypass, enable));
                    Ok::<(), String>(())
                }
            }
        };

        super::set_enabled_using(&store, true, &record)
            .await
            .expect("the proxy switch turns on");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            &[(7897, "corp.local".to_string(), true)]
        );
        assert_eq!(read_verge(&store).enable_system_proxy, Some(true));

        super::set_enabled_using(&store, false, &record)
            .await
            .expect("the proxy switch turns off");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            &[
                (7897, "corp.local".to_string(), true),
                (7897, "corp.local".to_string(), false),
            ]
        );
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));
    }

    #[tokio::test]
    async fn a_failed_os_write_leaves_verge_unchanged() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());

        let error = super::set_enabled_using(&store, true, |_, _, _| async {
            Err("no session bus".to_string())
        })
        .await
        .expect_err("the failure is reported");
        assert!(error.contains("session bus"), "{error}");
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));
    }

    #[tokio::test]
    async fn a_port_change_repoints_an_enabled_proxy_and_skips_a_disabled_one() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                ..Default::default()
            })
            .await
            .expect("the switch is saved on");

        let mut clash = io::read_mapping(&paths.clash()).expect("config.yaml parses");
        clash.insert("mixed-port".into(), 7891u64.into());
        io::save_yaml(&paths.clash(), &clash, Some("# Generated by Clash Verge"))
            .expect("the port is saved");
        store.reload().expect("the store reloads");
        assert_eq!(mixed_port(&store), 7891);

        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = |port: u16, bypass: String, enable: bool| {
            let calls = Arc::clone(&calls);
            async move {
                calls.lock().unwrap().push((port, bypass, enable));
                Ok::<(), String>(())
            }
        };
        sync_using(&store, &record).await.expect("the proxy syncs");
        assert_eq!(
            calls.lock().unwrap().last(),
            Some(&(7891, DEFAULT_BYPASS.to_string(), true))
        );

        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(false),
                ..Default::default()
            })
            .await
            .expect("the switch is saved off");
        let before = calls.lock().unwrap().len();
        sync_using(&store, &record)
            .await
            .expect("a disabled switch is left alone");
        assert_eq!(calls.lock().unwrap().len(), before);
    }

    #[tokio::test]
    async fn guard_interval_uses_upstream_default_and_clamps_to_one_second() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        assert_eq!(guard_interval(&store), std::time::Duration::from_secs(30));
        for (value, expected) in [(0u64, 1u64), (1, 1), (15, 15)] {
            store
                .patch_verge(&IVerge {
                    proxy_guard_duration: Some(value),
                    ..Default::default()
                })
                .await
                .expect("the duration is saved");
            assert_eq!(
                guard_interval(&store),
                std::time::Duration::from_secs(expected)
            );
        }
    }

    #[tokio::test]
    async fn guard_reapplies_only_when_both_switches_are_on() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = |port: u16, bypass: String, enable: bool| {
            let calls = Arc::clone(&calls);
            async move {
                calls.lock().unwrap().push((port, bypass, enable));
                Ok::<(), String>(())
            }
        };

        for (system, guard, applies) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            store
                .patch_verge(&IVerge {
                    enable_system_proxy: Some(system),
                    enable_proxy_guard: Some(guard),
                    ..Default::default()
                })
                .await
                .expect("switches saved");
            let before = calls.lock().unwrap().len();
            let changed = reapply_guard_with(&store, &record)
                .await
                .expect("guard tick");
            assert_eq!(changed, applies);
            assert_eq!(calls.lock().unwrap().len(), before + usize::from(applies));
        }
        assert_eq!(
            calls.lock().unwrap().last(),
            Some(&(7897, DEFAULT_BYPASS.to_string(), true))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn guard_loop_reapplies_each_interval_and_stops_when_switched_off() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                enable_proxy_guard: Some(true),
                proxy_guard_duration: Some(2),
                ..Default::default()
            })
            .await
            .expect("guard on");
        let store: &'static Config = Box::leak(Box::new(store));
        let wake = Arc::new(tokio::sync::Notify::new());
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let handle = tokio::spawn(super::guard_loop_with(store, wake.clone(), {
            let calls = Arc::clone(&calls);
            move |port, bypass, enable| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push((port, bypass, enable));
                    Ok::<(), String>(())
                }
            }
        }));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(calls.lock().unwrap().len(), 1, "starts with one apply");

        tokio::time::advance(std::time::Duration::from_secs(2)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(calls.lock().unwrap().len(), 2, "ticks after the interval");

        store
            .patch_verge(&IVerge {
                enable_proxy_guard: Some(false),
                ..Default::default()
            })
            .await
            .expect("guard off");
        wake.notify_one();
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let after_off = calls.lock().unwrap().len();
        tokio::time::advance(std::time::Duration::from_secs(20)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(calls.lock().unwrap().len(), after_off, "off stops rewrites");
        handle.abort();
    }

    struct EnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl EnvGuard {
        fn set(values: &[(&'static str, &str)]) -> Self {
            let names: Vec<&'static str> = values.iter().map(|(name, _)| *name).collect();
            let saved = names
                .into_iter()
                .map(|name| (name, std::env::var_os(name)))
                .collect();
            for (name, value) in values {
                unsafe { std::env::set_var(name, value) };
            }
            Self { saved }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (name, value) in &self.saved {
                unsafe {
                    match value {
                        Some(value) => std::env::set_var(name, value),
                        None => std::env::remove_var(name),
                    }
                }
            }
        }
    }

    fn gsettings_available() -> bool {
        std::process::Command::new("gsettings")
            .arg("--version")
            .output()
            .is_ok()
    }

    #[tokio::test]
    async fn the_real_sysproxy_set_and_get_round_trip_in_an_isolated_gsettings_store() {
        if !gsettings_available() {
            eprintln!("gsettings is not installed; skipping the isolated system proxy round trip");
            return;
        }
        let _env_lock = crate::env_lock();
        let settings = tempfile::tempdir().expect("a temporary gsettings directory");
        let settings_home = settings.path().to_string_lossy().into_owned();
        let _env = EnvGuard::set(&[
            ("GSETTINGS_BACKEND", "keyfile"),
            ("XDG_CONFIG_HOME", settings_home.as_str()),
            ("XDG_CURRENT_DESKTOP", ""),
        ]);

        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        super::set_enabled_using(&store, true, |port, bypass, enable| async move {
            super::apply_os(port, bypass, enable).await
        })
        .await
        .expect("the system proxy is written");

        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the same gsettings store");
        assert!(read.enable, "the proxy switch reads back on: {read:?}");
        assert_eq!(read.host, "127.0.0.1");
        assert_eq!(read.port, 7897);
        assert_eq!(read.bypass, DEFAULT_BYPASS);
        assert_eq!(read_verge(&store).enable_system_proxy, Some(true));

        super::set_enabled_using(&store, false, |port, bypass, enable| async move {
            super::apply_os(port, bypass, enable).await
        })
        .await
        .expect("the system proxy is cleared");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the same gsettings store");
        assert!(!read.enable, "the proxy switch reads back off: {read:?}");
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));

        // The isolated store is a real gsettings keyfile, not a test double.
        let keyfile = settings.path().join("glib-2.0/settings/keyfile");
        let text = std::fs::read_to_string(&keyfile).expect("gsettings wrote its keyfile");
        assert!(
            text.contains("'manual'") || text.contains("'none'"),
            "{text}"
        );
    }

    /// Run explicitly under an isolated D-Bus session and `HOME`:
    /// `dbus-run-session -- env HOME=$tmp XDG_CONFIG_HOME=$tmp/config PATH=/usr/bin:... cargo test ... -- --ignored`
    #[tokio::test]
    #[ignore = "writes the live gsettings/dconf session; run only inside dbus-run-session with a private HOME"]
    async fn the_live_dconf_session_round_trip_reads_back_through_sysproxy() {
        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        super::set_enabled_using(&store, true, |port, bypass, enable| async move {
            super::apply_os(port, bypass, enable).await
        })
        .await
        .expect("the system proxy is written to the live session");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the live session back");
        eprintln!("live sysproxy readback after enable: {read:?}");
        assert!(read.enable, "the live session reads the proxy on: {read:?}");
        assert_eq!(read.host, "127.0.0.1");
        assert_eq!(read.port, 7897);
        assert_eq!(read.bypass, DEFAULT_BYPASS);
        assert_eq!(read_verge(&store).enable_system_proxy, Some(true));

        super::set_enabled_using(&store, false, |port, bypass, enable| async move {
            super::apply_os(port, bypass, enable).await
        })
        .await
        .expect("the system proxy is cleared from the live session");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the live session back");
        eprintln!("live sysproxy readback after disable: {read:?}");
        assert!(
            !read.enable,
            "the live session reads the proxy off: {read:?}"
        );
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));
    }
}
