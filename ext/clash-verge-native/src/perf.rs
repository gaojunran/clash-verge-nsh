//! Env-gated startup and scroll timing lines (`CLASH_VERGE_PERF=1`).
//!
//! The lines go through the `js` log target so the release logger keeps them
//! in `app.log` with the app's own `console.info` marks. They share the same
//! absolute epoch milliseconds as the harness's launch and frame timestamps.

#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

/// Whether `CLASH_VERGE_PERF=1` asks for timing lines.
#[cfg(not(target_arch = "wasm32"))]
pub fn enabled() -> bool {
    std::env::var_os("CLASH_VERGE_PERF").is_some_and(|value| value == "1")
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
