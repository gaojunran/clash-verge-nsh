//! Service-side core process management: execution guard, process group,
//! readiness probe, output capture and log ring.
//!
//! The upstream manager is larger (watchdog and desired-state restoration);
//! batch 1 does not restore cores after a service restart (D5) and keeps the
//! security-critical parts: the system-wide `CoreExecutionGuard` is acquired
//! before spawning and released only after the OS confirms the process exited,
//! the child runs in its own session/process group, and stopping sends SIGTERM
//! to the group then SIGKILL after a grace period.

use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Write as _,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use clash_verge_service_ipc::execution::CoreExecutionGuard;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    process::{Child, Command},
    task::JoinHandle,
};

use super::auth::AuthenticatedOwner;
use super::paths::ServicePaths;

pub const CORE_IPC_READY_TIMEOUT: Duration = Duration::from_secs(15);
const CORE_IPC_POLL_INTERVAL: Duration = Duration::from_millis(100);
pub const CORE_TERM_GRACE: Duration = Duration::from_secs(3);
const CORE_KILL_WAIT: Duration = Duration::from_secs(5);
const LOG_RING_CAPACITY: usize = 1000;
const MAX_SNAPSHOT_BYTES: usize = 4 * 1024 * 1024;
const MAX_LOG_LINE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct RunningCore {
    pub pid: u32,
    pub started_at: u64,
    /// The installer-approved executable the service spawned.
    pub core_path: PathBuf,
    pub config_dir: PathBuf,
    pub config_path: PathBuf,
    pub core_ipc_path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct CoreSnapshot {
    pub core_pid: Option<u32>,
    pub core_started_at: Option<u64>,
    pub last_core_exit_reason: Option<String>,
    pub restart_count: u32,
}

fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

#[cfg(unix)]
fn ensure_runtime_dir(path: &Path, expected_uid: u32, mode: u32) -> Result<(), String> {
    if let Err(error) = std::fs::create_dir(path)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("failed to create {}: {error}", path.display()));
    }
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("{} is not a real directory", path.display()));
    }
    use std::os::unix::fs::MetadataExt as _;
    if metadata.uid() != expected_uid {
        return Err(format!(
            "{} is owned by uid {}, expected {expected_uid}",
            path.display(),
            metadata.uid()
        ));
    }
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|error| format!("failed to secure {}: {error}", path.display()))?;
    Ok(())
}

#[cfg(windows)]
fn ensure_runtime_dir(path: &Path, _expected_uid: u32, _mode: u32) -> Result<(), String> {
    super::windows::ensure_private_directory(path)
}

#[cfg(unix)]
async fn probe_core(ipc_path: &Path) -> bool {
    let Ok(Ok(mut stream)) = tokio::time::timeout(
        Duration::from_millis(500),
        tokio::net::UnixStream::connect(ipc_path),
    )
    .await
    else {
        return false;
    };
    let request = b"GET /version HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request).await.is_err() {
        return false;
    }
    let mut buffer = Vec::new();
    let _ = tokio::time::timeout(
        Duration::from_millis(500),
        stream.read_to_end(&mut buffer),
    )
    .await;
    let text = String::from_utf8_lossy(&buffer);
    text.starts_with("HTTP/1.1 200") && text.contains("\"version\"")
}

#[cfg(windows)]
async fn probe_core(ipc_path: &Path) -> bool {
    use tokio::net::windows::named_pipe::ClientOptions;
    let Ok(mut stream) = tokio::time::timeout(Duration::from_millis(500), async {
        loop {
            match ClientOptions::new().open(ipc_path) {
                Ok(stream) => return Ok::<_, std::io::Error>(stream),
                Err(error)
                    if error.kind() == std::io::ErrorKind::NotFound
                        || error.raw_os_error() == Some(231) =>
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Err(error) => return Err(error),
            }
        }
    })
    .await
    else {
        return false;
    };
    let Ok(mut stream) = stream else {
        return false;
    };
    let request = b"GET /version HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request).await.is_err() {
        return false;
    }
    let mut buffer = Vec::new();
    let _ = tokio::time::timeout(
        Duration::from_millis(500),
        stream.read_to_end(&mut buffer),
    )
    .await;
    let text = String::from_utf8_lossy(&buffer);
    text.starts_with("HTTP/1.1 200") && text.contains("\"version\"")
}

