//! P4 batch 1: the privileged helper service and the app-side client.
//!
//! The service is a separate binary in this crate (`clash-verge-nsh-service`, built
//! with `--features server`). It reuses `clash_verge_service_ipc`'s wire types, protocol
//! constants and `CoreExecutionGuard`, but owns unique paths under the
//! `clash-verge-nsh-service` name so it can never touch an installed upstream
//! `clash-verge-service` (`docs/service.md`).
//!
//! The client half is always linked into the native app; the web target keeps the
//! same signatures in `web.rs` so the settings page compiles there too.

use nsh_core::prelude::JsObject;

#[cfg(not(target_arch = "wasm32"))]
pub mod paths;
#[cfg(windows)]
pub mod windows;
#[cfg(not(target_arch = "wasm32"))]
pub mod protocol;

#[cfg(not(target_arch = "wasm32"))]
pub use paths::{
    RUNTIME_DIR, SERVICE_SLUG, SOCKET_PATH, STATE_DIR, UNIT_NAME, UNIT_PATH, ServicePaths,
};
#[cfg(not(target_arch = "wasm32"))]
pub use protocol::{Response, protocol_info};

/// What the settings page shows for the privileged service (`serviceStatus()`).
#[derive(Debug, Clone, JsObject)]
pub struct ServiceStatus {
    /// `"notInstalled"`, `"installed"` or `"versionMismatch"`.
    pub state: String,
    /// The build version the service answered with; "" when it did not answer.
    pub version: String,
    /// `"<epoch>.<revision>"` the service answered with; "" when it did not answer.
    pub protocol: String,
    /// A sentence explaining a non-installed state or a failed probe; "" when installed.
    pub detail: String,
}

/// What the settings page shows for automatic core recovery (`serviceRecovery()`).
#[derive(Debug, Clone, JsObject)]
pub struct ServiceRecovery {
    /// Whether the service is installed and answered `/status`.
    pub available: bool,
    /// Whether the persisted desired state says the core should be running.
    pub desired_running: bool,
    /// Unix seconds of the last desired-state restore; 0 when none happened yet.
    pub last_recovery_at: u64,
    /// Persistence error or probe detail; "" when healthy.
    pub detail: String,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{
    core_start_via_service, core_stop_via_service, install_service, service_recovery,
    service_status, uninstall_service,
};

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{
    core_start_via_service, core_stop_via_service, install_service, service_recovery,
    service_status, uninstall_service,
};

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod auth;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod core;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod desired;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod install;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod runtime;
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
pub mod server;
