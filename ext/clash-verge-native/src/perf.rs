//! Env-gated startup and scroll timing lines (`CLASH_VERGE_PERF=1`).
//!
//! The lines go through the `js` log target so the release logger keeps them
//! in `app.log` with the app's own `console.info` marks. They share the same
//! absolute epoch milliseconds as the harness's launch and frame timestamps.

#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

/// The `CLASH_VERGE_PERF` experiment mode (empty when unset).
#[cfg(not(target_arch = "wasm32"))]
pub fn mode() -> String {
    std::env::var("CLASH_VERGE_PERF").unwrap_or_default()
}

/// Always empty on the web target.
#[cfg(target_arch = "wasm32")]
pub fn mode() -> String {
    String::new()
}

/// Whether `CLASH_VERGE_PERF` asks for timing lines or an experiment toggle.
#[cfg(not(target_arch = "wasm32"))]
pub fn enabled() -> bool {
    !matches!(mode().as_str(), "" | "0" | "false")
}

/// Always false on the web target.
#[cfg(target_arch = "wasm32")]
pub fn enabled() -> bool {
    false
}

/// Logs one timing milestone with its absolute epoch milliseconds.
pub fn mark(name: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    if enabled() {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis())
            .unwrap_or_default();
        log::info!(target: "js", "[perf] {name} epoch={epoch}");
    }
    #[cfg(target_arch = "wasm32")]
    let _ = name;
}
