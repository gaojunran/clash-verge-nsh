//! Checking for a newer release from the `latest.json` manifest
//! (`docs/p5-packaging.md` §3). The manifest URL and release page template come
//! from `nsh.json` (`update.manifest`, `update.releasePage`), with
//! `NSH_UPDATE_URL` overriding the manifest at run time for local verification.
//!
//! The check only reads the signed-release manifest's `version`/`notes`; it
//! never installs anything, so the user is sent to the release page.

use nsh_core::prelude::JsObject;

/// A newer release found by `checkUpdate()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, JsObject)]
pub struct UpdateInfo {
    /// The version this build runs (`nsh.json`'s `version`).
    pub current: String,
    /// The newer version the manifest offers.
    pub latest: String,
    /// Release notes from the manifest; empty when it has none.
    pub notes: String,
    /// The release page URL for `latest`.
    pub url: String,
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::{sync::Arc, time::Duration};

    use serde::Deserialize;

    use super::UpdateInfo;

    const NSH_JSON: &str = include_str!("../../../nsh.json");
    const DEFAULT_MANIFEST: &str =
        "https://github.com/gaojunran/clash-verge-nsh/releases/latest/download/latest.json";
    const DEFAULT_RELEASE_PAGE: &str =
        "https://github.com/gaojunran/clash-verge-nsh/releases/tag/v{version}";
    const TIMEOUT: Duration = Duration::from_secs(15);
    const MAX_MANIFEST_BYTES: usize = 256 * 1024;

    #[derive(Debug, Deserialize)]
    struct Manifest {
        version: String,
        #[serde(default)]
        notes: Option<String>,
    }

    struct Settings {
        current: String,
        manifest: String,
        release_page: String,
    }

    fn settings() -> Settings {
        let parsed: serde_json::Value = serde_json::from_str(NSH_JSON).unwrap_or_default();
        let update = parsed.get("update");
        let from_json = |key: &str| {
            update
                .and_then(|value| value.get(key))
                .and_then(|value| value.as_str())
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
        };
        let manifest = std::env::var("NSH_UPDATE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| from_json("manifest"))
            .unwrap_or_else(|| DEFAULT_MANIFEST.to_owned());
        let release_page = from_json("releasePage")
            .unwrap_or_else(|| DEFAULT_RELEASE_PAGE.to_owned());
        let current = parsed
            .get("version")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
        Settings {
            current,
            manifest,
            release_page,
        }
    }

    pub async fn check() -> Result<Option<UpdateInfo>, String> {
        let settings = settings();
        check_at(
            &settings.current,
            &settings.manifest,
            &settings.release_page,
        )
        .await
    }

    async fn check_at(
        current: &str,
        manifest_url: &str,
        release_page_template: &str,
    ) -> Result<Option<UpdateInfo>, String> {
        validate_url(manifest_url)?;
        let response = client()?
            .get(manifest_url)
            .timeout(TIMEOUT)
            .send()
            .await
            .map_err(|error| format!("{manifest_url}: {error}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "{manifest_url}: HTTP {}",
                response.status().as_u16()
            ));
        }
        let body = response
            .bytes()
            .await
            .map_err(|error| format!("{manifest_url}: {error}"))?;
        if body.len() > MAX_MANIFEST_BYTES {
            return Err(format!("{manifest_url}: update manifest is too large"));
        }
        let manifest: Manifest = serde_json::from_slice(&body)
            .map_err(|error| format!("{manifest_url}: invalid update manifest: {error}"))?;
        let latest = manifest
            .version
            .trim()
            .strip_prefix('v')
            .unwrap_or(manifest.version.trim());
        let latest_version = semver::Version::parse(latest)
            .map_err(|error| format!("{manifest_url}: invalid version {latest:?}: {error}"))?;
        let current_version = semver::Version::parse(current.trim().strip_prefix('v').unwrap_or(current.trim()))
            .map_err(|error| format!("invalid current version {current:?}: {error}"))?;
        if latest_version <= current_version {
            return Ok(None);
        }
        Ok(Some(UpdateInfo {
            current: current.to_owned(),
            latest: latest.to_owned(),
            notes: manifest.notes.unwrap_or_default(),
            url: release_page_template.replace("{version}", latest),
        }))
    }

