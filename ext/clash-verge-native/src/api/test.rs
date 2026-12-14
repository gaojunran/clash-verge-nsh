//! The tests page's backend: website connectivity through the core's mixed port
//! and a concurrent latency measurement for every node of a group (or all groups).
//!
//! Website probes dial mihomo's mixed port directly (that is the proxy the app
//! runs), read the HTTP status of a `HEAD` request and time the whole exchange.
//! TLS uses the static `webpki-roots` trust store rather than the system's CA
//! bundle, so the same test works inside the minimal screenshot chroot and on a
//! fresh machine without certificate setup.

use std::{
    collections::HashSet,
    sync::Arc,
    time::Duration,
};

use clash_verge_proxy_view::{
    ProxyGroupView, ProxyMemberRef, ProxyNodeSource, ProxyViewV1,
};
use futures_util::{StreamExt, stream};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::Instant,
};
use url::Url;

use super::{NodeDelay, SiteTestResult};
use crate::{mihomo, store};

/// Upstream's `test_delay` budget (`src-tauri/src/feat/clash.rs:124`).
const TEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How many nodes a group measurement asks the core at once: bounded so a
/// subscription with hundreds of nodes does not flood the core or the test URL.
const CONCURRENCY: usize = 8;
/// A `HEAD` reply header fits far inside this; a server that keeps streaming
/// without ending its headers is cut off here instead of filling memory.
const MAX_HEAD: usize = 16 * 1024;

/// The pieces of a parsed probe URL the socket code needs.
#[derive(Debug, PartialEq, Eq)]
struct Target {
    https: bool,
    host: String,
    port: u16,
    /// `Host` header: `host`, or `host:port` when the URL names a port.
    host_header: String,
    /// Request path as sent to an HTTPS server (`/path?query`).
    path: String,
    /// Absolute URL for an HTTP proxy request (`http://host/path?query`).
    absolute: String,
}

fn parse_target(input: &str) -> Result<Target, String> {
    let parsed = Url::parse(input).map_err(|error| format!("invalid URL: {error}"))?;
    let https = match parsed.scheme() {
        "http" => false,
        "https" => true,
        scheme => return Err(format!("unsupported URL scheme: {scheme}")),
    };
    let host = parsed
        .host_str()
        .filter(|host| !host.is_empty())
        .ok_or_else(|| "invalid URL: no host".to_owned())?
        .to_owned();
    let port = parsed.port().unwrap_or(if https { 443 } else { 80 });
    let path = match parsed.query() {
        Some(query) => format!(
            "{}?{query}",
            if parsed.path().is_empty() { "/" } else { parsed.path() }
        ),
        None => {
            if parsed.path().is_empty() {
                "/".to_owned()
            } else {
                parsed.path().to_owned()
            }
        }
    };
    let host_header = if parsed.port().is_some() {
        format!("{host}:{port}")
    } else {
        host.clone()
    };
    let mut absolute = parsed;
    absolute.set_fragment(None);
    Ok(Target {
        https,
        host,
        port,
        host_header,
        path,
        absolute: absolute.to_string(),
    })
}

/// The static-rooted TLS client upstream builds (`utils/network.rs:53`): rustls
/// with the aws-lc-rs provider and `webpki-roots`, never the system CA bundle.
fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("TLS configuration: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Reads until the end of the response headers (or EOF), bounded by [`MAX_HEAD`].
async fn read_head<R: AsyncRead + Unpin>(stream: &mut R) -> Result<Vec<u8>, String> {
    let mut head = Vec::new();
    let mut buffer = [0u8; 1024];
    while head.len() < MAX_HEAD {
        let read = stream
            .read(&mut buffer)
            .await
            .map_err(|error| format!("read failed: {error}"))?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&buffer[..read]);
        if head.windows(4).any(|window| window == b"\r\n\r\n")
            || head.windows(2).any(|window| window == b"\n\n")
        {
            break;
        }
    }
    if head.is_empty() {
        return Err("the server closed the connection without a reply".to_owned());
    }
    Ok(head)
}

