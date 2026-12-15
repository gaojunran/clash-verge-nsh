//! P3 system integration: the OS system proxy switch and Linux login autostart.
//!
//! The proxy switch drives upstream's `sysproxy` crate for the global HTTP/HTTPS/SOCKS
//! proxy only; PAC, the proxy guard and the service/TUN lifecycle stay out of this
//! increment (`docs/system.md`). Autostart writes the freedesktop entry under
//! `$XDG_CONFIG_HOME/autostart` (falling back to `~/.config/autostart`) on Linux;
//! macOS and Windows would need upstream's `tauri-plugin-autostart`/`auto-launch`
//! dependency, which this crate does not declare.

#[cfg(not(target_arch = "wasm32"))]
mod autostart;
#[cfg(not(target_arch = "wasm32"))]
mod proxy;

#[cfg(not(target_arch = "wasm32"))]
pub use proxy::{enable_system_proxy, start_proxy_guard, sync_system_proxy, wake_proxy_guard};

#[cfg(not(target_arch = "wasm32"))]
pub async fn enable_auto_launch(enabled: bool) -> Result<(), String> {
    autostart::enable(crate::store::config(), enabled).await
}

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{enable_auto_launch, enable_system_proxy, start_proxy_guard, wake_proxy_guard};
