//! Unique paths for our service. Every name differs from upstream's
//! `clash-verge-service`, so installing or removing ours can never overwrite or
//! delete an upstream unit, binary, core or runtime directory (`docs/service.md`).

use std::path::{Path, PathBuf};

use clash_verge_service_ipc::OwnerIdentity;

/// systemd unit slug and binary name.
pub const SERVICE_SLUG: &str = "clash-verge-nsh-service";
/// systemd unit file name.
pub const UNIT_NAME: &str = "clash-verge-nsh-service.service";
/// systemd unit file installed by `clash-verge-nsh-service install`.
pub const UNIT_PATH: &str = "/etc/systemd/system/clash-verge-nsh-service.service";
/// Persistent root-owned state (0700 root): binaries, approved cores, per-user state.
pub const STATE_DIR: &str = "/var/lib/clash-verge-nsh-service";
/// systemd `RuntimeDirectory` (0755 root): lock, IPC socket and per-user core sockets.
pub const RUNTIME_DIR: &str = "/run/clash-verge-nsh-service";
/// IPC socket the app talks to (0666; authentication is peer credentials + token).
pub const SOCKET_PATH: &str = "/run/clash-verge-nsh-service/service.sock";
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
    /// directly in `runtime::tests`.
    pub trusted_owner_uid: Option<u32>,
}

impl ServicePaths {
    pub fn production() -> Self {
        Self {
            state_dir: PathBuf::from(STATE_DIR),
            runtime_dir: PathBuf::from(RUNTIME_DIR),
            socket_path: PathBuf::from(SOCKET_PATH),
            unit_path: PathBuf::from(UNIT_PATH),
            trusted_owner_uid: Some(0),
        }
    }

    pub fn with_roots(state_dir: impl Into<PathBuf>, runtime_dir: impl Into<PathBuf>) -> Self {
        let state_dir = state_dir.into();
        let runtime_dir = runtime_dir.into();
        Self {
            socket_path: runtime_dir.join("service.sock"),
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
        self.install_dir().join(SERVICE_SLUG)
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

    /// Per-user core API socket: `/run/<slug>/users/<uid>/verge-mihomo.sock`.
    pub fn core_ipc_path(&self, identity: &OwnerIdentity) -> PathBuf {
        let key = clash_verge_service_ipc::owner_key(identity);
        self.runtime_dir
            .join("users")
            .join(key)
            .join("verge-mihomo.sock")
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
        let text = path.to_string_lossy();
        text == "/etc/systemd/system/clash-verge-service.service"
            || text == "/var/lib/clash-verge-service"
            || text.starts_with("/var/lib/clash-verge-service/")
            || text == "/run/clash-verge-service"
            || text.starts_with("/run/clash-verge-service/")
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
        assert_eq!(paths.service_binary(), Path::new(STATE_DIR).join("bin").join(SERVICE_SLUG));
        assert_eq!(paths.core_dir(), Path::new(STATE_DIR).join("cores"));
        assert!(paths.socket_path.starts_with("/run/clash-verge-nsh-service"));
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
    }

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
}
