//! The files this app keeps and where they live (`docs/p2-runtime.md` §1.1).
//!
//! The paths are a value (`Paths`), not a set of functions over a global: the
//! store hands them to `Config::at`, so a test works in a temporary directory
//! and touches nothing of the real one.

use std::path::PathBuf;

/// The app's identifier, from `nsh.json`: the directory NSH keeps the app's
/// files in (`project-structure.md`, `dataDir`).
pub const APP_ID: &str = "io.github.clash-verge-rev.clash-verge-nsh";

/// Every file the app writes, resolved once.
///
/// The names and the layout are upstream's (`src-tauri/src/utils/dirs.rs`), so a
/// `verge.yaml` from the Tauri app means the same thing here.
#[derive(Debug, Clone)]
pub struct Paths {
    /// `<data dir>/<APP_ID>`: the three config files and the core's own files.
    pub home: PathBuf,
    /// `<home>/profiles`: each profile's YAML/JS body (`docs/p2-runtime.md` §1.3).
    pub profiles: PathBuf,
    /// `<home>/logs`: the app log, and the core's under `logs/sidecar`.
    pub logs: PathBuf,
    /// `<home>/clash-verge.yaml`: the config the core reads; P2-B renders it.
    pub runtime_config: PathBuf,
    /// `<home>/core`: the core binaries; P2-C0 puts `verge-mihomo` here.
    pub core: PathBuf,
}

impl Paths {
    /// The paths of an app home, wherever it is: production, or a test's
    /// temporary directory.
    pub fn at(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        Self {
            profiles: home.join("profiles"),
            logs: home.join("logs"),
            runtime_config: home.join("clash-verge.yaml"),
            core: home.join("core"),
            home,
        }
    }

    /// The paths of this app on this machine.
    pub fn production() -> Self {
        Self::at(app_home_dir())
    }

    /// `<home>/verge.yaml`: the app's own settings (`IVerge`).
    pub fn verge(&self) -> PathBuf {
        self.home.join("verge.yaml")
    }

    /// `<home>/config.yaml`: the core's settings as the GUI writes them (`IClashTemp`).
    pub fn clash(&self) -> PathBuf {
        self.home.join("config.yaml")
    }

    /// `<home>/profiles.yaml`: the subscription index (`IProfiles`).
    pub fn profiles_index(&self) -> PathBuf {
        self.home.join("profiles.yaml")
    }

    /// `<home>/runtime.yaml`: state the runtime layer keeps across restarts,
    /// such as the active proxy chain.
    pub fn runtime_state(&self) -> PathBuf {
        self.home.join("runtime.yaml")
    }

    /// Where the core serves its API: `<home>/verge-mihomo.sock` on Linux, the
    /// per-user temporary directory on macOS (its `sun_path` holds only 104
    /// bytes, and `<home>/verge-mihomo.sock` is already 104 bytes for a
    /// nine-character user name), or a per-user named pipe on Windows
    /// (`external-controller-unix|-pipe`).
    pub fn core_ipc(&self) -> PathBuf {
        #[cfg(windows)]
        {
            let key = match crate::service::windows::current_sid() {
                Ok(sid) => clash_verge_service_ipc::owner_key(
                    &clash_verge_service_ipc::OwnerIdentity::Windows { sid },
                ),
                Err(_) => format!("pid-{}", std::process::id()),
            };
            PathBuf::from(format!(r"\\.\pipe\clash-verge-nsh-mihomo-{key}"))
        }
        #[cfg(target_os = "macos")]
        {
            macos_sidecar_ipc_path()
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            self.home.join("verge-mihomo.sock")
        }
    }

    /// A core binary by the name `IVerge` allows (`verge-mihomo`, `verge-mihomo-alpha`).
    pub fn core_binary(&self, name: &str) -> PathBuf {
        if cfg!(windows) {
            self.core.join(format!("{name}.exe"))
        } else {
            self.core.join(name)
        }
    }
}

/// The sidecar core's API socket on macOS, mirroring upstream's
/// `utils/dirs.rs::sidecar_ipc_path_for`: the per-user temporary directory from
/// `confstr(_CS_DARWIN_USER_TEMP_DIR)` (mode 0700, independent of the user name
/// and the application-support home), with a debug suffix so a dev build and
/// an installed app can run side by side.
#[cfg(target_os = "macos")]
fn macos_sidecar_ipc_path() -> PathBuf {
    use std::os::unix::ffi::OsStrExt as _;

    let filename = if cfg!(debug_assertions) {
        "verge-mihomo-dev.sock"
    } else {
        "verge-mihomo.sock"
    };
    if let Some(path) = macos_user_temp_dir().map(|dir| dir.join(filename))
        && path.as_os_str().as_bytes().len() < 104
    {
        return path;
    }

    // Defensive fallback when confstr is unavailable or its path is too long:
    // a private per-user directory in /tmp, checked to be ours.
    let dir = PathBuf::from(format!("/tmp/clash-verge-nsh-{}", unsafe {
        libc::geteuid()
    }));
    ensure_private_dir(&dir);
    dir.join(filename)
}

