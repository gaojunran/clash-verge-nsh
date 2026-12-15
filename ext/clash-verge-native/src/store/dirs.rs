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

    /// Where the core serves its API: `<home>/verge-mihomo.sock` on Unix, or a
    /// per-user named pipe on Windows (`external-controller-unix|-pipe`).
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
        #[cfg(not(windows))]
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
        #[cfg(not(windows))]
        {
            assert_eq!(
                paths.core_ipc(),
                std::path::Path::new("/tmp/data/app/verge-mihomo.sock")
            );
            assert_eq!(
                paths.core_binary("verge-mihomo"),
                std::path::Path::new("/tmp/data/app/core/verge-mihomo")
            );
        }
        assert_eq!(
            paths.core_binary("verge-mihomo"),
            std::path::Path::new("/tmp/data/app/core/verge-mihomo")
        );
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
}
