//! What the web target answers for the system switches and system info.
//!
//! The web build is the screenshot path and has no OS settings to write
//! (`docs/p2-runtime.md` R1). Both functions keep the native signature and
//! refuse in one sentence, so the settings page has a single call shape.

use super::SystemInfo;

const NO_SYSTEM: &str =
    "system integration needs a native target: the web build has no OS proxy or autostart";

pub fn system_info() -> SystemInfo {
    SystemInfo::default()
}

pub async fn enable_system_proxy(_enabled: bool) -> Result<(), String> {
    Err(NO_SYSTEM.into())
}

pub async fn enable_auto_launch(_enabled: bool) -> Result<(), String> {
    Err(NO_SYSTEM.into())
}

/// The web build has no OS proxy to guard; the switch still persists.
pub fn start_proxy_guard() {}

pub fn wake_proxy_guard() {}

pub async fn enable_tun_mode(_enabled: bool) -> Result<(), String> {
    Err(NO_SYSTEM.into())
}