/// The status code of an HTTP response head, or `None` when the first line is
/// not an HTTP status line.
fn parse_status_code(head: &[u8]) -> Option<u16> {
    let line = head.split(|byte| *byte == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?.trim_end_matches('\r');
    let mut parts = line.split_whitespace();
    if !parts.next()?.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse().ok()
}

/// One `HEAD` through the core's mixed port: CONNECT + TLS for HTTPS, an
/// absolute-form request for HTTP. Returns the status code mihomo relayed back.
async fn probe(target: &Target, mixed_port: u16) -> Result<u16, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", mixed_port))
        .await
        .map_err(|error| format!("mixed port 127.0.0.1:{mixed_port}: {error}"))?;
    if target.https {
        let authority = format!("{}:{}", target.host, target.port);
        let connect = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
        stream
            .write_all(connect.as_bytes())
            .await
            .map_err(|error| format!("proxy CONNECT: {error}"))?;
        let head = read_head(&mut stream).await?;
        let status = parse_status_code(&head)
            .ok_or_else(|| "proxy CONNECT: no HTTP status line".to_owned())?;
        if status != 200 {
            return Err(format!("proxy CONNECT failed with HTTP {status}"));
        }
        let host = target.host.trim_start_matches('[').trim_end_matches(']');
        let server_name = rustls::pki_types::ServerName::try_from(host)
            .map_err(|_| format!("invalid DNS name: {host}"))?
            .to_owned();
        let connector = tokio_rustls::TlsConnector::from(tls_config()?);
        let mut tls = connector
            .connect(server_name, stream)
            .await
            .map_err(|error| format!("TLS handshake failed: {error}"))?;
        let request = format!(
            "HEAD {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            target.path, target.host_header
        );
        tls.write_all(request.as_bytes())
            .await
            .map_err(|error| format!("request failed: {error}"))?;
        let head = read_head(&mut tls).await?;
        parse_status_code(&head).ok_or_else(|| "no HTTP status line".to_owned())
    } else {
        let request = format!(
            "HEAD {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            target.absolute, target.host_header
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|error| format!("request failed: {error}"))?;
        let head = read_head(&mut stream).await?;
        parse_status_code(&head).ok_or_else(|| "no HTTP status line".to_owned())
    }
}

fn elapsed_ms(started: Instant) -> u32 {
    (started.elapsed().as_millis() as u32).max(1)
}

/// Tests one website through the core's mixed port, measuring until the HTTP
/// status line comes back. A failure keeps the elapsed time and puts the reason
/// in `error`; `status` stays `0`.
pub async fn test_delay(url: String) -> SiteTestResult {
    let started = Instant::now();
    let target = match parse_target(&url) {
        Ok(target) => target,
        Err(error) => {
            return SiteTestResult {
                url,
                status: 0,
                delay_ms: 0,
                error,
            };
        }
    };
    let mixed_port = store::config().clash_snapshot().get_client_info().mixed_port;
    match tokio::time::timeout(TEST_TIMEOUT, probe(&target, mixed_port)).await {
        Ok(Ok(status)) => SiteTestResult {
            url,
            status,
            delay_ms: elapsed_ms(started),
            error: String::new(),
        },
        Ok(Err(error)) => SiteTestResult {
            url,
            status: 0,
            delay_ms: elapsed_ms(started),
            error,
        },
        Err(_) => SiteTestResult {
            url,
            status: 0,
            delay_ms: TEST_TIMEOUT.as_millis() as u32,
            error: format!("timed out after {}s", TEST_TIMEOUT.as_secs()),
        },
    }
}

/// One node to measure, as `ProxyViewV1` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DelayTarget {
    name: String,
    proxy_name: String,
    provider: String,
}

/// The unique node members of `group` (all visible groups when empty), in the
/// order the view draws them. Hidden groups and hidden records are skipped, and
/// so are nested groups: their own members are measured with them.
fn collect_targets(view: &ProxyViewV1, group: &str) -> Result<Vec<DelayTarget>, String> {
    let selected: Vec<&ProxyGroupView> = if group.is_empty() {
        view.groups
            .iter()
            .filter(|candidate| candidate.hidden != Some(true))
            .collect()
    } else {
        match view
            .groups
            .iter()
            .chain(view.global.iter())
            .find(|candidate| candidate.name == group)
        {
            Some(candidate) => vec![candidate],
            None => return Err(format!("no proxy group named \"{group}\"")),
        }
    };

    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    for candidate in selected {
        for member in &candidate.members {
            let ProxyMemberRef::Node { record_id, .. } = member else {
                continue;
            };
            let Some(record) = view.records.get(&**record_id) else {
                continue;
            };
            if record.hidden == Some(true) {
                continue;
            }
            let (provider, proxy_name) = match &record.source {
                ProxyNodeSource::Core { proxy_name } => (String::new(), proxy_name.to_string()),
                ProxyNodeSource::Provider {
                    provider_name,
                    proxy_name,
                } => (provider_name.to_string(), proxy_name.to_string()),
            };
            if !seen.insert((provider.clone(), proxy_name.clone())) {
                continue;
            }
            targets.push(DelayTarget {
                name: record.name.to_string(),
                proxy_name,
                provider,
            });
        }
    }
    Ok(targets)
}

