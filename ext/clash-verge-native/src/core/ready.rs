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
///
/// It also trusts no certificate, and that is what makes it build at all where the machine
/// has no CA store (a minimal container, a chroot): `reqwest` builds its TLS configuration
/// eagerly and fails with `No CA certificates were loaded from the system`. This client
/// speaks plain HTTP to a unix socket, so the honest configuration is the one with no
/// trust anchors — a core that answered over TLS is not something this client could reach.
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
        .tls_certs_only(std::iter::empty::<reqwest::Certificate>())
        .build()
        .map_err(|error| format!("no client for the core at {}: {error}", ipc.display()))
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    /// `SSL_CERT_FILE` and `SSL_CERT_DIR` are process-wide, so tests that set them must not
    /// run beside each other.
    static ENV: Mutex<()> = Mutex::new(());

    /// The client that talks to the core has to build where the machine has no trust store:
    /// `reqwest` builds its TLS configuration eagerly and refuses with `No CA certificates
    /// were loaded from the system`, and the core — plain HTTP over a unix socket, no
    /// certificate anywhere — would then never start. A minimal container and a chroot are
    /// both that machine; `scripts/native-shot.sh` is one, which is where this came from.
    ///
    /// Both variables are redirected, because `rustls-native-certs` prefers `SSL_CERT_DIR`
    /// when it is set: emptying only the file still leaves the real bundle behind it.
    #[test]
    fn the_core_client_builds_without_a_system_trust_store() {
        let _guard = ENV.lock().unwrap_or_else(|poison| poison.into_inner());
        let empty_dir = tempfile::tempdir().expect("an empty directory");
        let empty_file = tempfile::NamedTempFile::new().expect("an empty file");
        let previous = (
            std::env::var_os("SSL_CERT_FILE"),
            std::env::var_os("SSL_CERT_DIR"),
        );
        unsafe {
            std::env::set_var("SSL_CERT_FILE", empty_file.path());
            std::env::set_var("SSL_CERT_DIR", empty_dir.path());
        }

        let unrooted = reqwest::Client::builder().no_proxy().build();
        let built = super::client(std::path::Path::new("/tmp/nonexistent.sock"));

        unsafe {
            match previous.0 {
                Some(value) => std::env::set_var("SSL_CERT_FILE", value),
                None => std::env::remove_var("SSL_CERT_FILE"),
            }
            match previous.1 {
                Some(value) => std::env::set_var("SSL_CERT_DIR", value),
                None => std::env::remove_var("SSL_CERT_DIR"),
            }
        }

        assert!(
            unrooted.is_err(),
            "the experiment means nothing unless a plain client fails here"
        );
        built.expect("the core's client needs no trust anchors");
    }
}
