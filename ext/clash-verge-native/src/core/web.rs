//! What the web target answers for the core.
//!
//! The web build is the screenshot path (`mise run screenshot`), and a core needs a
//! process, a socket and a writable directory — none of which exists there
//! (`docs/p2-runtime.md` R1). Every function here has the native one's signature, so TSX
//! has a single call shape, and the ones that cannot work say why in one sentence.

use super::{CoreStatus, LogEntry};

const NO_CORE: &str = "the core needs a native target: the web build cannot run a process";

fn not_running() -> CoreStatus {
    CoreStatus {
        mode: "notRunning".into(),
        pid: 0,
        since: 0,
        version: String::new(),
        last_error: String::new(),
    }
}

pub fn status() -> CoreStatus {
    not_running()
}

pub async fn start() -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn resume_tun() -> Result<(), String> {
    Ok(())
}

pub async fn stop() -> Result<(), String> {
    Ok(())
}

pub async fn restart() -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn reload() -> Result<(), String> {
    Err(NO_CORE.into())
}

pub fn logs() -> Vec<LogEntry> {
    Vec::new()
}

pub fn path() -> String {
    String::new()
}

pub async fn version() -> Result<String, String> {
    Err(NO_CORE.into())
}

pub async fn download() -> Result<String, String> {
    Err(NO_CORE.into())
}
