//! P2-C: the system-wide right to run a core (`docs/p2-runtime.md` §1.4, table row b).
//!
//! The lock is the Service's own (`clash_verge_service_ipc::execution`), so this client,
//! the Tauri one and an installed Service cannot run two cores at once. Taking it is the
//! first thing a start does, and giving it back waits for the OS to confirm the process is
//! gone — a failed start can therefore not leave the machine believing a core is running.

use clash_verge_service_ipc::execution::CoreExecutionGuard;

/// The one sentence the shell shows when something else holds the core. `reserve_sidecar`
/// refuses for two reasons that mean the same thing to a user: another client (or the
/// service) holds the lock, or a `verge-mihomo` an earlier crash left behind still runs.
const OCCUPIED: &str = "another client or the service is already running the core";

/// Takes the right to run a core.
pub async fn reserve() -> Result<CoreExecutionGuard, String> {
    match clash_verge_service_ipc::execution::reserve_sidecar().await {
        Ok(guard) => Ok(guard),
        Err(error) => {
            // The detail stays in the log: it names processes the shell cannot act on.
            eprintln!("core: could not reserve core execution: {error:#}");
            Err(OCCUPIED.into())
        }
    }
}

/// Gives the right up once `pid` has exited, however that happened
/// (`src/execution.rs:79`: a kill and an event cannot be trusted to arrive in order).
pub fn release_after_exit(
    guard: CoreExecutionGuard,
    pid: u32,
    terminated: tokio::sync::oneshot::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    guard.release_after_exit(pid, terminated)
}

/// Whether anything on this machine holds the right to run a core. Only the acceptance
/// test needs it: the shell learns what it needs from `status()`.
#[cfg(test)]
pub fn is_held() -> Result<bool, String> {
    CoreExecutionGuard::is_held().map_err(|error| format!("{error:#}"))
}