/// Measures every unique node of `group` (or every visible group when `group`
/// is empty) through the same two core calls single-node delays use, at most
/// [`CONCURRENCY`] at a time. A node that fails keeps its row with the error
/// sentence; one core/configuration failure fails the whole call.
pub async fn delay_nodes(group: String) -> Result<Vec<NodeDelay>, String> {
    let view = super::endpoints::load_view().await?;
    let targets = collect_targets(&view, &group)?;
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let (url, timeout) = super::endpoints::latency_settings();
    let client = mihomo::app()?;
    let measured = stream::iter(targets.into_iter().enumerate().map(|(index, target)| {
        let url = url.clone();
        async move {
            let result = super::endpoints::measure(
                client,
                &target.proxy_name,
                &target.provider,
                &url,
                timeout,
            )
            .await;
            let row = match result {
                Ok(delay) => NodeDelay {
                    name: target.name,
                    proxy_name: target.proxy_name,
                    provider: target.provider,
                    delay,
                    error: String::new(),
                },
                Err(error) => NodeDelay {
                    name: target.name,
                    proxy_name: target.proxy_name,
                    provider: target.provider,
                    delay: 0,
                    error,
                },
            };
            (index, row)
        }
    }))
    .buffer_unordered(CONCURRENCY)
    .collect::<Vec<_>>()
    .await;
    let mut ordered = measured;
    ordered.sort_by_key(|(index, _)| *index);
    Ok(ordered.into_iter().map(|(_, row)| row).collect())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use clash_verge_proxy_view::{
        ProxyCapabilities, ProxyGroupView, ProxyMemberRef, ProxyNodeSource, ProxyNodeView,
        ProxyViewOrderSource, ProxyViewProviderState, ProxyViewV1,
    };

    use super::*;

    fn capabilities() -> ProxyCapabilities {
        ProxyCapabilities {
            udp: false,
            xudp: false,
            tfo: false,
            mptcp: false,
            smux: false,
        }
    }

    fn node(
        record_id: &str,
        name: &str,
        hidden: Option<bool>,
        source: ProxyNodeSource,
    ) -> ProxyNodeView {
        ProxyNodeView {
            record_id: record_id.into(),
            name: name.into(),
            proxy_type: "Http".into(),
            history: Vec::new(),
            id: None,
            hidden,
            icon: None,
            test_url: None,
            capabilities: capabilities(),
            source,
        }
    }

    fn group(name: &str, hidden: Option<bool>, members: Vec<ProxyMemberRef>) -> ProxyGroupView {
        ProxyGroupView {
            name: name.into(),
            proxy_type: "Selector".into(),
            now: None,
            fixed: None,
            hidden,
            icon: None,
            test_url: None,
            history: Vec::new(),
            capabilities: capabilities(),
            members,
        }
    }

    fn view() -> ProxyViewV1 {
        let records = BTreeMap::from([
            (
                "c:0".into(),
                node(
                    "c:0",
                    "node-a",
                    None,
                    ProxyNodeSource::Core {
                        proxy_name: "node-a".into(),
                    },
                ),
            ),
            (
                "c:1".into(),
                node(
                    "c:1",
                    "node-b",
                    None,
                    ProxyNodeSource::Core {
                        proxy_name: "node-b".into(),
                    },
                ),
            ),
            (
                "c:2".into(),
                node(
                    "c:2",
                    "hidden-node",
                    Some(true),
                    ProxyNodeSource::Core {
                        proxy_name: "hidden-node".into(),
                    },
                ),
            ),
            (
                "p:0".into(),
                node(
                    "p:0",
                    "provider-node",
                    None,
                    ProxyNodeSource::Provider {
                        provider_name: "sub".into(),
                        proxy_name: "provider-node".into(),
                    },
                ),
            ),
        ]);
        ProxyViewV1 {
            schema_version: 1,
            order_source: ProxyViewOrderSource::Runtime,
            provider_state: ProxyViewProviderState::Ready,
            global: Some(group(
                "GLOBAL",
                None,
                vec![ProxyMemberRef::Node {
                    name: "node-b".into(),
                    record_id: "c:1".into(),
                }],
            )),
            direct: None,
            groups: vec![
                group(
                    "Select",
                    None,
                    vec![
                        ProxyMemberRef::Node {
                            name: "node-a".into(),
                            record_id: "c:0".into(),
                        },
                        ProxyMemberRef::Node {
                            name: "provider-node".into(),
                            record_id: "p:0".into(),
                        },
                        ProxyMemberRef::Group {
                            name: "Other".into(),
                        },
                    ],
                ),
                group(
                    "Other",
                    None,
                    vec![
                        ProxyMemberRef::Node {
                            name: "node-a".into(),
                            record_id: "c:0".into(),
                        },
                        ProxyMemberRef::Node {
                            name: "node-b".into(),
                            record_id: "c:1".into(),
                        },
                        ProxyMemberRef::Node {
                            name: "hidden-node".into(),
                            record_id: "c:2".into(),
                        },
                    ],
                ),
                group("Hidden", Some(true), vec![ProxyMemberRef::Node {
                    name: "node-b".into(),
                    record_id: "c:1".into(),
                }]),
            ],
            records,
            standalone: Vec::new(),
            providers: Vec::new(),
        }
    }

    #[test]
    fn urls_resolve_default_ports_and_request_forms() {
        let http = parse_target("http://example.com/path?q=1#fragment").expect("http");
        assert!(!http.https);
        assert_eq!(http.host, "example.com");
        assert_eq!(http.port, 80);
        assert_eq!(http.host_header, "example.com");
        assert_eq!(http.absolute, "http://example.com/path?q=1");

        let https = parse_target("https://example.com:8443/x").expect("https");
        assert!(https.https);
        assert_eq!(https.host, "example.com");
        assert_eq!(https.port, 8443);
        assert_eq!(https.host_header, "example.com:8443");
        assert_eq!(https.path, "/x");

        let default_https = parse_target("https://example.com").expect("https default");
        assert_eq!(default_https.port, 443);
        assert_eq!(default_https.path, "/");

        assert!(parse_target("not a url").is_err());
        assert!(parse_target("ftp://example.com").is_err());
        assert!(parse_target("http://").is_err());
        assert!(parse_target("http://:80/").is_err());
    }

    #[test]
    fn status_lines_resolve_to_codes() {
        assert_eq!(
            parse_status_code(b"HTTP/1.1 200 Connection established\r\n\r\n"),
            Some(200)
        );
        assert_eq!(
            parse_status_code(b"HTTP/1.1 404 Not Found\r\nServer: test\r\n\r\n"),
            Some(404)
        );
        assert_eq!(parse_status_code(b"not http\r\n\r\n"), None);
        assert_eq!(parse_status_code(b""), None);
    }

    #[test]
    fn the_tls_config_builds_on_static_roots() {
        assert!(!webpki_roots::TLS_SERVER_ROOTS.is_empty());
        let config: Arc<rustls::ClientConfig> = tls_config().expect("a TLS config");
        assert!(Arc::strong_count(&config) >= 1);
    }

    #[test]
    fn result_shapes_are_camel_case_for_the_shell() {
        let site = SiteTestResult {
            url: "https://example.com".into(),
            status: 200,
            delay_ms: 42,
            error: String::new(),
        };
        assert_eq!(
            serde_json::to_value(&site).expect("JSON"),
            serde_json::json!({
                "url": "https://example.com",
                "status": 200,
                "delayMs": 42,
                "error": "",
            })
        );
        let node = NodeDelay {
            name: "node-a".into(),
            proxy_name: "proxy-a".into(),
            provider: "sub".into(),
            delay: 43,
            error: String::new(),
        };
        assert_eq!(
            serde_json::to_value(&node).expect("JSON"),
            serde_json::json!({
                "name": "node-a",
                "proxyName": "proxy-a",
                "provider": "sub",
                "delay": 43,
                "error": "",
            })
        );
        let parsed: crate::mihomo::models::ProxyDelay =
            serde_json::from_str(r#"{"delay":43}"#).expect("a delay response");
        assert_eq!(parsed.delay, 43);
    }

    #[test]
    fn targets_are_deduped_and_filtered_by_group() {
        let drawn = view();
        let all = collect_targets(&drawn, "").expect("all targets");
        let got: Vec<(&str, &str, &str)> = all
            .iter()
            .map(|target| {
                (
                    target.name.as_str(),
                    target.proxy_name.as_str(),
                    target.provider.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("node-a", "node-a", ""),
                ("provider-node", "provider-node", "sub"),
                ("node-b", "node-b", ""),
            ]
        );

        let other = collect_targets(&drawn, "Other").expect("one group");
        let names: Vec<&str> = other.iter().map(|target| target.name.as_str()).collect();
        assert_eq!(names, vec!["node-a", "node-b"]);

        let global = collect_targets(&drawn, "GLOBAL").expect("global");
        assert_eq!(global.len(), 1);
        assert!(collect_targets(&drawn, "missing").is_err());
    }
}
