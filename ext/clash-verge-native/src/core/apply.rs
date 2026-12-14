//! P2-C: giving the running core a new config without dropping its connections.
//!
//! `PUT /configs?force=true` makes mihomo rebuild everything from the file while its
//! listener stays up (`src-tauri/src/core/manager/config.rs:467`). Only a core that
//! refuses the file is stopped and started again — the caller decides that, because it is
//! the one that knows how expensive a restart is to the user.

use std::{path::Path, time::Duration};

const RELOAD_TIMEOUT: Duration = Duration::from_secs(5);
const CONFIGS_URL: &str = "http://localhost/configs?force=true";

/// Loads `config` into the core that serves `client`.
pub async fn reload(client: &reqwest::Client, config: &Path) -> Result<(), String> {
    let body = serde_json::json!({ "path": config.to_string_lossy() });
    client
        .put(CONFIGS_URL)
        .timeout(RELOAD_TIMEOUT)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|error| format!("the core did not accept the config: {error}"))?
        .error_for_status()
        .map_err(|error| format!("the core refused the config: {error}"))?;
    Ok(())
}