    fn validate_url(url: &str) -> Result<(), String> {
        let parsed = url::Url::parse(url).map_err(|error| format!("invalid update URL {url:?}: {error}"))?;
        match parsed.scheme() {
            "https" => Ok(()),
            "http" if is_loopback(&parsed) => Ok(()),
            "http" => Err(format!(
                "update manifest {url:?} must use HTTPS (plain HTTP is only allowed on loopback)"
            )),
            scheme => Err(format!("update manifest {url:?} has unsupported scheme {scheme}")),
        }
    }

    fn is_loopback(url: &url::Url) -> bool {
        match url.host_str() {
            Some("localhost") | Some("127.0.0.1") | Some("[::1]") | Some("::1") => true,
            _ => false,
        }
    }

    /// The static `webpki-roots` trust store, never the system CA bundle, so the
    /// check works in minimal chroots and on machines without `ca-certificates`.
    fn client() -> Result<reqwest::Client, String> {
        let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| format!("update check: TLS configuration: {error}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .no_proxy()
            .connect_timeout(Duration::from_secs(8))
            .timeout(TIMEOUT)
            .user_agent(concat!("clash-verge-nsh/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| format!("update check: cannot build HTTPS client: {error}"))
    }

    #[cfg(test)]
    mod tests {
        use super::{check_at, validate_url};
        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::TcpListener,
        };

        async fn serve_once(status: &str, body: &str) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a listener");
            let address = listener.local_addr().expect("an address");
            let status = status.to_owned();
            let body = body.to_owned();
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let mut request = [0u8; 2048];
                    let _ = stream.read(&mut request).await;
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                }
            });
            format!("http://{address}/latest.json")
        }

        #[tokio::test]
        async fn a_newer_manifest_returns_version_notes_and_release_page() {
            let url = serve_once(
                "200 OK",
                r#"{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"0.2.0","notes":"Faster startup","platforms":{}}"#,
            )
            .await;
            let found = check_at(
                "0.1.0",
                &url,
                "https://example.com/releases/tag/v{version}",
            )
            .await
            .expect("the check succeeds")
            .expect("an update");
            assert_eq!(found.current, "0.1.0");
            assert_eq!(found.latest, "0.2.0");
            assert_eq!(found.notes, "Faster startup");
            assert_eq!(found.url, "https://example.com/releases/tag/v0.2.0");
        }

        #[tokio::test]
        async fn the_same_or_older_version_is_up_to_date() {
            for version in ["0.1.0", "0.0.9"] {
                let url = serve_once(
                    "200 OK",
                    &format!(r#"{{"id":"app","version":"{version}","platforms":{{}}}}"#),
                )
                .await;
                assert!(
                    check_at("0.1.0", &url, "https://example.com/v{version}")
                        .await
                        .expect("the check succeeds")
                        .is_none(),
                    "version {version} was offered"
                );
            }
        }

        #[tokio::test]
        async fn a_server_error_and_bad_manifest_are_reported_as_errors() {
            let url = serve_once("500 Internal Server Error", "oops").await;
            let error = check_at("0.1.0", &url, "https://example.com/v{version}")
                .await
                .expect_err("HTTP 500 is an error");
            assert!(error.contains("HTTP 500"), "{error}");

            let url = serve_once("200 OK", "not json").await;
            let error = check_at("0.1.0", &url, "https://example.com/v{version}")
                .await
                .expect_err("invalid JSON is an error");
            assert!(error.contains("invalid update manifest"), "{error}");

            let url = serve_once("200 OK", r#"{"version":"not-a-version"}"#).await;
            let error = check_at("0.1.0", &url, "https://example.com/v{version}")
                .await
                .expect_err("invalid semver is an error");
            assert!(error.contains("invalid version"), "{error}");
        }

        #[tokio::test]
        async fn a_refused_connection_is_an_error() {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
            let address = listener.local_addr().expect("an address");
            drop(listener);
            let url = format!("http://{address}/latest.json");
            let error = check_at("0.1.0", &url, "https://example.com/v{version}")
                .await
                .expect_err("a refused connection is an error");
            assert!(!error.is_empty());
        }

        #[test]
        fn plain_http_is_only_allowed_on_loopback() {
            assert!(validate_url("https://github.com/owner/repo/releases/latest/download/latest.json").is_ok());
            assert!(validate_url("http://127.0.0.1:8080/latest.json").is_ok());
            assert!(validate_url("http://localhost/latest.json").is_ok());
            assert!(validate_url("http://example.com/latest.json").is_err());
            assert!(validate_url("file:///tmp/latest.json").is_err());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::check;

#[cfg(target_arch = "wasm32")]
pub async fn check() -> Result<Option<UpdateInfo>, String> {
    Err("the update check needs a native target: the web build has no network".into())
}
