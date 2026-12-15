//! The native side of the shell: the Rust the TSX imports as
//! `clash-verge-native`. P1 answered what the shell shows on its settings page;
//! P2-A adds the config store (`store`), whose paths and values that page shows.

use nsh_core::prelude::*;

pub use core::{CoreStatus, LogEntry};
pub use api::RuleProviderInfo;
pub use store::{AppInfo, WebdavFile};
pub use geo::{GeoFileUpdated, GeoUpdateResult};
pub use update::{DownloadProgress, DownloadedUpdate, InstallResult, UpdateInfo};

// The web target builds the store's types but none of its I/O
// (`docs/p2-runtime.md` §1.6), so most of what is below is unreachable there.
#[cfg_attr(target_arch = "wasm32", allow(dead_code, unused_variables))]
mod store;

mod core;

// P3 system integration: the system proxy switch and Linux login autostart.
mod system;

// Update check against the configured release manifest (P5).
mod update;

// GeoData downloads and core reload (P9).
mod geo;

// P4 privileged service client and (with `server`) the service daemon.
pub mod service;

// The rendering chain behind `generateConfig()`: it needs the store's files, so
// the web build answers with an empty summary instead (`render`'s `web` module).
mod perf;
mod render;

// The core's API (P2-D): the transport is a fork of `tauri-plugin-mihomo` and needs
// a socket, so the web build answers with empty data (`api`'s `web` module).
mod api;
#[cfg(not(target_arch = "wasm32"))]
mod mihomo;

/// This crate's manifest, read at compile time: it names the upstream commit
/// every `clash-verge-*` crate comes from, so the shell can show it without a
/// second copy of the rev.
const MANIFEST: &str = include_str!("../Cargo.toml");

/// Third-party notices shown by the about card and shipped with the app.
const THIRD_PARTY_NOTICES: &str = include_str!("../../../NOTICE");

/// Runs page data reads away from the engine thread so a route switch paints
/// before YAML, file or serialization work can hold the frame loop.
#[cfg(not(target_arch = "wasm32"))]
async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    nsh_core::element::blocking(work)
        .await
        .map_err(|error| format!("the background read failed: {error}"))
}

#[cfg(target_arch = "wasm32")]
async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    Ok(work())
}

/// What the shell asks the native side.
#[module]
pub struct Native;

#[module]
impl Native {
    /// The extension's version.
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    /// Whether `CLASH_VERGE_PERF=1` asks the shell for `[perf]` timing lines.
    pub fn perf_diagnostics() -> bool {
        perf::enabled()
    }

    /// The `CLASH_VERGE_PERF` experiment mode string (empty when unset).
    pub fn perf_experiment() -> String {
        perf::mode()
    }

    /// The system's language, resolved by the upstream app's own crate
    /// (`clash-verge-i18n`), whose tags the shell maps to BCP 47.
    pub fn system_language() -> String {
        clash_verge_i18n::system_language().into_owned()
    }

