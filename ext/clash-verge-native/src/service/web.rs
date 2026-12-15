//! Web target stand-ins for the privileged service calls (`docs/service.md`).
//!
//! The web build is the screenshot path and has no systemd, sockets or root
//! helper: it answers the same signatures and refuses actions in one sentence.

use super::{ServiceRecovery, ServiceStatus};

const NO_SERVICE: &str =
    "the privileged service needs a native target: the web build has no system service";

pub async fn service_status() -> ServiceStatus {
    ServiceStatus {
        state: "notInstalled".into(),
        version: String::new(),
        protocol: String::new(),
        detail: String::new(),
    }
}

pub async fn service_recovery() -> ServiceRecovery {
    ServiceRecovery {
        available: false,
        desired_running: false,
        last_recovery_at: 0,
        detail: String::new(),
    }
}

pub async fn install_service() -> Result<(), String> {
    Err(NO_SERVICE.into())
}

pub async fn uninstall_service() -> Result<(), String> {
    Err(NO_SERVICE.into())
}

pub async fn core_start_via_service() -> Result<(), String> {
    Err(NO_SERVICE.into())
}

pub async fn core_stop_via_service() -> Result<(), String> {
    Err(NO_SERVICE.into())
}
