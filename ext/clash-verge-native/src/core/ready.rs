//! P2-C: readiness, asked the way the app will ask it afterwards.
//!
//! The probe is mihomo's own `GET /version` (`src-tauri/src/core/manager/state.rs:320`):
//! 30 tries 100 ms apart, 400 ms each. A core that answers it has its API socket open and
//! will answer everything else, so "started" needs no second definition.

use std::{path::Path, time::Duration};

use serde_json::Value;

const ATTEMPTS: usize = 30;
const INTERVAL: Duration = Duration::from_millis(100);
const PROBE_TIMEOUT: Duration = Duration::from_millis(400);
const VERSION_URL: &str = "http://localhost/version";

/// A client that talks to the core over its own IPC path and nothing else: no TCP port,
/// no proxy, no secret (`docs/p2-runtime.md` §1.5).
pub fn client(ipc: &Path) -> Result<reqwest::Client, String> {
    #[cfg(unix)]
    let builder = reqwest::Client::builder()
        .no_proxy()
        .unix_socket(ipc.to_path_buf());
    #[cfg(windows)]
    let builder = reqwest::Client::builder()
        .no_proxy()
        .windows_named_pipe(ipc.to_path_buf());
    builder
        .build()
        .map_err(|error| format!("no client for the core: {error}"))
}

/// Waits for the core to answer, and resolves with the version it reports.
pub async fn wait(client: &reqwest::Client) -> Result<String, String> {
    let mut last = String::from("no answer");
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(INTERVAL).await;
        }
        match version(client).await {
            Ok(version) => return Ok(version),
            Err(error) => last = error,
        }
    }
    Err(format!(
        "the core did not answer on its socket within {}ms: {last}",
        (ATTEMPTS as u64) * INTERVAL.as_millis() as u64
    ))
}

/// The version the core reports, from `{"meta":true,"version":"v1.19.30"}`.
async fn version(client: &reqwest::Client) -> Result<String, String> {
    let response = client
        .get(VERSION_URL)
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let body = response
        .error_for_status()
        .map_err(|error| error.to_string())?
        .text()
        .await
        .map_err(|error| error.to_string())?;
    let value: Value = serde_json::from_str(&body).map_err(|error| format!("{body}: {error}"))?;
    value
        .get("version")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("no version in {body}"))
}
