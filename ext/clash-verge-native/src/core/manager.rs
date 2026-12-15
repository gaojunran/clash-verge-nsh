//! P2-C: the one core process this app runs, and what the shell may ask about it.
//!
//! The states are upstream's (`src-tauri/src/core/manager/mod.rs:57`): `Sidecar` or
//! `NotRunning`, and a start under way is a start that has not answered the readiness
//! probe yet. What differs is who owns the process: `tokio::process` rather than Tauri's
//! sidecar, because NSH has no shell plugin (`docs/p2-runtime.md` §1.4b).

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{process::Child, sync::Notify, task::JoinHandle};

use super::{CoreStatus, apply, binary, guard, ready, spawn};
use super::{download as installer, logs as ring};
use crate::store::{self, dirs::Paths};

/// How long a stop waits for the process to be gone before saying so.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// How often the supervisor asks the OS about its child. `tokio::process` reports an exit
/// only to whoever calls `wait`, and the manager has to keep the handle to kill it, so one
/// process is watched by asking rather than waiting.
const EXIT_POLL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    NotRunning,
    Sidecar,
    Service,
}

/// Which core owner a fresh start should choose (`startup_decision` in upstream
/// `core/manager/lifecycle.rs:39`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum StartupChoice {
    Service,
    Sidecar,
    ReconcileAndSidecar,
    Wait,
}

fn startup_decision(tun_enabled: bool, service_state: &str) -> StartupChoice {
    match service_state {
        "installed" => StartupChoice::Service,
        "notInstalled" if !tun_enabled => StartupChoice::Sidecar,
        _ if tun_enabled => StartupChoice::ReconcileAndSidecar,
        _ => StartupChoice::Wait,
    }
}

/// Startup recovery after the app reconnects to a service whose core is gone:
/// only when TUN is still enabled and the service is installed, and only when
/// no core is known to be running.
fn should_resume_tun(mode: Mode, tun_enabled: bool, service_state: &str) -> bool {
    mode == Mode::NotRunning && tun_enabled && service_state == "installed"
}

/// What the manager knows, plus the handles that end a run: the flag the supervisor
/// watches, the notification it sends once the process is gone, and the task that frees
/// the system-wide lock at that moment.
struct Status {
    mode: Mode,
    pid: u32,
    since: u64,
    version: String,
    last_error: String,
    /// The right to run a core, held from the first line of a start until the OS says the
    /// process exited.
    release: Option<JoinHandle<()>>,
    stop: Option<Arc<AtomicBool>>,
    exited: Option<Arc<Notify>>,
    logs_task: Option<JoinHandle<()>>,
    status_task: Option<JoinHandle<()>>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            mode: Mode::NotRunning,
            pid: 0,
            since: 0,
            version: String::new(),
            last_error: String::new(),
            release: None,
            stop: None,
            exited: None,
            logs_task: None,
            status_task: None,
        }
    }
}

impl Status {
    fn report(&self) -> CoreStatus {
        CoreStatus {
            mode: match self.mode {
                Mode::Sidecar => "sidecar".into(),
                Mode::Service => "service".into(),
                Mode::NotRunning => "notRunning".into(),
            },
            pid: self.pid,
            since: self.since,
            version: self.version.clone(),
            last_error: self.last_error.clone(),
        }
    }

    /// The core is gone: the state says so, and nothing left refers to its process.
    fn stopped(&mut self) {
        self.mode = Mode::NotRunning;
        self.pid = 0;
        self.since = 0;
        self.stop = None;
        self.exited = None;
        if let Some(task) = self.logs_task.take() {
            task.abort();
        }
        if let Some(task) = self.status_task.take() {
            task.abort();
        }
    }
}

pub struct CoreManager {
    paths: Paths,
    /// A binary named outright, which is what a test does; production resolves the one
    /// `verge.yaml` names (`binary::resolve`).
    fixed_core: Option<PathBuf>,
    /// Whether a start consults the privileged service; tests that run a temp
    /// home with `with_core` stay on the sidecar path.
    service_enabled: bool,
    status: Arc<Mutex<Status>>,
    /// Serializes start, stop and restart: two of them at once would fight for the lock
    /// and for the process.
    lifecycle: tokio::sync::Mutex<()>,
}