#[cfg(target_os = "macos")]
fn macos_user_temp_dir() -> Option<PathBuf> {
    // SAFETY: a null buffer with size zero asks confstr for the required length.
    let required =
        unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, std::ptr::null_mut(), 0) };
    if required == 0 {
        return None;
    }
    let mut buffer = vec![0u8; required];
    // SAFETY: buffer is writable for buffer.len() bytes.
    let written = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    if written == 0 || written > buffer.len() {
        return None;
    }
    let root = std::ffi::CStr::from_bytes_until_nul(&buffer).ok()?;
    use std::os::unix::ffi::OsStrExt as _;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(root.to_bytes())))
}

#[cfg(target_os = "macos")]
fn ensure_private_dir(dir: &std::path::Path) {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};

    if let Err(error) = std::fs::DirBuilder::new().mode(0o700).create(dir)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        eprintln!(
            "core: cannot create socket directory {}: {error}",
            dir.display()
        );
        return;
    }
    match std::fs::symlink_metadata(dir) {
        Ok(metadata)
            if metadata.is_dir()
                && !metadata.file_type().is_symlink()
                && metadata.uid() == unsafe { libc::geteuid() } =>
        {
            if metadata.permissions().mode() & 0o777 != 0o700 {
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
        }
        Ok(_) => eprintln!(
            "core: refusing to use {} as a socket directory",
            dir.display()
        ),
        Err(error) => eprintln!(
            "core: cannot inspect socket directory {}: {error}",
            dir.display()
        ),
    }
}

/// The app's data directory, as NSH resolved it from `nsh.json`'s id: the same
/// answer as `process.dataDir` on every target NSH packs for, Android included.
#[cfg(not(target_arch = "wasm32"))]
fn app_home_dir() -> PathBuf {
    nsh_core::data_dir().unwrap_or_else(|| {
        // No native directory is configured (a call off the engine thread): this
        // is what P1 computed by hand for the three desktop platforms.
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let dir = if cfg!(target_os = "windows") {
            var("APPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|home| home.join("Library/Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
        };
        dir.unwrap_or_default().join(APP_ID)
    })
}

/// The web target has no data directory (`docs/p2-runtime.md` §1.6): an empty home
/// keeps the shell from showing a path it made up.
#[cfg(target_arch = "wasm32")]
fn app_home_dir() -> PathBuf {
    PathBuf::new()
}

#[cfg(test)]
mod tests {
    use super::Paths;

    #[test]
    fn every_file_hangs_off_the_home() {
        let paths = Paths::at("/tmp/data/app");
        assert_eq!(
            paths.verge(),
            std::path::Path::new("/tmp/data/app/verge.yaml")
        );
        assert_eq!(
            paths.clash(),
            std::path::Path::new("/tmp/data/app/config.yaml")
        );
        assert_eq!(
            paths.profiles_index(),
            std::path::Path::new("/tmp/data/app/profiles.yaml")
        );
        assert_eq!(
            paths.core_binary("verge-mihomo"),
            std::path::Path::new("/tmp/data/app/core/verge-mihomo")
        );
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            assert_eq!(
                paths.core_ipc(),
                std::path::Path::new("/tmp/data/app/verge-mihomo.sock")
            );
        }
        assert_eq!(
            paths.runtime_config,
            std::path::Path::new("/tmp/data/app/clash-verge.yaml")
        );
        assert_eq!(
            paths.profiles,
            std::path::Path::new("/tmp/data/app/profiles")
        );
        assert_eq!(paths.logs, std::path::Path::new("/tmp/data/app/logs"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_sidecar_socket_ignores_the_long_data_dir_and_fits_sun_path() {
        use std::os::unix::ffi::OsStrExt as _;
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

        let home =
            "/Users/administrator/Library/Application Support/io.github.clash-verge-rev.clash-verge-nsh";
        let paths = Paths::at(home);
        let legacy = paths.home.join("verge-mihomo.sock");
        assert!(
            legacy.as_os_str().as_bytes().len() >= 104,
            "the legacy path is what macOS cannot bind: {}",
            legacy.display()
        );

        let socket = paths.core_ipc();
        let length = socket.as_os_str().as_bytes().len();
        assert!(length < 104, "{} is {length} bytes", socket.display());
        assert!(!socket.starts_with(&paths.home));
        let filename = if cfg!(debug_assertions) {
            "verge-mihomo-dev.sock"
        } else {
            "verge-mihomo.sock"
        };
        assert_eq!(
            socket.file_name().and_then(|name| name.to_str()),
            Some(filename)
        );
        assert_eq!(
            socket,
            Paths::at("/different/root").core_ipc(),
            "the socket follows the user's temp dir, not the app home"
        );

        let directory = socket.parent().expect("a parent directory");
        let metadata = std::fs::metadata(directory).expect("the socket directory exists");
        assert!(metadata.is_dir());
        assert_eq!(metadata.uid(), unsafe { libc::geteuid() });
        assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
    }
}
