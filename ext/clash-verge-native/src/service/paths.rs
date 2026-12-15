//! Unique paths for our service. Every name differs from upstream's
//! `clash-verge-service`, so installing or removing ours can never overwrite or
//! delete an upstream unit, daemon, binary, core or runtime directory
//! (`docs/service.md`).

use std::path::{Path, PathBuf};

use clash_verge_service_ipc::OwnerIdentity;

/// Service slug and binary name.
pub const SERVICE_SLUG: &str = "clash-verge-nsh-service";
/// macOS launchd label (must be unique and distinct from upstream).
pub const MACOS_SERVICE_LABEL: &str = "io.github.clash-verge-rev.clash-verge-nsh-service";
/// macOS launchd plist file name.
pub const MACOS_PLIST_NAME: &str = "io.github.clash-verge-rev.clash-verge-nsh-service.plist";
/// Windows service (SCM) name.
pub const WINDOWS_SERVICE_NAME: &str = "clash_verge_nsh_service";

#[cfg(target_os = "linux")]
/// systemd unit file name.
pub const UNIT_NAME: &str = "clash-verge-nsh-service.service";
#[cfg(not(target_os = "linux"))]
/// Platform registration marker/name.
pub const UNIT_NAME: &str = "service.registered";

#[cfg(target_os = "linux")]
/// systemd unit file installed by `clash-verge-nsh-service install`.
pub const UNIT_PATH: &str = "/etc/systemd/system/clash-verge-nsh-service.service";
#[cfg(target_os = "macos")]
/// LaunchDaemon plist installed by `clash-verge-nsh-service install`.
pub const UNIT_PATH: &str =
    "/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-nsh-service.plist";
#[cfg(windows)]
/// Marker written beside the state root after the SCM service is registered.
pub const UNIT_PATH: &str = r"C:\ProgramData\clash-verge-nsh-service\service.registered";

#[cfg(target_os = "linux")]
/// Persistent root-owned state (0700 root): binaries, approved cores, per-user state.
pub const STATE_DIR: &str = "/var/lib/clash-verge-nsh-service";
#[cfg(target_os = "macos")]
/// Persistent root-owned state (0700 root): binaries, approved cores, per-user state.
pub const STATE_DIR: &str = "/Library/Application Support/clash-verge-nsh-service";
#[cfg(windows)]
/// Persistent admin/service state under ProgramData.
pub const STATE_DIR: &str = r"C:\ProgramData\clash-verge-nsh-service";

#[cfg(target_os = "linux")]
/// systemd `RuntimeDirectory` (0755 root): lock, IPC socket and per-user core sockets.
pub const RUNTIME_DIR: &str = "/run/clash-verge-nsh-service";
#[cfg(target_os = "macos")]
/// Root-owned runtime directory under /var/run (0755): lock, IPC socket and core sockets.
pub const RUNTIME_DIR: &str = "/var/run/clash-verge-nsh-service";
#[cfg(windows)]
/// State runtime directory (named pipes do not need a filesystem socket path).
pub const RUNTIME_DIR: &str = r"C:\ProgramData\clash-verge-nsh-service\run";

#[cfg(target_os = "linux")]
/// IPC socket the app talks to (0666; authentication is peer credentials + token).
pub const SOCKET_PATH: &str = "/run/clash-verge-nsh-service/service.sock";
#[cfg(target_os = "macos")]
/// IPC socket the app talks to (0666; authentication is peer credentials + token).
pub const SOCKET_PATH: &str = "/var/run/clash-verge-nsh-service/service.sock";
#[cfg(windows)]
/// Service IPC named pipe (access controlled by its SDDL and owner token auth).
pub const SOCKET_PATH: &str = r"\\.\pipe\clash-verge-nsh-service";

/// Installer manifest (service version, protocol, digests and approved cores).
pub const MANIFEST_NAME: &str = "install.json";

/// The service's paths, injectable so tests work in a temporary directory.
#[derive(Debug, Clone)]
pub struct ServicePaths {
    pub state_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub socket_path: PathBuf,
    pub unit_path: PathBuf,
    /// The uid every component from an approved core up to `/` must have.
    /// Production is root (`Some(0)`); temporary test roots under `/tmp` cannot
    /// satisfy a root chain, so tests set `None` and exercise the chain check
    /// directly in `runtime::tests`. Windows uses SID/DACL checks instead.
    pub trusted_owner_uid: Option<u32>,
}

