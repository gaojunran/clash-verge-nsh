//! The mihomo core: which binary the app runs (`docs/p2-runtime.md` §2 C0) and the
//! single process it runs it in (P2-C).
//!
//! C0 resolves a binary — `NSH_CLASH_CORE`, then `<home>/core/<clash core>`, then
//! `PATH` — and can install a release into that directory. P2-C owns the process:
//! the system-wide execution lock, the spawn, the readiness probe on the core's own
//! socket, the log ring, and the config reload that falls back to a restart.
//!
//! The web target has no processes, sockets or files (`docs/p2-runtime.md` R1), so
//! everything but the status type lives behind `cfg`, with `web` answering the same
//! calls the way a target without a core can.

use nsh_core::prelude::JsObject;

/// What the shell shows about the core (`coreStatus()`).
#[derive(Debug, Clone, JsObject)]
pub struct CoreStatus {
    /// `"sidecar"` or `"service"` while the core runs, `"notRunning"` otherwise.
    pub mode: String,
    /// The core process; 0 while nothing runs.
    pub pid: u32,
    /// Unix seconds at which this core started; 0 while nothing runs.
    pub since: u64,
    /// The version the core answered on its socket; "" until it answered once.
    pub version: String,
    /// Why the last start attempt failed, as a sentence the shell can show; "" when it
    /// worked. Kept after a stop so the panel can still say what went wrong.
    pub last_error: String,
}

/// One structured line of the core's output (`coreLogs()`): the logrus fields
/// `time`, `level`, `msg`, and the category `kind` the shell filters by.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct LogEntry {
    /// The RFC 3339 time the core wrote, or "" for a line without one.
    pub time: String,
    /// `debug`, `info`, `warning`, `error`, `fatal`, `silent`, or `unknown`.
    pub level: String,
    /// The parsed `msg`, or the whole line when it is not a logrus line.
    pub msg: String,
    /// `connection`, `proxy`, `rule`, `dns`, `core` or `other`.
    pub kind: String,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod apply;
#[cfg(not(target_arch = "wasm32"))]
mod bundled;
#[cfg(not(target_arch = "wasm32"))]
mod binary;
#[cfg(not(target_arch = "wasm32"))]
mod download;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod guard;
#[cfg(not(target_arch = "wasm32"))]
mod logs;
#[cfg(not(target_arch = "wasm32"))]
mod manager;
#[cfg(not(target_arch = "wasm32"))]
mod mihomo_asset;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod ready;
#[cfg(not(target_arch = "wasm32"))]
mod spawn;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub use manager::{
    download, logs, path, reload, restart, resume_tun, start, status, stop, version,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use manager::{ipc_path, start_service_explicit, start_sidecar_explicit};
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use manager::reset_for_tests;
#[cfg(target_arch = "wasm32")]
pub use web::{
    download, logs, path, reload, restart, resume_tun, start, status, stop, version,
};