static CORE: OnceLock<CoreManager> = OnceLock::new();

/// The process's manager: the app's own home, the core `verge.yaml` names.
fn global() -> &'static CoreManager {
    CORE.get_or_init(|| CoreManager::new(store::paths()))
}

impl CoreManager {
    fn new(paths: Paths) -> Self {
        Self {
            paths,
            fixed_core: None,
            service_enabled: true,
            status: Arc::new(Mutex::new(Status::default())),
            lifecycle: tokio::sync::Mutex::new(()),
        }
    }

    /// A manager that runs the core at `binary`, for a test that must not depend on which
    /// cores this machine has. It still takes the system-wide lock, so tests serialize.
    #[cfg(test)]
    fn with_core(paths: Paths, binary: PathBuf) -> Self {
        Self {
            fixed_core: Some(binary),
            service_enabled: false,
            ..Self::new(paths)
        }
    }

    fn status(&self) -> MutexGuard<'_, Status> {
        self.status
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// What the shell shows (`coreStatus()`): memory only, so a frame never waits.
    pub fn report(&self) -> CoreStatus {
        self.status().report()
    }

    /// Starts the core and resolves once it answers on its socket.
    pub async fn start(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        self.start_locked().await
    }

    /// Stops the core and resolves once it is gone and the lock is free.
    pub async fn stop(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_locked().await
    }

    pub async fn restart(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_locked().await?;
        self.start_locked().await
    }

