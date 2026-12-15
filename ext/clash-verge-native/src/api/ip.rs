//! Public IP lookup through the core's mixed port (`ipInfo()`).
//!
//! The fields and the service mappings follow upstream's `getIpInfo`
//! (`src/services/api.ts:47-180`): each source returns a different JSON shape,
//! mapped onto one `IpInfo`. Services are tried in order so a blocked or broken
//! source falls through to the next; the last result is cached for five minutes
//! (the UI's refresh action passes `refresh = true` to bypass it).
//!
//! TLS uses the static `webpki-roots` trust store through a preconfigured rustls
//! client, so this works inside the minimal screenshot chroot and on a host with
//! no system CA bundle, like `api/test.rs`.

use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use tokio::sync::Mutex;

use super::IpInfo;

const SERVICE_TIMEOUT: Duration = Duration::from_secs(5);
/// Upstream's `IP_REFRESH_SECONDS` (`ip-info-card.tsx:33`).
const CACHE_TTL_MS: u64 = 300_000;

static CACHE: Mutex<Option<IpInfo>> = Mutex::const_new(None);

#[derive(Debug, Clone)]
struct ProxySettings {
    url: String,
    auth: Option<(String, String)>,
}

struct Source {
    url: String,
    map: fn(&Value) -> Option<IpInfo>,
}

fn upstream_sources() -> Vec<Source> {
    [
        (
            "https://api.ip.sb/geoip",
            map_ip_sb as fn(&Value) -> Option<IpInfo>,
        ),
        ("https://ipapi.co/json", map_ipapi_co),
        ("https://api.ipapi.is/", map_ipapi_is),
        ("https://ipwho.is/", map_ipwho_is),
    ]
    .into_iter()
    .map(|(url, map)| Source {
        url: url.to_owned(),
        map,
    })
    .collect()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn is_fresh(last_fetch_ts: u64, now: u64) -> bool {
    now >= last_fetch_ts && now - last_fetch_ts < CACHE_TTL_MS
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|value| !value.is_null())
}

