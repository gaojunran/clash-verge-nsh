//! The native side of the shell: the Rust the TSX imports as
//! `clash-verge-native`. P1 answered what the shell shows on its settings page;
//! P2-A adds the config store (`store`), whose paths and values that page shows.

use nsh_core::prelude::*;

pub use core::CoreStatus;
pub use store::AppInfo;

// The web target builds the store's types but none of its I/O
// (`docs/p2-runtime.md` §1.6), so most of what is below is unreachable there.
#[cfg_attr(target_arch = "wasm32", allow(dead_code, unused_variables))]
mod store;

mod core;

// The rendering chain behind `generateConfig()`: it needs the store's files, so
// the web build answers with an empty summary instead (`render`'s `web` module).
mod render;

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
        let crates = deps
            .lines()
            .filter(|line| line.starts_with("clash"))
            .count();
        format!("{crates} crates @ {}", &rev[..rev.len().min(9)])
    }

    /// Where the app keeps its files, and what `config.yaml` and `verge.yaml`
    /// say about reaching the core. Reads the store's memory, loading it on the
    /// first call.
    pub fn app_info() -> AppInfo {
        store::app_info()
    }

    /// The whole `verge.yaml` layer as JSON, so the shell sees every field the
    /// store keeps rather than a hand-picked few.
    pub fn verge() -> String {
        store::verge_json()
    }

    /// Merges `patch` — a JSON object of `verge.yaml` fields — into the store,
    /// writes `verge.yaml`, and resolves with the layer after the patch.
    pub async fn patch_verge(patch: String) -> Result<String, String> {
        store::patch_verge(patch).await
    }

    /// Re-reads `verge.yaml`, `config.yaml` and `profiles.yaml` from disk.
    /// Rejects with the files that did not parse, whose layers keep their last
    /// good values.
    pub async fn reload_config() -> Result<(), String> {
        store::reload().await
    }

    /// What the core is doing, from memory: `sidecar` or `notRunning`, the process,
    /// and the version it answered with.
    pub fn core_status() -> CoreStatus {
        core::status()
    }

    /// Starts the core and resolves once it answers on its socket. Rejects with one
    /// sentence a user can act on, not with the Rust error underneath.
    pub async fn core_start() -> Result<(), String> {
        core::start().await
    }

    /// Stops the core and resolves once its process is gone.
    pub async fn core_stop() -> Result<(), String> {
        core::stop().await
    }

    /// Stops the core and starts it again, which costs every connection it held.
    pub async fn core_restart() -> Result<(), String> {
        core::restart().await
    }

    /// Hands the core its config file again without dropping connections; a core that
    /// refuses it is restarted.
    pub async fn core_reload() -> Result<(), String> {
        core::reload().await
    }

    /// The core's own lines, oldest first (the last 100).
    pub fn core_logs() -> Vec<String> {
        core::logs()
    }

    /// Where the app looks for the core binary.
    pub fn core_path() -> String {
        core::path()
    }

    /// The version the binary on disk reports (`<core> -v`).
    pub async fn core_version() -> Result<String, String> {
        core::version().await
    }

    /// Installs the latest mihomo release under `<home>/core` and resolves with the
    /// version that landed.
    pub async fn core_download() -> Result<String, String> {
        core::download().await
    }

    /// Renders the current profile into `<home>/clash-verge.yaml`, the file the
    /// core reads, and resolves with its path, the keys the pipeline produced and
    /// the chain items' messages. Rejects with the step that failed: reading the
    /// store, rendering the profile, or writing the file.
    pub async fn generate_config() -> Result<render::Generated, String> {
        render::generate().await
    }

    /// What `profiles.yaml` holds — the current profile, its entries and the chain
    /// it renders through — read from the store's memory, so the page can draw
    /// before anything is generated.
    pub fn profile_summary() -> render::ProfileSummary {
        render::summary()
    }
}

/// What the TSX imports from `clash-verge-native`.
#[native_module("clash-verge-native")]
fn native(registry: &mut Registry) {
    registry.module::<Native>();
}