    /// Hands the running core a new config: `PUT /configs?force=true` first, and only when
    /// that fails a restart, which costs the user every connection it held
    /// (`src-tauri/src/core/manager/config.rs:444`). In service mode the bundle is
    /// staged through the service and the core reloads the staged config path.
    pub async fn reload(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        let mode = self.status().mode;
        match mode {
            Mode::NotRunning => return Err("the core is not running".into()),
            Mode::Sidecar => {
                let client = ready::client(&self.paths.core_ipc())?;
                match apply::reload(&client, &self.config()).await {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        eprintln!("core: the hot reload failed ({error}); restarting instead");
                        self.stop_locked().await?;
                        self.start_locked().await
                    }
                }
            }
            Mode::Service => {
                let binary = self.binary()?;
                match crate::service::native::reload_core_in(&self.paths.home, &binary).await {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        eprintln!(
                            "core: the service hot reload failed ({error}); restarting instead"
                        );
                        self.stop_locked().await?;
                        self.start_locked().await
                    }
                }
            }
        }
    }

    /// Explicit sidecar/service starts used by the TUN switch transaction to
    /// restore a precise previous mode instead of re-deciding it.
    pub(crate) async fn start_as_sidecar(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        let mode = self.status().mode;
        match mode {
            Mode::Sidecar => Ok(()),
            Mode::NotRunning => self.start_sidecar_locked().await,
            Mode::Service => Err("the core is running under the service".into()),
        }
    }

    pub(crate) async fn start_as_service(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        let mode = self.status().mode;
        match mode {
            Mode::Service => Ok(()),
            Mode::NotRunning => self.start_service_locked().await,
            Mode::Sidecar => Err("the core is running as a sidecar".into()),
        }
    }

    /// Restores the service core when the app starts with TUN enabled but the
    /// kernel is not running (the service's desired state may still arm it).
    pub async fn resume_tun(&self) -> Result<(), String> {
        if !self.service_enabled {
            return Ok(());
        }
        let _lifecycle = self.lifecycle.lock().await;
        let tun_enabled = crate::store::config()
            .verge_snapshot()
            .enable_tun_mode
            .unwrap_or(false);
        if !tun_enabled {
            return Ok(());
        }
        let service = crate::service::service_status().await;
        if !should_resume_tun(self.status().mode, tun_enabled, &service.state) {
            return Ok(());
        }
        self.start_locked().await
    }

    /// [`Self::start`] with the lifecycle lock already held.
    async fn start_locked(&self) -> Result<(), String> {
        let mode = self.status().mode;
        if mode != Mode::NotRunning {
            return Ok(());
        }

        if !self.service_enabled {
            return self.start_sidecar_locked().await;
        }

        let tun_enabled = crate::store::config()
            .verge_snapshot()
            .enable_tun_mode
            .unwrap_or(false);
        let service = crate::service::service_status().await;
        let notice = match startup_decision(tun_enabled, &service.state) {
            StartupChoice::Service => {
                return self.start_service_locked().await;
            }
            StartupChoice::Sidecar => None,
            StartupChoice::Wait => {
                let detail = if service.detail.is_empty() {
                    String::new()
                } else {
                    format!(": {}", service.detail)
                };
                return Err(self.fail(format!(
                    "the privileged service needs to be reinstalled before the core can start{detail}"
                )));
            }
            StartupChoice::ReconcileAndSidecar => {
                let reason = match service.state.as_str() {
                    "notInstalled" => "the privileged service is not installed".to_owned(),
                    _ if service.detail.is_empty() => {
                        "the privileged service needs to be reinstalled".to_owned()
                    }
                    _ => format!("the privileged service is unavailable: {}", service.detail),
                };
                crate::store::reconcile_tun_unavailable()
                    .await
                    .map_err(|error| {
                        self.fail(format!(
                            "could not disable TUN mode while the service is unavailable: {error}"
                        ))
                    })?;
                Some(format!("TUN mode was disabled because {reason}"))
            }
        };
        self.start_sidecar_locked().await?;
        if let Some(notice) = notice {
            self.status().last_error = notice;
        }
        Ok(())
    }

    /// Starts a core as the user's own child process (the sidecar mode).
    async fn start_sidecar_locked(&self) -> Result<(), String> {
        let config = self.config();
        if !config.is_file() {
            return Err(self.fail(format!("the core has no config file: {}", config.display())));
        }

        // Everything that can be wrong without a process is answered before the lock is
        // taken: a start that fails here has nothing to give back.
        let binary = self.binary().map_err(|error| self.fail(error))?;
        let client = ready::client(&self.paths.core_ipc()).map_err(|error| self.fail(error))?;

        // The lock is the first thing a start takes (`§1.4` table b), because it is what
        // keeps this app, the Tauri one and an installed service from running two cores. It
        // passes to `release_after_exit` as soon as there is a process to outlive, so every
        // way out of this function gives it back.
        let guard = guard::reserve().await.map_err(|error| self.fail(error))?;
        // A socket left behind by a killed core is a file the probe would connect to
        // without anyone listening.
        let _ = std::fs::remove_file(self.paths.core_ipc());
        ring::prepare(&self.paths).map_err(|error| self.fail(error))?;
        // Which file the core is about to read is a fallback decision (`Self::config`), and
        // it is worth being able to see in the host's stderr when a start misbehaves.
        eprintln!("core: reading {}", config.display());
        let (child, pid) = spawn::spawn(&binary, &self.paths, &config)
            .await
            .map_err(|error| self.fail(error))?;

        let stop = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(Notify::new());
        let (terminated, receiver) = tokio::sync::oneshot::channel();
        let release = guard::release_after_exit(guard, pid, receiver);
        {
            let mut status = self.status();
            status.release = Some(release);
            status.stop = Some(Arc::clone(&stop));
            status.exited = Some(Arc::clone(&exited));
            status.pid = pid;
            status.since = now();
            supervise(
                child,
                pid,
                Arc::clone(&stop),
                Arc::clone(&exited),
                terminated,
                Arc::clone(&self.status),
            );
        }

        let version = match ready::wait(&client).await {
            Ok(version) => version,
            Err(error) => {
                // The lock outlives the process by design, so a failed start has to stop
                // what it spawned and wait for exactly that (`§2 P2-C` 4).
                stop.store(true, Ordering::SeqCst);
                let _ = tokio::time::timeout(STOP_TIMEOUT, exited.notified()).await;
                if let Some(release) = self.status().release.take() {
                    let _ = tokio::time::timeout(STOP_TIMEOUT, release).await;
                }
                return Err(self.fail(error));
            }
        };

        let mut status = self.status();
        status.mode = Mode::Sidecar;
        status.version = version;
        status.last_error.clear();
        Ok(())
    }

    /// Starts the core under the privileged service (root) and wires the log
    /// and status pollers that stand in for a child process handle.
    async fn start_service_locked(&self) -> Result<(), String> {
        let config = self.config();
        if !config.is_file() {
            return Err(self.fail(format!("the core has no config file: {}", config.display())));
        }
        let binary = self.binary().map_err(|error| self.fail(error))?;
        ring::prepare(&self.paths).map_err(|error| self.fail(error))?;
        let info = crate::service::native::core_start_in(&self.paths.home, &binary)
            .await
            .map_err(|error| self.fail(error))?;
        let mut status = self.status();
        status.mode = Mode::Service;
        status.pid = info.pid;
        status.since = info.since;
        status.version = info.version;
        status.last_error.clear();
        status.release = None;
        status.stop = None;
        status.exited = None;
        status.logs_task = Some(spawn_service_logs());
        status.status_task = info
            .pid
            .gt(&0)
            .then(|| spawn_service_status_poll(Arc::clone(&self.status), info.pid));
        Ok(())
    }

    /// [`Self::stop`] with the lifecycle lock already held.
    async fn stop_locked(&self) -> Result<(), String> {
        let mode = self.status().mode;
        if mode == Mode::Service {
            let mut status = self.status();
            if let Some(task) = status.logs_task.take() {
                task.abort();
            }
            if let Some(task) = status.status_task.take() {
                task.abort();
            }
            drop(status);
            crate::service::native::core_stop_via_service().await?;
            let mut status = self.status();
            status.stopped();
            status.last_error.clear();
            return Ok(());
        }
        let (stop, exited) = {
            let status = self.status();
            (status.stop.clone(), status.exited.clone())
        };
        if let Some(stop) = &stop {
            stop.store(true, Ordering::SeqCst);
        }
        if let Some(exited) = &exited
            && tokio::time::timeout(STOP_TIMEOUT, exited.notified())
                .await
                .is_err()
        {
            // The process is still there: leave the state as it is, so the shell still
            // shows a running core and a later stop or restart can try again.
            return Err(format!(
                "the core did not exit within {} seconds",
                STOP_TIMEOUT.as_secs()
            ));
        }
        // Once the process is gone the lock is freed by its release task; waiting here is
        // what makes `stop()` mean "the machine no longer runs this core".
        if let Some(release) = self.status().release.take() {
            let _ = tokio::time::timeout(STOP_TIMEOUT, release).await;
        }

        let mut status = self.status();
        status.stopped();
        if stop.is_some() {
            status.last_error.clear();
        }
        Ok(())
    }

    fn binary(&self) -> Result<PathBuf, String> {
        match &self.fixed_core {
            Some(binary) => Ok(binary.clone()),
            None => binary::resolve(&self.paths, &store::core_name()),
        }
    }

    /// The file the core reads: P2-B's rendered `clash-verge.yaml`, or — until the
    /// renderer exists — `config.yaml`, which is a complete mihomo config on its own
    /// (`store::clash.rs`). Upstream always has the rendered one; this app does not yet.
    fn config(&self) -> PathBuf {
        match self.paths.runtime_config.is_file() {
            true => self.paths.runtime_config.clone(),
            false => self.paths.clash(),
        }
    }

    fn fail(&self, error: String) -> String {
        let mut status = self.status();
        status.stopped();
        status.last_error = error.clone();
        error
    }
}

