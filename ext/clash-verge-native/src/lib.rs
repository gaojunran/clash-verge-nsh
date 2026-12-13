//! The native side of the shell: the Rust the TSX imports as
//! `clash-verge-native`. P1 answers what the shell shows on its settings page;
//! the runtime (config store, core manager, mihomo client) arrives in P2.

use nsh_core::prelude::*;

/// The app's identifier, from `nsh.json`: the data directory NSH keeps the
/// app's files in (`project-structure.md`, `dataDir`).
const APP_ID: &str = "io.github.clash-verge-rev.clash-verge-nsh";

/// This crate's manifest, read at compile time: it names the upstream commit
/// every `clash-verge-*` crate comes from, so the shell can show it without a
/// second copy of the rev.
const MANIFEST: &str = include_str!("../Cargo.toml");

/// What the shell asks the native side.
#[module]
pub struct Native;

#[module]
impl Native {
    /// The extension's version.
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    /// The system's language, resolved by the upstream app's own crate
    /// (`clash-verge-i18n`), whose tags the shell maps to BCP 47.
    pub fn system_language() -> String {
        clash_verge_i18n::system_language().into_owned()
    }

    /// Where the app keeps its data, which the Tauri app never writes: it is
    /// this app's identifier in the system's directory for apps' data.
    pub fn data_dir() -> String {
        let var = |name: &str| std::env::var_os(name).map(std::path::PathBuf::from);
        let dir = if cfg!(target_os = "windows") {
            var("APPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|home| home.join("Library/Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
        };
        dir.unwrap_or_default().join(APP_ID).to_string_lossy().into_owned()
    }

    /// The commit the upstream crates are taken from, and how many there are.
    pub fn upstream() -> String {
        let deps = MANIFEST
            .split("[workspace.dependencies]")
            .nth(1)
            .and_then(|rest| rest.split("\n[package]").next())
            .unwrap_or_default();
        let rev = MANIFEST
            .split("rev = \"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or("unknown");
        let crates = deps.lines().filter(|line| line.starts_with("clash")).count();
        format!("{crates} crates @ {}", &rev[..rev.len().min(9)])
    }
}

/// What the TSX imports from `clash-verge-native`.
#[native_module("clash-verge-native")]
fn native(registry: &mut Registry) {
    registry.module::<Native>();
}