fn text(value: &Value, key: &str) -> String {
    match field(value, key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn nested_text(value: &Value, outer: &str, key: &str) -> String {
    field(value, outer).map_or_else(String::new, |inner| text(inner, key))
}

fn number(value: &Value, key: &str) -> f64 {
    match field(value, key) {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn nested_number(value: &Value, outer: &str, key: &str) -> f64 {
    field(value, outer).map_or(0.0, |inner| number(inner, key))
}

fn asn(value: Option<&Value>) -> u32 {
    match value {
        Some(Value::Number(number)) => number.as_u64().unwrap_or(0) as u32,
        Some(Value::String(text)) => text
            .trim()
            .trim_start_matches("AS")
            .trim_start_matches("as")
            .parse()
            .unwrap_or(0),
        _ => 0,
    }
}

fn first_nonempty(values: [String; 2]) -> String {
    values
        .into_iter()
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

fn map_ip_sb(data: &Value) -> Option<IpInfo> {
    Some(IpInfo {
        ip: text(data, "ip"),
        country_code: text(data, "country_code"),
        country: text(data, "country"),
        region: text(data, "region"),
        city: text(data, "city"),
        organization: first_nonempty([text(data, "organization"), text(data, "isp")]),
        asn: asn(field(data, "asn")),
        asn_organization: text(data, "asn_organization"),
        longitude: number(data, "longitude"),
        latitude: number(data, "latitude"),
        timezone: text(data, "timezone"),
        last_fetch_ts: 0,
    })
}

fn map_ipapi_co(data: &Value) -> Option<IpInfo> {
    let organization = text(data, "org");
    Some(IpInfo {
        ip: text(data, "ip"),
        country_code: text(data, "country_code"),
        country: text(data, "country_name"),
        region: text(data, "region"),
        city: text(data, "city"),
        organization: organization.clone(),
        asn: asn(field(data, "asn")),
        asn_organization: organization,
        longitude: number(data, "longitude"),
        latitude: number(data, "latitude"),
        timezone: text(data, "timezone"),
        last_fetch_ts: 0,
    })
}

fn map_ipapi_is(data: &Value) -> Option<IpInfo> {
    Some(IpInfo {
        ip: text(data, "ip"),
        country_code: nested_text(data, "location", "country_code"),
        country: nested_text(data, "location", "country"),
        region: nested_text(data, "location", "state"),
        city: nested_text(data, "location", "city"),
        organization: first_nonempty([
            nested_text(data, "asn", "org"),
            nested_text(data, "company", "name"),
        ]),
        asn: asn(field(data, "asn").and_then(|value| field(value, "asn"))),
        asn_organization: nested_text(data, "asn", "org"),
        longitude: nested_number(data, "location", "longitude"),
        latitude: nested_number(data, "location", "latitude"),
        timezone: nested_text(data, "location", "timezone"),
        last_fetch_ts: 0,
    })
}

fn map_ipwho_is(data: &Value) -> Option<IpInfo> {
    Some(IpInfo {
        ip: text(data, "ip"),
        country_code: text(data, "country_code"),
        country: text(data, "country"),
        region: text(data, "region"),
        city: text(data, "city"),
        organization: first_nonempty([
            nested_text(data, "connection", "org"),
            nested_text(data, "connection", "isp"),
        ]),
        asn: asn(field(data, "connection").and_then(|value| field(value, "asn"))),
        asn_organization: nested_text(data, "connection", "isp"),
        longitude: number(data, "longitude"),
        latitude: number(data, "latitude"),
        timezone: nested_text(data, "timezone", "id"),
        last_fetch_ts: 0,
    })
}

/// Upstream's `getProxyHost` (`api.ts:144-156`): the address a local client
/// should dial for the core's mixed port.
fn proxy_host(allow_lan: bool, bind_address: &str) -> String {
    if !allow_lan {
        return "127.0.0.1".into();
    }
    let address = bind_address
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let normalized = address.to_lowercase();
    let is_ipv6 = normalized.contains(':');
    let is_ipv6_wildcard = is_ipv6
        && normalized
            .split(':')
            .all(|part| part.is_empty() || part.chars().all(|c| c == '0'));
    let is_wildcard = normalized == "*" || normalized == "0.0.0.0" || is_ipv6_wildcard;
    if address.is_empty() || is_wildcard || normalized == "localhost" {
        return if is_ipv6_wildcard {
            "[::1]"
        } else {
            "127.0.0.1"
        }
        .into();
    }
    if is_ipv6 {
        format!("[{address}]")
    } else {
        address.to_owned()
    }
}

/// The mixed-port proxy the request goes through, with basic auth when
/// `config.yaml` enables it.
fn proxy_settings() -> ProxySettings {
    let config: Value = serde_json::from_str(&crate::store::clash_json()).unwrap_or(Value::Null);
    let port = field(&config, "mixed-port")
        .and_then(Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or(7897);
    let allow_lan = field(&config, "allow-lan")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let bind_address = field(&config, "bind-address")
        .and_then(Value::as_str)
        .unwrap_or("");
    let auth = field(&config, "authentication")
        .and_then(Value::as_array)
        .and_then(|entries| {
            entries.iter().find_map(|entry| {
                let text = entry.as_str()?;
                let (username, password) = text.split_once(':')?;
                (!username.is_empty()).then(|| (username.to_owned(), password.to_owned()))
            })
        });
    ProxySettings {
        url: format!("http://{}:{port}", proxy_host(allow_lan, bind_address)),
        auth,
    }
}

fn tls_config() -> Result<rustls::ClientConfig, String> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("TLS configuration: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(config)
}

fn client_for(proxy: &ProxySettings) -> Result<reqwest::Client, String> {
    let mut configured =
        reqwest::Proxy::all(&proxy.url).map_err(|error| format!("proxy {}: {error}", proxy.url))?;
    if let Some((username, password)) = &proxy.auth {
        configured = configured.basic_auth(username, password);
    }
    reqwest::Client::builder()
        .user_agent(concat!("clash-verge-nsh/", env!("CARGO_PKG_VERSION")))
        .proxy(configured)
        .timeout(SERVICE_TIMEOUT)
        .tls_backend_preconfigured(tls_config()?)
        .build()
        .map_err(|error| format!("IP info HTTP client: {error}"))
}

async fn fetch_one(client: &reqwest::Client, source: &Source) -> Result<IpInfo, String> {
    let response = client
        .get(&source.url)
        .send()
        .await
        .map_err(|error| format!("{}: {error}", source.url))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{} returned HTTP {status}", source.url));
    }
    let data: Value = response
        .json()
        .await
        .map_err(|error| format!("{}: unreadable JSON: {error}", source.url))?;
    let mut info = (source.map)(&data)
        .ok_or_else(|| format!("{} returned an unusable response", source.url))?;
    if info.ip.is_empty() {
        return Err(format!("{} returned no IP address", source.url));
    }
    info.last_fetch_ts = now_ms();
    Ok(info)
}

async fn fetch_first(client: &reqwest::Client, sources: &[Source]) -> Result<IpInfo, String> {
    let mut last_error = String::new();
    for source in sources {
        match fetch_one(client, source).await {
            Ok(info) => return Ok(info),
            Err(error) => last_error = error,
        }
    }
    if last_error.is_empty() {
        Err("no IP check service is configured".into())
    } else {
        Err(format!("all IP check services failed: {last_error}"))
    }
}

/// The public IP and its attribution, looked up through the core's mixed port.
/// `refresh = false` returns the cached result while it is under five minutes
/// old; `refresh = true` (the refresh action) always queries a source again.
pub async fn ip_info(refresh: bool) -> Result<IpInfo, String> {
    let mut cache = CACHE.lock().await;
    if !refresh
        && let Some(cached) = cache.as_ref()
        && is_fresh(cached.last_fetch_ts, now_ms())
    {
        return Ok(cached.clone());
    }
    let proxy = proxy_settings();
    let client = nsh_core::element::blocking(move || client_for(&proxy))
        .await
        .map_err(|error| format!("the IP info client task failed: {error}"))??;
    let info = fetch_first(&client, &upstream_sources()).await?;
    *cache = Some(info.clone());
    Ok(info)
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{
        ProxySettings, Source, client_for, fetch_first, is_fresh, map_ip_sb, map_ipapi_co,
        map_ipapi_is, map_ipwho_is, proxy_host, tls_config,
    };

    #[test]
    fn each_upstream_source_maps_onto_the_same_fields() {
        let sb = map_ip_sb(&json!({
            "ip": "203.0.113.7",
            "country_code": "JP",
            "country": "Japan",
            "region": "Tokyo",
            "city": "Tokyo",
            "isp": "Example ISP",
            "asn": 64500,
            "asn_organization": "Example Org",
            "longitude": 139.69,
            "latitude": 35.68,
            "timezone": "Asia/Tokyo"
        }))
        .expect("ip.sb maps");
        assert_eq!(sb.ip, "203.0.113.7");
        assert_eq!(sb.country_code, "JP");
        assert_eq!(sb.organization, "Example ISP");
        assert_eq!(sb.asn, 64500);
        assert_eq!(sb.longitude, 139.69);

        let ipapi = map_ipapi_co(&json!({
            "ip": "198.51.100.9",
            "country_code": "US",
            "country_name": "United States",
            "region": "California",
            "city": "San Jose",
            "org": "Example Org",
            "asn": "AS64501",
            "longitude": -121.89,
            "latitude": 37.33,
            "timezone": "America/Los_Angeles"
        }))
        .expect("ipapi.co maps");
        assert_eq!(ipapi.country, "United States");
        assert_eq!(ipapi.asn, 64501);
        assert_eq!(ipapi.asn_organization, "Example Org");

        let ipapi_is = map_ipapi_is(&json!({
            "ip": "192.0.2.10",
            "location": {
                "country_code": "DE",
                "country": "Germany",
                "state": "Berlin",
                "city": "Berlin",
                "longitude": 13.4,
                "latitude": 52.5,
                "timezone": "Europe/Berlin"
            },
            "asn": { "asn": 64502, "org": "Example DE" }
        }))
        .expect("ipapi.is maps");
        assert_eq!(ipapi_is.region, "Berlin");
        assert_eq!(ipapi_is.asn, 64502);
        assert_eq!(ipapi_is.organization, "Example DE");

        let ipwho = map_ipwho_is(&json!({
            "ip": "203.0.113.20",
            "country_code": "SG",
            "country": "Singapore",
            "region": "Singapore",
            "city": "Singapore",
            "connection": { "asn": 64503, "org": "Example SG", "isp": "Example ISP SG" },
            "longitude": 103.8,
            "latitude": 1.35,
            "timezone": { "id": "Asia/Singapore" }
        }))
        .expect("ipwho.is maps");
        assert_eq!(ipwho.asn, 64503);
        assert_eq!(ipwho.asn_organization, "Example ISP SG");
        assert_eq!(ipwho.timezone, "Asia/Singapore");
    }

    #[test]
    fn proxy_host_follows_upstream_wildcard_rules() {
        assert_eq!(proxy_host(false, "0.0.0.0"), "127.0.0.1");
        assert_eq!(proxy_host(true, ""), "127.0.0.1");
        assert_eq!(proxy_host(true, "0.0.0.0"), "127.0.0.1");
        assert_eq!(proxy_host(true, "*"), "127.0.0.1");
        assert_eq!(proxy_host(true, "::"), "[::1]");
        assert_eq!(proxy_host(true, "localhost"), "127.0.0.1");
        assert_eq!(proxy_host(true, "192.168.1.2"), "192.168.1.2");
        assert_eq!(proxy_host(true, "fd00::1"), "[fd00::1]");
    }

    #[test]
    fn a_cached_result_expires_after_five_minutes() {
        assert!(is_fresh(1_000, 1_000));
        assert!(is_fresh(1_000, 300_999));
        assert!(!is_fresh(1_000, 301_000));
        assert!(!is_fresh(2_000, 1_000));
    }

    #[test]
    fn the_http_client_builds_with_static_roots() {
        assert!(tls_config().is_ok());
        let client = client_for(&ProxySettings {
            url: "http://127.0.0.1:7897".into(),
            auth: Some(("user".into(), "pass".into())),
        });
        assert!(client.is_ok());
    }

    /// A local listener pretending to be the core's mixed HTTP port: it accepts
    /// the request and answers with the given replies, one per connection.
    async fn mock_proxy(replies: Vec<(u16, String)>) -> (u16, Arc<AtomicUsize>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let count = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&count);
        tokio::spawn(async move {
            let mut index = 0;
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buffer = [0u8; 4096];
                let _ = socket.read(&mut buffer).await;
                let (status, body) = replies
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| replies.last().cloned().unwrap_or((500, "{}".into())));
                let reason = if status == 200 { "OK" } else { "Error" };
                let reply = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
                index += 1;
                counted.fetch_add(1, Ordering::SeqCst);
            }
        });
        (port, count)
    }

    #[tokio::test]
    async fn a_failed_source_falls_through_to_the_next() {
        let success = json!({
            "ip": "203.0.113.7",
            "country_code": "JP",
            "country": "Japan",
            "asn": 64500
        })
        .to_string();
        let (port, requests) = mock_proxy(vec![(500, "{}".into()), (200, success)]).await;
        let client = client_for(&ProxySettings {
            url: format!("http://127.0.0.1:{port}"),
            auth: None,
        })
        .expect("a client");
        let sources = vec![
            Source {
                url: "http://first.invalid/geoip".into(),
                map: map_ip_sb,
            },
            Source {
                url: "http://second.invalid/json".into(),
                map: map_ipapi_co,
            },
        ];
        let info = fetch_first(&client, &sources)
            .await
            .expect("the second source answers");
        assert_eq!(info.ip, "203.0.113.7");
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn every_failed_source_reports_the_last_error() {
        let (port, requests) = mock_proxy(vec![(502, "{}".into()), (503, "{}".into())]).await;
        let client = client_for(&ProxySettings {
            url: format!("http://127.0.0.1:{port}"),
            auth: None,
        })
        .expect("a client");
        let sources = vec![
            Source {
                url: "http://first.invalid/geoip".into(),
                map: map_ip_sb,
            },
            Source {
                url: "http://second.invalid/json".into(),
                map: map_ipapi_co,
            },
        ];
        let error = fetch_first(&client, &sources).await.expect_err("both fail");
        assert!(error.contains("all IP check services failed"), "{error}");
        assert!(error.contains("503"), "{error}");
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }
}