impl ServicePaths {
    pub fn production() -> Self {
        Self {
            state_dir: PathBuf::from(STATE_DIR),
            runtime_dir: PathBuf::from(RUNTIME_DIR),
            socket_path: PathBuf::from(SOCKET_PATH),
            unit_path: PathBuf::from(UNIT_PATH),
            trusted_owner_uid: if cfg!(windows) { None } else { Some(0) },
        }
    }

    pub fn with_roots(state_dir: impl Into<PathBuf>, runtime_dir: impl Into<PathBuf>) -> Self {
        let state_dir = state_dir.into();
        let runtime_dir = runtime_dir.into();
        #[cfg(windows)]
        let socket_path = {
            use std::hash::{Hash as _, Hasher as _};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            state_dir.hash(&mut hasher);
            PathBuf::from(format!(
                r"\\.\pipe\clash-verge-nsh-service-test-{:x}",
                hasher.finish()
            ))
        };
        #[cfg(not(windows))]
        let socket_path = runtime_dir.join("service.sock");
        Self {
            socket_path,
            unit_path: state_dir.join(UNIT_NAME),
            state_dir,
            runtime_dir,
            trusted_owner_uid: None,
        }
    }

    pub fn install_dir(&self) -> PathBuf {
        self.state_dir.join("bin")
    }

    pub fn service_binary(&self) -> PathBuf {
        #[cfg(windows)]
        {
            self.install_dir().join(format!("{SERVICE_SLUG}.exe"))
        }
        #[cfg(not(windows))]
        {
            self.install_dir().join(SERVICE_SLUG)
        }
    }

    pub fn core_dir(&self) -> PathBuf {
        self.state_dir.join("cores")
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.state_dir.join(MANIFEST_NAME)
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    pub fn service_log_path(&self) -> PathBuf {
        self.logs_dir().join("service.log")
    }

    pub fn users_dir(&self) -> PathBuf {
        self.state_dir.join("users")
    }

    pub fn owner_root(&self, key: &str) -> PathBuf {
        self.users_dir().join(key)
    }

    pub fn for_owner(&self, identity: &OwnerIdentity) -> OwnerRoot {
        OwnerRoot {
            root: self.owner_root(&clash_verge_service_ipc::owner_key(identity)),
        }
    }

    pub fn active_owner_path(&self) -> PathBuf {
        self.state_dir.join("active-owner.json")
    }

    pub fn generation_path(&self) -> PathBuf {
        self.state_dir.join("generation.json")
    }

    pub fn owner_lock_path(&self) -> PathBuf {
        self.runtime_dir.join(format!("{SERVICE_SLUG}.owner.lock"))
    }

    /// Per-user core API endpoint: `/run/<slug>/users/<uid>/verge-mihomo.sock` on
    /// Unix, or a named pipe scoped by owner key on Windows.
    pub fn core_ipc_path(&self, identity: &OwnerIdentity) -> PathBuf {
        let key = clash_verge_service_ipc::owner_key(identity);
        #[cfg(unix)]
        {
            self.runtime_dir
                .join("users")
                .join(key)
                .join("verge-mihomo.sock")
        }
        #[cfg(windows)]
        {
            let _ = &self.runtime_dir;
            PathBuf::from(format!(r"\\.\pipe\clash-verge-nsh-service-mihomo-{key}"))
        }
    }

    /// The state root a user owns, e.g. `/var/lib/<slug>/users/<uid>`.
    pub fn owner_root_for(&self, identity: &OwnerIdentity) -> PathBuf {
        self.owner_root(&clash_verge_service_ipc::owner_key(identity))
    }

    /// The persisted desired state for one owner key.
    pub fn desired_state_path(&self, owner_key: &str) -> PathBuf {
        self.owner_root(owner_key).join("desired-state.json")
    }

    pub fn is_upstream_path(path: &Path) -> bool {
        let text = path.to_string_lossy().replace('\\', "/");
        [
            "/etc/systemd/system/clash-verge-service.service",
            "/var/lib/clash-verge-service",
            "/run/clash-verge-service",
            "/Library/PrivilegedHelperTools/io.github.clash-verge-rev.clash-verge-service.bundle",
            "/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-service.plist",
            "/Library/Application Support/clash-verge-service",
        ]
        .iter()
        .any(|upstream| {
            text == *upstream
                || text.starts_with(&format!("{upstream}/"))
        })
            || text.contains("clash-verge-service")
    }
}

/// Creates a private 0700 directory tree owned by the service (SYSTEM/Administrators
/// on Windows) for per-owner logs and state.
pub fn ensure_private_directory_all(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if let Err(error) = std::fs::create_dir_all(path)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(format!("failed to create {}: {error}", path.display()));
        }
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!("{} is not a real directory", path.display()));
        }
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("failed to secure {}: {error}", path.display()))?;
        Ok(())
    }
    #[cfg(windows)]
    {
        crate::service::windows::ensure_private_directory(path)
    }
}

