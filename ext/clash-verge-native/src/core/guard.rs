//! P2-C: the system-wide right to run a core (`docs/p2-runtime.md` §1.4, table row b).
//!
//! The lock is the Service's own (`clash_verge_service_ipc::execution`), so this client,
//! the Tauri one and an installed Service cannot run two cores at once. Taking it is the
//! first thing a start does, and giving it back waits for the OS to confirm the process is
//! gone — a failed start can therefore not leave the machine believing a core is running.
//!
//! A refusal is the one case the user has to act on, so it says who holds the core rather
//! than only that someone does (`docs/p2-runtime.md` R3).

use clash_verge_service_ipc::execution::CoreExecutionGuard;

/// The one sentence the shell shows when something else holds the core. `reserve_sidecar`
/// refuses for two reasons that mean the same thing to a user: another client (or the
/// service) holds the lock, or a `verge-mihomo` an earlier crash left behind still runs.
/// Neither is ours to kill — that process may be the Tauri app's core, or the service's,
/// and stopping it would take down a client that is running fine.
const OCCUPIED: &str = "another client or the service is already running the core";

/// The executables the library's own availability check refuses over
/// (`execution.rs`'s `require_no_unix_core_processes`): a core binary, its alpha build
/// (`verge-mihomo-alpha`, which the prefix already covers), and a service helper left
/// without IPC.
const HOLDER_NAMES: [&str; 2] = ["verge-mihomo", "clash-verge-service"];

/// Takes the right to run a core.
pub async fn reserve() -> Result<CoreExecutionGuard, String> {
    match clash_verge_service_ipc::execution::reserve_sidecar().await {
        Ok(guard) => Ok(guard),
        Err(error) => {
            eprintln!("core: could not reserve core execution: {error:#}");
            Err(occupied())
        }
    }
}

/// The refusal, naming what holds the core when the OS will say: a user can quit that
/// client, which is the only safe way out (the process may not be this app's).
fn occupied() -> String {
    let whose =
        "that process may belong to the Tauri app or to the service, which would lose its core";
    let holders = holders();
    if holders.is_empty() {
        return format!("{OCCUPIED}; it is not stopped for you: {whose}");
    }
    format!(
        "{OCCUPIED} ({}). It is not stopped for you: {whose}. Quit that client, or stop the process \
         yourself.",
        holders.join(", ")
    )
}

/// Whoever else is running a core, as `<name> (PID <pid>)`, oldest first. The library's own
/// availability check reads the same `ps` list; this keeps the names it looks for.
#[cfg(unix)]
fn holders() -> Vec<String> {
    let output = std::process::Command::new("ps")
        .args(["-axo", "pid=,comm="])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    let listing = String::from_utf8_lossy(&output.stdout);
    let mut holders = Vec::new();
    for line in listing.lines() {
        let mut fields = line.split_whitespace();
        let (Some(pid), Some(command)) = (fields.next(), fields.next()) else {
            continue;
        };
        // A truncated `comm` (`verge-mihomo-al`) is still one of ours to refuse over.
        let name = std::path::Path::new(command.trim())
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if HOLDER_NAMES.iter().any(|holder| name.starts_with(holder)) {
            holders.push(format!("{name} (PID {pid})"));
        }
    }
    holders
}

/// Windows names the pipe's holders through the service, not through a process list: the
/// sentence stays the general one there (`execution.rs`'s own Windows fallback).
#[cfg(not(unix))]
fn holders() -> Vec<String> {
    Vec::new()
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

#[cfg(test)]
mod tests {
    use super::occupied;

    /// Whatever this machine is running, the refusal says why this app will not stop the
    /// other core: it may be the Tauri app's or the service's. A user who reads `pkill`
    /// into it would take down a client that is working.
    #[test]
    fn a_refusal_says_why_it_will_not_kill_the_other_core() {
        let sentence = occupied();
        assert!(
            sentence.contains("another client or the service"),
            "{sentence}"
        );
        assert!(sentence.contains("not stopped for you"), "{sentence}");
        assert!(
            sentence.contains("Tauri") && sentence.contains("service"),
            "it says whose the other core may be: {sentence}"
        );
    }
}