/// Watches the process to its end: an explicit stop, a crash, or anything else. Every exit
/// tells the readiness waiter, frees the lock, and leaves the state saying what happened.
fn supervise(
    mut child: Child,
    pid: u32,
    stop: Arc<AtomicBool>,
    exited: Arc<Notify>,
    terminated: tokio::sync::oneshot::Sender<()>,
    status: Arc<Mutex<Status>>,
) {
    tokio::spawn(async move {
        let code = loop {
            if stop.load(Ordering::SeqCst) {
                let _ = child.start_kill();
            }
            match child.try_wait() {
                Ok(Some(exit)) => break Some(exit),
                Ok(None) => tokio::time::sleep(EXIT_POLL).await,
                // The OS refuses to answer for this process: kill it and stop pretending
                // it can be supervised.
                Err(error) => {
                    eprintln!("core: cannot observe PID {pid}: {error}");
                    let _ = child.start_kill();
                    break None;
                }
            }
        };

        let _ = terminated.send(());
        exited.notify_one();

        let mut status = status.lock().unwrap_or_else(|poison| poison.into_inner());
        // A newer core may own the state by now; only the run that started this watcher
        // may end it.
        if status.pid == pid {
            status.stopped();
            if !stop.load(Ordering::SeqCst) {
                let sentence = match code {
                    Some(exit) => format!("the core exited ({exit})"),
                    None => String::from("the core stopped unexpectedly"),
                };
                status.last_error = sentence;
            }
        }
    });
}