/// The per-owner directories under `users/<uid>`.
#[derive(Debug, Clone)]
pub struct OwnerRoot {
    root: PathBuf,
}

impl OwnerRoot {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn runtime_dir(&self) -> PathBuf {
        self.root.join("runtime")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn core_log_path(&self) -> PathBuf {
        self.logs_dir().join("core_latest.log")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_paths_are_unique_and_never_alias_upstream() {
        let paths = ServicePaths::production();
        assert_eq!(paths.socket_path, Path::new(SOCKET_PATH));
        assert_eq!(paths.unit_path, Path::new(UNIT_PATH));
        assert_eq!(
            paths.service_binary(),
            Path::new(&paths.state_dir).join("bin").join(if cfg!(windows) {
                format!("{SERVICE_SLUG}.exe")
            } else {
                SERVICE_SLUG.to_owned()
            })
        );
        assert_eq!(paths.core_dir(), Path::new(&paths.state_dir).join("cores"));
        assert_ne!(
            paths.socket_path,
            Path::new("/run/clash-verge-service/service.sock")
        );
        assert!(!ServicePaths::is_upstream_path(&paths.socket_path));
        assert!(!ServicePaths::is_upstream_path(&paths.unit_path));
        assert!(!ServicePaths::is_upstream_path(&paths.state_dir));
        assert!(ServicePaths::is_upstream_path(Path::new(
            "/etc/systemd/system/clash-verge-service.service"
        )));
        assert!(ServicePaths::is_upstream_path(Path::new(
            "/Library/LaunchDaemons/io.github.clash-verge-rev.clash-verge-service.plist"
        )));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn core_ipc_path_is_owner_scoped_under_our_runtime_dir() {
        let paths = ServicePaths::production();
        let identity = OwnerIdentity::Unix {
            uid: 1001,
            gid: 1001,
        };
        assert_eq!(
            paths.core_ipc_path(&identity),
            Path::new("/run/clash-verge-nsh-service/users/1001/verge-mihomo.sock")
        );
        assert_eq!(
            paths.owner_root_for(&identity),
            Path::new("/var/lib/clash-verge-nsh-service/users/1001")
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_paths_are_root_owned_unique_and_outside_upstream() {
        let paths = ServicePaths::production();
        assert_eq!(paths.state_dir, Path::new(STATE_DIR));
        assert!(paths.state_dir.starts_with("/Library/Application Support"));
        assert_eq!(paths.socket_path, Path::new("/var/run/clash-verge-nsh-service/service.sock"));
        assert_eq!(paths.unit_path, Path::new(UNIT_PATH));
        assert!(!ServicePaths::is_upstream_path(&paths.state_dir));
        assert!(paths.state_dir.to_string_lossy().contains("clash-verge-nsh-service"));
    }

    #[cfg(windows)]
    #[test]
    fn core_ipc_path_is_an_owner_scoped_named_pipe() {
        let paths = ServicePaths::production();
        let identity = OwnerIdentity::Windows {
            sid: "S-1-5-21-1-2-3-1001".into(),
        };
        let path = paths.core_ipc_path(&identity);
        assert!(path.to_string_lossy().starts_with(r"\\.\pipe\clash-verge-nsh-service-mihomo-"));
    }
}