/// SIGTERM the child's process group, wait `grace`, then SIGKILL the group.
#[cfg(unix)]
async fn terminate_child(
    child: &mut Child,
    pid: u32,
    grace: Duration,
) -> Result<std::process::ExitStatus, String> {
    let pid_i32 = i32::try_from(pid).map_err(|_| format!("invalid core pid {pid}"))?;
    if !grace.is_zero() {
        unsafe {
            libc::kill(-pid_i32, libc::SIGTERM);
        }
        if let Ok(result) = tokio::time::timeout(grace, child.wait()).await {
            return result.map_err(|error| format!("failed to wait for core {pid}: {error}"));
        }
    }
    unsafe {
        libc::kill(-pid_i32, libc::SIGKILL);
    }
    match tokio::time::timeout(CORE_KILL_WAIT, child.wait()).await {
        Ok(result) => result.map_err(|error| format!("failed to wait for core {pid}: {error}")),
        Err(_) => Err(format!(
            "core {pid} did not exit within {CORE_KILL_WAIT:?} of SIGKILL"
        )),
    }
}

#[cfg(windows)]
async fn terminate_child(
    child: &mut Child,
    pid: u32,
    _grace: Duration,
) -> Result<std::process::ExitStatus, String> {
    let _ = child.start_kill();
    match tokio::time::timeout(CORE_KILL_WAIT, child.wait()).await {
        Ok(result) => result.map_err(|error| format!("failed to wait for core {pid}: {error}")),
        Err(_) => Err(format!(
            "core {pid} did not exit within {CORE_KILL_WAIT:?} of termination"
        )),
    }
}

fn remove_ipc_endpoint(path: &Path) {
    #[cfg(unix)]
    let _ = std::fs::remove_file(path);
    #[cfg(windows)]
    let _ = path;
}

pub struct CoreManager {
    paths: ServicePaths,
    child: Option<Child>,
    running: Option<RunningCore>,
    guard: Option<CoreExecutionGuard>,
    readers: Vec<JoinHandle<()>>,
    ring: Arc<StdMutex<VecDeque<String>>>,
    last_exit_reason: Option<String>,
    restart_count: u32,
}

impl CoreManager {
    pub fn new(paths: ServicePaths) -> Self {
        Self {
            paths,
            child: None,
            running: None,
            guard: None,
            readers: Vec::new(),
            ring: Arc::new(StdMutex::new(VecDeque::with_capacity(LOG_RING_CAPACITY))),
            last_exit_reason: None,
            restart_count: 0,
        }
    }

    #[cfg(unix)]
    fn expected_uid(&self) -> u32 {
        self.paths
            .trusted_owner_uid
            .unwrap_or(unsafe { libc::geteuid() })
    }
    #[cfg(windows)]
    fn expected_uid(&self) -> u32 {
        0
    }

    fn clear_ring(&self) {
        if let Ok(mut ring) = self.ring.lock() {
            ring.clear();
        }
    }