fn spawn_service_logs() -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_line: Option<String> = None;
        loop {
            match crate::service::native::service_logs().await {
                Ok(lines) => {
                    let start = match &last_line {
                        None => 0,
                        Some(last) => lines
                            .iter()
                            .rposition(|line| line == last)
                            .map_or(0, |index| index + 1),
                    };
                    for line in lines.iter().skip(start) {
                        ring::append(line.clone());
                    }
                    last_line = lines.last().cloned();
                }
                Err(_) => {}
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    })
}

fn spawn_service_status_poll(status: Arc<Mutex<Status>>, expected_pid: u32) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            match crate::service::native::service_snapshot().await {
                Ok((active, _, _)) => {
                    if !active {
                        let mut state = status.lock().unwrap_or_else(|poison| poison.into_inner());
                        if state.mode == Mode::Service && state.pid == expected_pid {
                            state.mode = Mode::NotRunning;
                            state.pid = 0;
                            state.since = 0;
                            if let Some(task) = state.logs_task.take() {
                                task.abort();
                            }
                            state.status_task.take();
                            state.last_error = "the core stopped under the service".into();
                        }
                        break;
                    }
                }
                Err(_) => {}
            }
        }
    })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

// The module's surface, on the process's manager.
pub fn status() -> CoreStatus {
    global().report()
}

pub async fn start() -> Result<(), String> {
    global().start().await
}

pub async fn resume_tun() -> Result<(), String> {
    global().resume_tun().await
}

pub async fn stop() -> Result<(), String> {
    global().stop().await
}

pub async fn restart() -> Result<(), String> {
    global().restart().await
}

pub async fn reload() -> Result<(), String> {
    global().reload().await
}

pub(crate) async fn start_sidecar_explicit() -> Result<(), String> {
    global().start_as_sidecar().await
}

pub(crate) async fn start_service_explicit() -> Result<(), String> {
    global().start_as_service().await
}

/// The core's API socket in the mode that is running: the app home's socket
/// for a sidecar, the service's per-user socket for a service core.
pub(crate) fn ipc_path() -> PathBuf {
    if global().status().mode == Mode::Service {
        crate::service::native::service_core_ipc_path()
    } else {
        store::paths().core_ipc()
    }
}

/// The structured lines the core wrote, oldest first (`coreLogs()`).
pub fn logs() -> Vec<super::LogEntry> {
    ring::entries()
}

/// Where the app looks for the core: the one it resolves, or where the managed copy would
/// go when there is none yet.
pub fn path() -> String {
    let paths = store::paths();
    let name = store::core_name();
    let resolved = binary::resolve(&paths, &name).unwrap_or_else(|_| paths.core_binary(&name));
    text(&resolved)
}

/// The version the binary on disk reports (`<core> -v`); `status().version` is what the
/// running core answered on its socket.
pub async fn version() -> Result<String, String> {
    let path = binary::resolve(&store::paths(), &store::core_name())?;
    tokio::task::spawn_blocking(move || binary::version(&path))
        .await
        .map_err(|error| format!("the version probe failed: {error}"))?
}

