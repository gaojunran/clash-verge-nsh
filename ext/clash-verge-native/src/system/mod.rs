//! P3 system integration: the OS system proxy switch, Linux login autostart and
//! the machine's own system information.
//!
//! The proxy switch drives upstream's `sysproxy` crate for the global HTTP/HTTPS/SOCKS
//! proxy only; PAC, the proxy guard and the service/TUN lifecycle stay out of this
//! increment (`docs/system.md`). Autostart writes the freedesktop entry under
//! `$XDG_CONFIG_HOME/autostart` (falling back to `~/.config/autostart`) on Linux;
//! macOS and Windows would need upstream's `tauri-plugin-autostart`/`auto-launch`
//! dependency, which this crate does not declare.

use nsh_core::prelude::JsObject;

/// What the home page's system card shows (`systemInfo()`).
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct SystemInfo {
    /// Distribution name and version (e.g. `Ubuntu 22.04 LTS`).
    pub os: String,
    /// Kernel release (`/proc/sys/kernel/osrelease`).
    pub kernel: String,
    /// CPU architecture (`std::env::consts::ARCH`).
    pub arch: String,
    /// Memory in use, in bytes.
    pub memory_used: u64,
    /// Total memory, in bytes.
    pub memory_total: u64,
    /// Seconds since the machine booted (`/proc/uptime`).
    pub uptime: u64,
}

#[cfg(not(target_arch = "wasm32"))]
mod autostart;
#[cfg(not(target_arch = "wasm32"))]
mod info;
#[cfg(not(target_arch = "wasm32"))]
mod proxy;

#[cfg(not(target_arch = "wasm32"))]
pub use info::system_info;
#[cfg(not(target_arch = "wasm32"))]
pub use proxy::{
    enable_system_proxy, set_system_proxy_bypass, set_system_proxy_mode, start_proxy_guard,
    sync_system_proxy, system_proxy_default_bypass, wake_proxy_guard,
};

#[cfg(not(target_arch = "wasm32"))]
pub async fn enable_auto_launch(enabled: bool) -> Result<(), String> {
    autostart::enable(crate::store::config(), enabled).await
}

/// Turns TUN mode on or off through the same store transaction `patchVerge` uses:
/// it edits the TUN section, renders the runtime config, switches the running core
/// between sidecar and service, and rolls back on failure.
#[cfg(not(target_arch = "wasm32"))]
pub async fn enable_tun_mode(enabled: bool) -> Result<(), String> {
    let patch = crate::store::verge::IVerge {
        enable_tun_mode: Some(enabled),
        ..Default::default()
    };
    crate::store::apply::patch_verge(crate::store::config(), &patch)
        .await
        .map(|_| ())
}

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{
    enable_auto_launch, enable_system_proxy, enable_tun_mode, set_system_proxy_bypass,
    set_system_proxy_mode, start_proxy_guard, system_info, system_proxy_default_bypass,
    wake_proxy_guard,
};