    fn ring_lines(&self) -> Vec<String> {
        self.ring
            .lock()
            .map(|ring| ring.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn cleanup_after_exit(&mut self, reason: String) {
        self.last_exit_reason = Some(reason);
        for reader in self.readers.drain(..) {
            reader.abort();
        }
        if let Some(running) = self.running.take() {
            remove_ipc_endpoint(&running.core_ipc_path);
        }
        self.child.take();
        // Release the execution guard only after the process is confirmed gone.
        self.guard.take();
        self.restart_count = self.restart_count.wrapping_add(1);
    }

    /// Polls the child handle; a core that exited on its own is cleaned up and
    /// releases the execution guard.
    pub fn refresh_exited(&mut self) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if let Ok(Some(status)) = child.try_wait() {
            self.cleanup_after_exit(format!("core exited with {status}"));
        }
    }

    pub fn snapshot(&mut self) -> CoreSnapshot {
        self.refresh_exited();
        CoreSnapshot {
            core_pid: self.running.as_ref().map(|core| core.pid),
            core_started_at: self.running.as_ref().map(|core| core.started_at),
            last_core_exit_reason: self.last_exit_reason.clone(),
            restart_count: self.restart_count,
        }
    }

    pub fn is_running(&mut self) -> bool {
        self.refresh_exited();
        self.running.is_some()
    }

    pub fn running_core(&mut self) -> Option<RunningCore> {
        self.refresh_exited();
        self.running.clone()
    }

    /// Records a failure that happened outside a spawn attempt (for example a
    /// desired-state restore that rejected its persisted core or config).
    pub fn record_failure(&mut self, reason: String) {
        self.refresh_exited();
        self.last_exit_reason = Some(reason);
    }

    pub fn logs(&mut self) -> Vec<String> {
        self.refresh_exited();
        self.ring_lines()
    }

    pub fn ring_lines_snapshot(&self) -> Vec<String> {
        self.ring_lines()
    }

    #[cfg(unix)]
    fn owner_ipc_dirs(&self, owner: &AuthenticatedOwner) -> Result<PathBuf, String> {
        let expected = self.expected_uid();
        ensure_runtime_dir(&self.paths.runtime_dir, expected, 0o755)?;
        let users = self.paths.runtime_dir.join("users");
        ensure_runtime_dir(&users, expected, 0o755)?;
        let owner_dir = users.join(&owner.key);
        let owner_uid = match owner.identity {
            clash_verge_service_ipc::OwnerIdentity::Unix { uid, .. } => uid,
            _ => return Err("owner IPC directory requires a Unix owner".into()),
        };
        if let Err(error) = std::fs::create_dir(&owner_dir)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(format!("failed to create {}: {error}", owner_dir.display()));
        }
        let metadata = std::fs::symlink_metadata(&owner_dir)
            .map_err(|error| format!("failed to inspect {}: {error}", owner_dir.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!("{} is not a real directory", owner_dir.display()));
        }
        use std::os::unix::fs::MetadataExt as _;
        if metadata.uid() != expected && metadata.uid() != owner_uid {
            return Err(format!(
                "{} is owned by uid {}, expected {expected} or {owner_uid}",
                owner_dir.display(),
                metadata.uid()
            ));
        }
        // Take the directory back to root while the core starts; it is granted
        // to the owner only once the socket exists (upstream `prepare_core_ipc_socket`).
        use std::os::fd::AsRawFd as _;
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        let fd = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&owner_dir)
            .map_err(|error| format!("failed to open {}: {error}", owner_dir.display()))?;
        if unsafe { libc::geteuid() } == 0
            && unsafe { libc::fchown(fd.as_raw_fd(), expected, 0) } != 0
        {
            return Err(format!(
                "failed to take ownership of {}: {}",
                owner_dir.display(),
                std::io::Error::last_os_error()
            ));
        }
        if unsafe { libc::fchmod(fd.as_raw_fd(), 0o700) } != 0 {
            return Err(format!(
                "failed to secure {}: {}",
                owner_dir.display(),
                std::io::Error::last_os_error()
            ));
        }
        std::fs::set_permissions(&owner_dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("failed to secure {}: {error}", owner_dir.display()))?;
        Ok(owner_dir)
    }

    /// Hands the core's socket and its directory to the owner so the app can
    /// connect (upstream `secure_core_ipc_socket`): socket 0600 uid/gid, dir 0700 uid/gid.
    #[cfg(unix)]
    fn grant_core_ipc_to_owner(&self, core_ipc_path: &Path, owner: &AuthenticatedOwner) -> Result<(), String> {
        let clash_verge_service_ipc::OwnerIdentity::Unix { uid, gid } = owner.identity else {
            return Err("core IPC socket requires a Unix owner".into());
        };
        use std::os::unix::ffi::OsStrExt as _;
        use std::os::unix::fs::FileTypeExt as _;
        let metadata = std::fs::symlink_metadata(core_ipc_path)
            .map_err(|error| format!("failed to inspect core socket {}: {error}", core_ipc_path.display()))?;
        if !metadata.file_type().is_socket() {
            return Err(format!("core IPC path {} is not a socket", core_ipc_path.display()));
        }
        let socket_c = std::ffi::CString::new(core_ipc_path.as_os_str().as_bytes())
            .map_err(|_| "core IPC socket path contains NUL".to_owned())?;
        let euid = unsafe { libc::geteuid() };
        if euid == 0 && unsafe { libc::lchown(socket_c.as_ptr(), uid, gid) } != 0 {
            return Err(format!(
                "failed to grant core socket {}: {}",
                core_ipc_path.display(),
                std::io::Error::last_os_error()
            ));
        }
        if unsafe { libc::fchmodat(libc::AT_FDCWD, socket_c.as_ptr(), 0o600, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
            return Err(format!(
                "failed to secure core socket {}: {}",
                core_ipc_path.display(),
                std::io::Error::last_os_error()
            ));
        }
        let directory = core_ipc_path
            .parent()
            .ok_or_else(|| "core IPC path has no parent directory".to_owned())?;
        let directory_c = std::ffi::CString::new(directory.as_os_str().as_bytes())
            .map_err(|_| "core IPC directory path contains NUL".to_owned())?;
        let fd = unsafe {
            libc::open(
                directory_c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(format!(
                "failed to open core IPC directory {}: {}",
                directory.display(),
                std::io::Error::last_os_error()
            ));
        }
        let result = (|| -> Result<(), String> {
            if euid == 0 && unsafe { libc::fchown(fd, uid, gid) } != 0 {
                return Err(format!(
                    "failed to grant core IPC directory {}: {}",
                    directory.display(),
                    std::io::Error::last_os_error()
                ));
            }
            if unsafe { libc::fchmod(fd, 0o700) } != 0 {
                return Err(format!(
                    "failed to secure core IPC directory {}: {}",
                    directory.display(),
                    std::io::Error::last_os_error()
                ));
            }
            Ok(())
        })();
        unsafe { libc::close(fd) };
        result
    }

    /// Starts the approved core, waits until it answers `/version` on its
    /// socket and returns the running record. The guard is held for the whole
    /// lifetime of the child.
    pub async fn start(
        &mut self,
        owner: &AuthenticatedOwner,
        approved_core: &Path,
        config_dir: &Path,
        config_path: &Path,
    ) -> Result<RunningCore, String> {
        self.refresh_exited();
        if self.running.is_some() {
            return Err("a core is already running under the service".into());
        }
        #[cfg(unix)]
        let core_ipc_path = {
            let owner_ipc_dir = self.owner_ipc_dirs(owner)?;
            let core_ipc_path = owner_ipc_dir.join("verge-mihomo.sock");
            let _ = std::fs::remove_file(&core_ipc_path);
            core_ipc_path
        };
        #[cfg(windows)]
        let core_ipc_path = {
            ensure_runtime_dir(&self.paths.runtime_dir.join("users"), 0, 0o755)?;
            self.paths.core_ipc_path(&owner.identity)
        };

        let owner_paths = self.paths.for_owner(&owner.identity);
        super::paths::ensure_private_directory_all(&owner_paths.logs_dir())
            .map_err(|error| format!("failed to create owner log directory: {error}"))?;
        let log_path = owner_paths.core_log_path();
        let mut log_options = OpenOptions::new();
        log_options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            log_options.mode(0o600);
        }
        let log_file = log_options
            .open(&log_path)
            .map_err(|error| format!("failed to prepare core log {}: {error}", log_path.display()))?;
        let log_file = Arc::new(StdMutex::new(log_file));
        self.clear_ring();

        let guard = CoreExecutionGuard::acquire()
            .map_err(|error| format!("another Service or Sidecar owns core execution: {error}"))?;

        let mut command = Command::new(approved_core);
        #[cfg(unix)]
        command.arg("-ext-ctl-unix").arg(&core_ipc_path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            let clash_verge_service_ipc::OwnerIdentity::Windows { sid } = &owner.identity else {
                drop(guard);
                return Err("Windows core requires a Windows owner identity".into());
            };
            command
                .arg("-ext-ctl-pipe")
                .arg(&core_ipc_path)
                .env("LISTEN_NAMEDPIPE_SDDL", super::windows::owner_pipe_sddl(sid.as_str()))
                .creation_flags(0x0800_0000);
        }
        command
            .arg("-d")
            .arg(config_dir)
            .arg("-f")
            .arg(config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own session/process group so stopping kills the whole tree (a TUN
        // core's helpers included) and a private umask for files it creates.
        #[cfg(unix)]
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                libc::umask(0o077);
                Ok(())
            });
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                drop(guard);
                return Err(format!(
                    "failed to start core {}: {error}",
                    approved_core.display()
                ));
            }
        };
        let Some(pid) = child.id() else {
            let _ = child.start_kill();
            drop(guard);
            return Err("the spawned core did not expose a process id".into());
        };

        let ring = Arc::clone(&self.ring);
        let mut readers = Vec::new();
        for pipe in [
            child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
            child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let ring = Arc::clone(&ring);
            let log_file = Arc::clone(&log_file);
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(pipe).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let line = if line.len() > MAX_LOG_LINE_BYTES {
                        line[..MAX_LOG_LINE_BYTES].to_owned()
                    } else {
                        line
                    };
                    if let Ok(mut ring) = ring.lock() {
                        if ring.len() >= LOG_RING_CAPACITY {
                            ring.pop_front();
                        }
                        ring.push_back(line.clone());
                    }
                    if let Ok(mut file) = log_file.lock() {
                        let _ = writeln!(file, "{line}");
                    }
                }
            }));
        }

        let deadline = Instant::now() + CORE_IPC_READY_TIMEOUT;
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                for reader in readers.drain(..) {
                    reader.abort();
                }
                remove_ipc_endpoint(&core_ipc_path);
                drop(guard);
                return Err(format!(
                    "core exited before its IPC endpoint became ready: {status}"
                ));
            }
            if probe_core(&core_ipc_path).await {
                break;
            }
            if Instant::now() >= deadline {
                let _ = terminate_child(&mut child, pid, Duration::from_millis(200)).await;
                for reader in readers.drain(..) {
                    reader.abort();
                }
                remove_ipc_endpoint(&core_ipc_path);
                drop(guard);
                return Err(format!(
                    "core did not answer on {:?} within {:?}",
                    core_ipc_path, CORE_IPC_READY_TIMEOUT
                ));
            }
            tokio::time::sleep(CORE_IPC_POLL_INTERVAL).await;
        }

        #[cfg(unix)]
        let grant_result = self.grant_core_ipc_to_owner(&core_ipc_path, owner);
        #[cfg(windows)]
        let grant_result = match &owner.identity {
            clash_verge_service_ipc::OwnerIdentity::Windows { sid } => {
                super::windows::secure_core_pipe(&core_ipc_path, sid.as_str(), pid).await
            }
            _ => Err("Windows core requires a Windows owner identity".to_owned()),
        };
        if let Err(error) = grant_result {
            let _ = terminate_child(&mut child, pid, Duration::from_millis(200)).await;
            for reader in readers.drain(..) {
                reader.abort();
            }
            remove_ipc_endpoint(&core_ipc_path);
            drop(guard);
            return Err(error);
        }
        let started_at = unix_timestamp_secs();
        let running = RunningCore {
            pid,
            started_at,
            core_path: approved_core.to_path_buf(),
            config_dir: config_dir.to_path_buf(),
            config_path: config_path.to_path_buf(),
            core_ipc_path,
        };
        self.child = Some(child);
        self.running = Some(running.clone());
        self.guard = Some(guard);
        self.readers = readers;
        self.last_exit_reason = None;
        Ok(running)
    }

    /// Stops the core and waits for the OS to reap it before releasing the guard.
    pub async fn stop(&mut self) -> Result<(), String> {
        self.refresh_exited();
        let Some(running) = self.running.clone() else {
            self.guard.take();
            return Ok(());
        };
        let Some(child) = self.child.as_mut() else {
            return Ok(());
        };
        let result = terminate_child(child, running.pid, CORE_TERM_GRACE).await;
        match result {
            Ok(_) => {
                for reader in self.readers.drain(..) {
                    let _ = tokio::time::timeout(Duration::from_secs(1), reader).await;
                }
                remove_ipc_endpoint(&running.core_ipc_path);
                self.child.take();
                self.running.take();
                self.last_exit_reason = Some("core stopped".into());
                // The process is confirmed exited; only now release the system-wide lock.
                self.guard.take();
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Best-effort cleanup on service shutdown.
    pub async fn shutdown(&mut self) {
        if let Err(error) = self.stop().await {
            eprintln!("service: failed to stop core during shutdown: {error}");
        }
    }
}

impl Drop for CoreManager {
    fn drop(&mut self) {
        for reader in self.readers.drain(..) {
            reader.abort();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
        }
    }
}

/// Reads the last 4 MiB of an owner's core log as hex (upstream log snapshot shape).
pub fn read_log_snapshot(path: &Path) -> std::io::Result<String> {
    use std::io::{Read as _, Seek as _};
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    if length > MAX_SNAPSHOT_BYTES as u64 {
        file.seek(std::io::SeekFrom::Start(length - MAX_SNAPSHOT_BYTES as u64))?;
    }
    let mut content = Vec::new();
    file.take(MAX_SNAPSHOT_BYTES as u64).read_to_end(&mut content)?;
    if length > MAX_SNAPSHOT_BYTES as u64
        && let Some(first_newline) = content.iter().position(|byte| *byte == b'\n')
    {
        content.drain(..=first_newline);
    }
    let mut encoded = String::with_capacity(content.len() * 2);
    for byte in content {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    Ok(encoded)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn terminate_child_escalates_to_sigkill_for_a_stubborn_process() {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("trap '' TERM; while :; do sleep 1; done")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().expect("spawn");
        let pid = child.id().expect("pid");
        // Let sh install its TERM-ignoring disposition before we signal it.
        tokio::time::sleep(Duration::from_millis(150)).await;
        let started = Instant::now();
        let status = terminate_child(&mut child, pid, Duration::from_millis(150))
            .await
            .expect("terminated");
        assert!(!status.success());
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert!(started.elapsed() < Duration::from_secs(4));
        // The killed grandchildren may be reaped a moment after the leader is waited on.
        let mut alive = true;
        for _ in 0..50 {
            if unsafe { libc::kill(-(pid as i32), 0) } != 0 {
                alive = false;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!alive, "process group must be gone after SIGKILL");
    }

    #[tokio::test]
    async fn terminate_child_reaps_a_cooperative_process_with_term() {
        let mut command = Command::new("sleep");
        command
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().expect("spawn");
        let pid = child.id().expect("pid");
        let started = Instant::now();
        let _ = terminate_child(&mut child, pid, CORE_TERM_GRACE)
            .await
            .expect("terminated");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn log_snapshot_returns_the_tail_as_hex() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("core.log");
        std::fs::write(&path, b"first\nsecond\n").unwrap();
        let hex = read_log_snapshot(&path).expect("snapshot");
        assert_eq!(hex, "66697273740a7365636f6e640a");
        assert!(read_log_snapshot(&temp.path().join("missing.log")).is_err());
    }
}