    /// The third-party notices from the repository's `NOTICE` file.
    pub fn third_party_notices() -> String {
        THIRD_PARTY_NOTICES.to_owned()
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

    /// [`Self::verge`] read off the engine thread for page mounts.
    pub async fn load_verge() -> Result<String, String> {
        off_thread(store::verge_json).await
    }

    /// [`Self::app_info`] read off the engine thread for page mounts.
    pub async fn load_app_info() -> Result<AppInfo, String> {
        off_thread(store::app_info).await
    }

    /// [`Self::clash_config`] read off the engine thread for page mounts.
    pub async fn load_clash_config() -> Result<String, String> {
        off_thread(store::clash_json).await
    }

    /// [`Self::core_path`] resolved off the engine thread for page mounts.
    pub async fn load_core_path() -> Result<String, String> {
        off_thread(core::path).await
    }

    /// [`Self::system_info`] read off the engine thread for page mounts.
    pub async fn load_system_info() -> Result<system::SystemInfo, String> {
        off_thread(system::system_info).await
    }

    /// [`Self::profile_summary`] read off the engine thread for page mounts.
    pub async fn load_profile_summary() -> Result<render::ProfileSummary, String> {
        off_thread(render::summary).await
    }

    /// [`Self::system_language`] resolved off the engine thread for page mounts.
    pub async fn load_system_language() -> Result<String, String> {
        off_thread(|| clash_verge_i18n::system_language().into_owned()).await
    }

    /// Merges `patch` — a JSON object of `verge.yaml` fields — into the store,
    /// writes `verge.yaml`, and resolves with the layer after the patch.
    pub async fn patch_verge(patch: String) -> Result<String, String> {
        store::patch_verge(patch).await
    }

    /// Applies the OS system proxy at `127.0.0.1:<mixed-port>`, then records
    /// `enable_system_proxy` in `verge.yaml` (or clears both when disabled).
    /// Rejects with the OS or read-back failure, leaving `verge.yaml` unchanged.
    pub async fn enable_system_proxy(enabled: bool) -> Result<(), String> {
        system::enable_system_proxy(enabled).await
    }

    /// Switches the OS proxy between `global` and `pac`, re-applies the system
    /// proxy when it is on, and records `proxy_auto_config` in `verge.yaml`.
    pub async fn set_system_proxy_mode(mode: String) -> Result<(), String> {
        system::set_system_proxy_mode(mode).await
    }

    /// Saves `use_default_bypass` / `system_proxy_bypass` and re-applies an
    /// enabled system proxy with the normalized list.
    pub async fn set_system_proxy_bypass(use_default: bool, bypass: String) -> Result<(), String> {
        system::set_system_proxy_bypass(use_default, bypass).await
    }

    /// The platform's upstream default bypass list.
    pub fn system_proxy_default_bypass() -> String {
        system::system_proxy_default_bypass()
    }

    /// Writes or removes the Linux autostart desktop entry and records
    /// `enable_auto_launch` in `verge.yaml`.
    pub async fn enable_auto_launch(enabled: bool) -> Result<(), String> {
        system::enable_auto_launch(enabled).await
    }

    /// Starts the proxy guard timer once per process: while both
    /// `enable_system_proxy` and `enable_proxy_guard` are on, it re-applies the
    /// system proxy every `proxy_guard_duration` seconds.
    pub fn start_proxy_guard() {
        system::start_proxy_guard();
    }

    /// Turns TUN mode on or off, including the privileged service check, the
    /// rendered config and the sidecar/service core transition.
    pub async fn enable_tun_mode(enabled: bool) -> Result<(), String> {
        system::enable_tun_mode(enabled).await
    }

    /// The operating system, kernel, architecture, memory use and boot uptime,
    /// read from `/etc/os-release` and `/proc`; empty on the web target.
    pub fn system_info() -> system::SystemInfo {
        system::system_info()
    }

    /// The privileged service's install state: `notInstalled`, `installed` or
    /// `versionMismatch`, with the version and protocol it answered with.
    pub async fn service_status() -> service::ServiceStatus {
        service::service_status().await
    }

    /// The persisted desired state and last recovery time reported by the service.
    pub async fn service_recovery() -> service::ServiceRecovery {
        service::service_recovery().await
    }

    /// Installs or reinstalls the privileged service with the current core,
    /// elevating through pkexec and falling back to sudo.
    pub async fn install_service() -> Result<(), String> {
        service::install_service().await
    }

    /// Stops the service, removes its unit, binary, approved cores and state.
    pub async fn uninstall_service() -> Result<(), String> {
        service::uninstall_service().await
    }

    /// Starts the core through the privileged service with the rendered config.
    pub async fn core_start_via_service() -> Result<(), String> {
        service::core_start_via_service().await
    }

    /// Stops the core owned by the privileged service using the cached session.
    pub async fn core_stop_via_service() -> Result<(), String> {
        service::core_stop_via_service().await
    }

    /// The whole `config.yaml` layer as JSON, so the Clash settings card reads
    /// the core's keys from one shape.
    pub fn clash_config() -> String {
        store::clash_json()
    }

    /// Merges `patch` — a JSON object of whitelisted mihomo keys — into
    /// `config.yaml`, renders `clash-verge.yaml`, and reloads or restarts a
    /// running core; resolves with the layer after the patch.
    pub async fn patch_clash_config(patch: String) -> Result<String, String> {
        store::patch_clash(patch).await
    }

    /// Upstream's default `dns` patch as JSON, for the DNS overwrite switch.
    pub fn dns_template() -> String {
        store::dns_template_json()
    }

    /// Re-reads `verge.yaml`, `config.yaml` and `profiles.yaml` from disk.
    /// Rejects with the files that did not parse, whose layers keep their last
    /// good values.
    pub async fn reload_config() -> Result<(), String> {
        store::reload().await
    }

    /// Shows the desktop's save dialog for a backup zip and resolves with the
    /// chosen path, or `None` when cancelled.
    pub async fn pick_backup_save_path() -> Result<Option<String>, String> {
        store::pick_backup_save_path().await
    }

    /// Shows the desktop's file dialog for a backup zip and resolves with the
    /// chosen path, or `None` when cancelled.
    pub async fn pick_backup_file() -> Result<Option<String>, String> {
        store::pick_backup_file().await
    }

    /// Exports `profiles/`, `verge.yaml`, `config.yaml` and `profiles.yaml` to
    /// a zip at `path`.
    pub async fn export_backup(path: String) -> Result<(), String> {
        store::export_backup(path).await
    }

    /// Validates a backup zip, replaces the config files and `profiles/`,
    /// reloads the store, re-renders and hot-reloads a running core.
    pub async fn import_backup(path: String) -> Result<(), String> {
        store::import_backup(path).await
    }

    /// Tests the given WebDAV URL and credentials with a depth-0 PROPFIND.
    pub async fn webdav_test(url: String, username: String, password: String) -> Result<(), String> {
        store::webdav_test(url, username, password).await
    }

    /// Exports a backup zip and uploads it to the saved WebDAV server, resolving
    /// with the timestamped filename on the server.
    pub async fn webdav_backup() -> Result<String, String> {
        store::webdav_backup().await
    }

    /// Lists the `.zip` backup files on the saved WebDAV server, newest first.
    pub async fn webdav_list() -> Result<Vec<WebdavFile>, String> {
        store::webdav_list().await
    }

    /// Downloads the selected WebDAV backup and imports it locally, keeping the
    /// live WebDAV credentials.
    pub async fn webdav_restore(filename: String) -> Result<(), String> {
        store::webdav_restore(filename).await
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

    /// Restores the service core on app startup when TUN is enabled but the kernel is
    /// not running (the service may still be armed from the persisted desired state).
    pub async fn resume_tun_core() -> Result<(), String> {
        core::resume_tun().await
    }

    /// The launch path: renders the current profile into the runtime config the core
    /// reads and then starts it, the same order upstream uses at startup.
    pub async fn start_core_on_launch() -> Result<(), String> {
        perf::mark("core-launch-start");
        if let Err(error) = render::generate().await {
            eprintln!("startup: rendering the current profile failed: {error}");
        }
        perf::mark("core-launch-rendered");
        core::resume_tun().await?;
        perf::mark("core-launch-resumed");
        let result = core::start().await;
        perf::mark("core-launch-started");
        result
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

    /// The core's structured log entries, oldest first (the last 1000).
    pub fn core_logs() -> Vec<LogEntry> {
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

    /// Downloads a subscription URL, stores it under `profiles/`, adds it to
    /// `profiles.yaml` and resolves with the updated summary. The first profile
    /// becomes current, so it is rendered and a running core is reloaded. An
    /// explicit `name` (a deep link's `name=`) names the subscription; otherwise
    /// the response header or URL derives it.
    pub async fn import_profile(
        url: String,
        name: Option<String>,
    ) -> Result<render::ProfileSummary, String> {
        store::import_profile(url, name).await
    }

    /// Re-downloads a remote profile and replaces its body while keeping its uid,
    /// name and selection. When it is current, renders and reloads a running core.
    pub async fn update_profile(uid: String) -> Result<render::ProfileSummary, String> {
        store::update_profile(uid).await
    }

    /// Turns the scheduled auto update on or off for one remote subscription
    /// (`option.allow_auto_update` in `profiles.yaml`).
    pub async fn set_profile_auto_update(
        uid: String,
        enabled: bool,
    ) -> Result<render::ProfileSummary, String> {
        store::set_profile_auto_update(uid, enabled).await
    }

    /// Starts the scheduled subscription update timer once per process. It wakes
    /// when `patchVerge` changes `profile_auto_update_interval`.
    pub fn start_profile_auto_update() {
        store::start_profile_auto_update();
    }

    /// The latest auto-update run as JSON (`lastRunAt`, `results`), `{}` before
    /// the first tick.
    pub fn profile_auto_update_status() -> String {
        store::profile_auto_update_status()
    }

    /// Downloads mihomo's GeoData files into the app home, validates them, swaps
    /// them in and reloads a running core.
    pub async fn update_geo_data() -> Result<GeoUpdateResult, String> {
        geo::update().await
    }

    /// Makes `uid` the current profile, renders `clash-verge.yaml` and reloads a
    /// running core; a failed render puts the previous profile back.
    pub async fn select_profile(uid: String) -> Result<render::Generated, String> {
        store::select_profile(uid).await
    }

    /// Removes a local/remote profile and its files; deleting the current profile
    /// promotes the next one and re-renders.
    pub async fn delete_profile(uid: String) -> Result<render::ProfileSummary, String> {
        store::delete_profile(uid).await
    }

    /// Copies a local YAML file (a path or a `file:` URL) into `profiles/`, adds a
    /// local entry and resolves with the updated summary. The first profile
    /// becomes current and is rendered, like a remote import.
    pub async fn import_local_profile(path: String) -> Result<render::ProfileSummary, String> {
        store::import_local_profile(path).await
    }

    /// Shows the desktop's file dialog for a local profile YAML and resolves with
    /// the chosen path, or `None` when the dialog is cancelled or unavailable.
    pub async fn pick_profile_file() -> Result<Option<String>, String> {
        store::pick_profile_file().await
    }

    /// Re-downloads every remote profile in order; resolves with the refreshed
    /// summary and the list of subscriptions that could not be updated.
    pub async fn update_all_profiles() -> Result<render::ProfileUpdateAll, String> {
        store::update_all_profiles().await
    }

    /// Moves `uid` to `over_uid`'s place in `profiles.yaml` and resolves with the
    /// updated summary.
    pub async fn reorder_profile(
        uid: String,
        over_uid: String,
    ) -> Result<render::ProfileSummary, String> {
        store::reorder_profile(uid, over_uid).await
    }

    /// Reads the text of the chain item `uid`'s file under `profiles/` (a
    /// missing default chain entry answers with its template).
    pub async fn read_profile_file(uid: String) -> Result<String, String> {
        store::read_profile_file(uid).await
    }

    /// Writes `content` to the chain item `uid`'s file, validates it by type,
    /// creates a known default chain entry when needed, and renders/hot-reloads
    /// when it takes part in the current profile.
    pub async fn save_profile_file(
        uid: String,
        content: String,
    ) -> Result<render::ProfileFileSaved, String> {
        store::save_profile_file(uid, content).await
    }

    /// The public IP and its attribution, looked up through the core's mixed
    /// port; cached for five minutes unless `refresh` is true.
    pub async fn ip_info(refresh: bool) -> Result<api::IpInfo, String> {
        api::ip_info(refresh).await
    }

    /// `GET /version`: the version of the core the app runs, which is what the home
    /// page's clash-info card shows. Rejects when the core is not running.
    pub async fn mihomo_version() -> Result<api::ApiVersion, String> {
        api::version().await
    }

    /// `GET /configs`: the mode the core is running in, its mixed port and its log
    /// level. Rejects when the core is not running.
    pub async fn mihomo_configs() -> Result<api::ApiConfigs, String> {
        api::configs().await
    }

    /// The proxies page's data: `GET /proxies` and `GET /providers/proxies`
    /// rearranged into upstream's `ProxyViewV1`, as JSON (its shape is
    /// `clash_verge_proxy_view`'s, not this module's).
    pub async fn proxy_view() -> Result<String, String> {
        api::proxy_view().await
    }

    /// `GET /providers/proxies`: the proxies page's provider dialog list
    /// (name, type, vehicle type, updatedAt and node count), sorted by name.
    pub async fn proxy_providers() -> Result<Vec<api::ProxyProviderInfo>, String> {
        api::proxy_providers().await
    }

    /// `PUT /providers/proxies/{name}`: asks the core to refresh one provider.
    /// A fresh `proxyProviders()` then carries its new `updatedAt`.
    pub async fn update_proxy_provider(name: String) -> Result<(), String> {
        api::update_proxy_provider(name).await
    }

    /// Rewrites the runtime config's `dialer-proxy` links for `chain` (an ordered
    /// list of config proxy names), writes `clash-verge.yaml` and the runtime
    /// layer's `runtime.yaml`, and hot-reloads a running core. An empty list
    /// clears the links.
    pub async fn update_proxy_chain(chain: Vec<String>) -> Result<(), String> {
        store::update_proxy_chain(chain).await
    }

    /// The active proxy chain persisted in `runtime.yaml`, empty when none.
    pub fn proxy_chain() -> Vec<String> {
        store::proxy_chain()
    }

    /// Replays the persisted proxy chain into `clash-verge.yaml` at startup.
    pub async fn replay_proxy_chain() -> Result<(), String> {
        store::replay_proxy_chain().await
    }

    /// `GET /rules`: the rule list as JSON, for the rules page (P3).
    pub async fn mihomo_rules() -> Result<String, String> {
        api::rules().await
    }

    /// `GET /providers/rules`: the rule providers the rules page's dialog
    /// lists (name, type, vehicle type, updatedAt, rule count, behavior and
    /// format), sorted by name, in the same struct shape as `proxyProviders()`.
    pub async fn rule_providers() -> Result<Vec<api::RuleProviderInfo>, String> {
        api::rule_providers().await
    }

    /// `PUT /providers/rules/{name}`: re-fetches one rule provider.
    pub async fn update_rule_provider(name: String) -> Result<(), String> {
        api::update_rule_provider(name).await
    }

    /// Measures one node of the proxies page and resolves with its delay in
    /// milliseconds (`0`: it timed out), using `verge.yaml`'s test URL and timeout.
    /// `provider` is the provider `ProxyViewV1` names for that node, or empty for a
    /// node the core holds itself: the core measures the two on different paths.
    pub async fn mihomo_delay(name: String, provider: String) -> Result<u32, String> {
        api::delay(name, provider).await
    }

    /// Measures every unique node of `group` — or every visible group when
    /// `group` is empty — concurrently, using `verge.yaml`'s latency test URL
    /// and timeout. Resolves with each node's delay in milliseconds (`0`: it
    /// timed out), or the failure sentence.
    pub async fn delay_nodes(group: String) -> Result<Vec<api::NodeDelay>, String> {
        api::delay_nodes(group).await
    }

    /// Tests one website URL through the core's mixed port and resolves with
    /// the HTTP status code and elapsed milliseconds, or an error sentence.
    pub async fn test_delay(url: String) -> api::SiteTestResult {
        api::test_delay(url).await
    }

    /// `PUT /proxies/{group}`: makes `group` use `node`. Rejects with the core's own
    /// sentence, which a group that cannot be chosen from refuses with.
    pub async fn mihomo_select(group: String, node: String) -> Result<(), String> {
        api::select(group, node).await
    }

    /// `PATCH /configs`: part of the core's settings as a JSON object — `{"mode":
    /// "global"}` when the home page's mode card is switched.
    pub async fn mihomo_patch_config(patch: String) -> Result<(), String> {
        api::patch_config(patch).await
    }

    /// Traffic as the core pushes it: bytes per second, and the totals. Resolves with
    /// an accessor TSX reads inside its bindings, so the number updates where it is
    /// shown and nowhere else.
    pub async fn traffic() -> Signal<api::Traffic> {
        api::traffic().await
    }

    /// How many connections the core holds, from the same pushed stream.
    pub async fn connections_count() -> Signal<u32> {
        api::connections_count().await
    }

    /// Every live connection, pushed about once a second as a snapshot with each
    /// row's display fields and byte rates computed from consecutive frames.
    pub async fn connections() -> Signal<api::ConnectionsSnapshot> {
        api::connections().await
    }

    /// `DELETE /connections/{id}`: closes one live connection; the next frame
    /// drops it from the page.
    pub async fn close_connection(id: String) -> Result<(), String> {
        api::close_connection(id).await
    }

    /// `DELETE /connections`: closes every live connection.
    pub async fn close_all_connections() -> Result<(), String> {
        api::close_all_connections().await
    }

    /// The memory the core holds, in bytes, as it pushes it (`ws /memory`).
    pub async fn memory() -> Signal<api::Memory> {
        api::memory().await
    }

    /// Checks the configured `latest.json` manifest and resolves with the newer
    /// release, or `None` when this build is current. Rejects when the manifest
    /// cannot be fetched or parsed.
    pub async fn check_update() -> Result<Option<UpdateInfo>, String> {
        update::check().await
    }

    /// Downloads the signed manifest asset to the temporary directory, posting
    /// progress to `onProgress`, and resolves once its SHA-256 matches.
    pub async fn download_update(
        url: String,
        sha256: String,
        #[args(progress)] on_progress: Option<Callback<DownloadProgress>>,
    ) -> Result<DownloadedUpdate, String> {
        update::download(&url, &sha256, on_progress).await
    }

    /// Replaces the installed app with the verified download (directory,
    /// AppImage or deb) and resolves when it is ready for a restart.
    pub async fn install_update(path: String) -> Result<InstallResult, String> {
        update::install(&path).await
    }

    /// Restarts the app into the installed version (or quits after scheduling
    /// the replaced AppImage to start).
    pub fn restart_update() -> Result<(), String> {
        update::restart()
    }
}

#[cfg(test)]
mod notice_tests {
    use super::THIRD_PARTY_NOTICES;

    #[test]
    fn the_notice_lists_the_bundled_third_parties() {
        for component in ["mihomo", "clash-verge-rev", "tauri-plugin-mihomo", "MUI", "MIT"] {
            assert!(THIRD_PARTY_NOTICES.contains(component), "missing {component}");
        }
    }
}

/// `SSL_CERT_FILE` and `SSL_CERT_DIR` are process-wide; tests that redirect them
/// take this lock so they never run beside each other.
#[cfg(test)]
pub(crate) fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ENV.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// What the TSX imports from `clash-verge-native`.
#[native_module("clash-verge-native")]
fn native(registry: &mut Registry) {
    registry.module::<Native>();
}