/// Installs the latest release of the core `verge.yaml` names under `<home>/core`, and
/// resolves with the version that landed.
pub async fn download() -> Result<String, String> {
    let name = store::core_name();
    installer::fetch(&store::paths().core, &name).await
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        path::{Path, PathBuf},
        sync::Mutex,
        time::Duration,
    };

    use super::{CoreManager, guard};
    use crate::store::dirs::Paths;

    /// The right to run a core is system-wide, so these tests take turns even when the
    /// test harness runs them on several threads (`docs/p2-runtime.md` §2 P2-C 验收).
    static SYSTEM: Mutex<()> = Mutex::new(());

    fn exclusive() -> std::sync::MutexGuard<'static, ()> {
        SYSTEM.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    /// An app home with the one file a start insists on, and no core in it.
    fn home() -> (tempfile::TempDir, Paths) {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        std::fs::write(&paths.runtime_config, "mixed-port: 0\n").expect("a config file");
        (tmp, paths)
    }

    fn executable(path: &Path, body: &str) {
        std::fs::write(path, body).expect("a script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
                .expect("an executable");
        }
    }

    #[test]
    fn startup_decision_follows_the_service_table_and_reconciles_tun() {
        use super::{StartupChoice, startup_decision};
        assert_eq!(startup_decision(false, "installed"), StartupChoice::Service);
        assert_eq!(startup_decision(true, "installed"), StartupChoice::Service);
        assert_eq!(
            startup_decision(false, "notInstalled"),
            StartupChoice::Sidecar
        );
        assert_eq!(
            startup_decision(true, "notInstalled"),
            StartupChoice::ReconcileAndSidecar
        );
        assert_eq!(
            startup_decision(true, "versionMismatch"),
            StartupChoice::ReconcileAndSidecar
        );
        assert_eq!(
            startup_decision(false, "versionMismatch"),
            StartupChoice::Wait
        );
    }

    #[test]
    fn startup_recovers_tun_only_when_the_core_is_down_and_the_service_is_installed() {
        use super::{Mode, should_resume_tun};
        assert!(should_resume_tun(Mode::NotRunning, true, "installed"));
        assert!(!should_resume_tun(Mode::Service, true, "installed"));
        assert!(!should_resume_tun(Mode::Sidecar, true, "installed"));
        assert!(!should_resume_tun(Mode::NotRunning, false, "installed"));
        assert!(!should_resume_tun(
            Mode::NotRunning,
            true,
            "notInstalled"
        ));
    }

    #[tokio::test]
    async fn a_binary_that_is_not_there_fails_the_start_and_frees_the_lock() {
        let _exclusive = exclusive();
        let (_tmp, paths) = home();
        let missing = paths.home.join("no-such-core");
        let manager = CoreManager::with_core(paths, missing.clone());

        let error = manager
            .start()
            .await
            .expect_err("a start with no binary fails");

        assert!(
            error.contains(&missing.display().to_string()),
            "the message names the file: {error}"
        );
        assert_eq!(manager.report().mode, "notRunning");
        assert_eq!(manager.report().last_error, error, "the panel can show why");
        assert!(
            !guard::is_held().expect("the lock is readable"),
            "a failed start must not keep the right to run a core"
        );
    }

    #[tokio::test]
    async fn a_core_that_never_answers_its_socket_is_stopped_and_frees_the_lock() {
        let _exclusive = exclusive();
        let (_tmp, paths) = home();
        let dying = paths.home.join("dying-core");
        executable(&dying, "#!/bin/sh\nexit 1\n");
        let manager = CoreManager::with_core(paths, dying);

        let error = manager
            .start()
            .await
            .expect_err("a core that cannot serve fails");

        assert!(error.contains("did not answer"), "{error}");
        assert_eq!(manager.report().mode, "notRunning");
        assert!(
            !guard::is_held().expect("the lock is readable"),
            "a core that died must not keep the right to run a core"
        );
    }

    /// The real thing, on a release downloaded once into `.tmp/core` (never committed).
    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "starts a real mihomo core; needs the network the first time"]
    async fn a_real_core_holds_the_system_against_a_second_client_until_it_stops() {
        let _exclusive = exclusive();
        let core = real_core().await;
        println!(
            "{} -v → {}",
            core.display(),
            super::binary::version(&core).expect("the core reports a version")
        );

        let (_tmp, paths) = home();
        let manager = CoreManager::with_core(paths.clone(), core);

        // 1. start: the core serves, and the readiness probe read the version it serves.
        manager.start().await.expect("the core starts");
        let running = manager.report();
        println!(
            "start → mode={} pid={} version={:?} last_error={:?}",
            running.mode, running.pid, running.version, running.last_error
        );
        assert_eq!(running.mode, "sidecar");
        assert!(running.pid > 0, "the core has a process");
        assert!(running.since > 0, "the start has a time");
        assert!(
            !running.version.is_empty(),
            "the probe read {:?}",
            running.version
        );

        // 2. the same lock, asked for again: a second core must be refused.
        let second = clash_verge_service_ipc::execution::reserve_sidecar().await;
        println!(
            "second reserve_sidecar → {}",
            match &second {
                Ok(_) => String::from("granted (wrong)"),
                Err(error) => format!("refused: {error}"),
            }
        );
        assert!(
            second.is_err(),
            "a second reservation must be refused while a core runs"
        );

        // 3. any client sees the core on its socket: the command the runbook gives.
        #[cfg(unix)]
        {
            let output = std::process::Command::new("curl")
                .args([
                    "--unix-socket",
                    &paths.core_ipc().display().to_string(),
                    "http://localhost/version",
                ])
                .output()
                .expect("curl runs");
            let body = String::from_utf8_lossy(&output.stdout).into_owned();
            println!(
                "curl --unix-socket <home>/verge-mihomo.sock http://localhost/version → {body}"
            );
            assert!(output.status.success(), "curl failed: {body}");
            assert!(
                body.contains(&running.version),
                "the socket answers what the probe saw: {body}"
            );
        }

        // 4. a new config file goes into the running core without a restart.
        let pid = running.pid;
        std::fs::write(&paths.runtime_config, "mixed-port: 0\nlog-level: debug\n")
            .expect("a new config");
        manager
            .reload()
            .await
            .expect("the core takes the new config");
        println!(
            "reload → pid={} (was {pid}), mode={}",
            manager.report().pid,
            manager.report().mode
        );
        assert_eq!(
            manager.report().pid,
            pid,
            "a config the core accepts keeps its process"
        );

        // 5. stop: the process is gone, the lock is free, and a start works again.
        manager.stop().await.expect("the core stops");
        let stopped = manager.report();
        let held = guard::is_held().expect("the lock is readable");
        let alive = unsafe { libc::kill(pid as i32, 0) } != -1;
        println!(
            "stop → mode={} pid={} is_held={held} process_alive={alive}",
            stopped.mode, stopped.pid
        );
        assert_eq!(stopped.mode, "notRunning");
        assert!(!held, "a stopped core frees the right to run one");
        assert!(!alive, "PID {pid} must be gone");

        tokio::time::sleep(Duration::from_millis(100)).await;
        manager.start().await.expect("a stopped core starts again");
        println!("start again → mode={}", manager.report().mode);
        manager.stop().await.expect("and stops again");
    }

    /// The core to run: `NSH_CLASH_CORE` when set, else the copy this project keeps in
    /// `.tmp/core` (`docs/p2-runtime.md` §2 C0: never committed).
    async fn real_core() -> PathBuf {
        if let Some(named) = std::env::var_os(super::binary::ENV) {
            return PathBuf::from(named);
        }
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/core");
        let cached = directory.join("verge-mihomo");
        if cached.is_file() {
            return cached;
        }
        let version = super::installer::fetch(&directory, "verge-mihomo")
            .await
            .expect("a mihomo release for this platform");
        println!("downloaded mihomo {version} into {}", directory.display());
        cached
    }
}
