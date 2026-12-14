//! Downloading and decoding a subscription (`src-tauri/src/config/prfitem.rs:172`).
//!
//! TLS uses the system's certificate store: unlike the core client, which speaks
//! plain HTTP over a unix socket (`core/ready.rs`), a subscription is fetched over
//! HTTPS. On a host with no CA bundle (a minimal container or chroot) reqwest's
//! `Client::build()` fails; the error says so instead of surfacing a bare builder
//! error. Tests use plain HTTP on loopback and cover the no-CA message separately.

use std::time::Duration;

use clash_verge_profile::{PrfExtra, PrfOption};
use clash_verge_subscription::{SubscriptionDocument, decode_subscription};
use url::Url;

const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const DEFAULT_TIMEOUT_SECONDS: u64 = 20;
const DEFAULT_NAME: &str = "Remote File";

/// What one download produced, before it becomes a profile entry.
#[derive(Debug, Clone)]
pub struct Downloaded {
    /// The canonical URL (after `fix_dirty_url`), stored on the entry.
    pub url: String,
    /// The response's filename suggestion, if any.
    pub suggested_name: Option<String>,
    pub extra: Option<PrfExtra>,
    pub home: Option<String>,
    pub body: String,
    pub option: Option<PrfOption>,
}

impl Downloaded {
    /// The display name for a new import: the filename without its extension,
    /// else upstream's fallback.
    pub fn name(&self) -> String {
        self.suggested_name
            .as_deref()
            .map(display_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| DEFAULT_NAME.to_owned())
    }
}

fn display_name(filename: &str) -> String {
    std::path::Path::new(filename.trim())
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(filename)
        .trim()
        .to_owned()
}

/// Upstream's `fix_dirty_url` (`prfitem.rs:300`): a URL whose query parameters were
/// appended to the path (`/path&a=b`) becomes `/path?a=b`.
pub fn fix_dirty_url(input: &str) -> Result<Url, String> {
    let mut url = Url::parse(input.trim())
        .map_err(|error| format!("failed to parse subscription URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "subscription URL must start with http:// or https://: {}",
            url.scheme()
        ));
    }
    if url.query().is_none() && url.path().contains('&') {
        let path = url.path().to_owned();
        if let Some((clean, dirty)) = path.split_once('&') {
            url.set_path(clean);
            url.query_pairs_mut()
                .extend_pairs(url::form_urlencoded::parse(dirty.as_bytes()));
        }
    }
    Ok(url)
}

fn client(option: Option<&PrfOption>) -> Result<reqwest::Client, String> {
    let user_agent = option
        .and_then(|option| option.user_agent.as_deref())
        .map(str::trim)
        .filter(|agent| !agent.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("clash-verge-nsh/{}", env!("CARGO_PKG_VERSION")));
    let timeout = Duration::from_secs(
        option
            .and_then(|option| option.timeout_seconds)
            .unwrap_or(DEFAULT_TIMEOUT_SECONDS),
    );
    let mut builder = reqwest::Client::builder()
        .user_agent(user_agent)
        .redirect(reqwest::redirect::Policy::limited(10))
        .timeout(timeout);
    if option
        .and_then(|option| option.danger_accept_invalid_certs)
        .unwrap_or(false)
    {
        builder = builder.danger_accept_invalid_certs(true);
    }
    builder.build().map_err(|error| {
        format!(
            "cannot fetch subscription: no HTTPS client from this system's certificate store ({error})"
        )
    })
}

/// Fetches `url`, validates and decodes it as a subscription, and prepares the
/// entry metadata upstream's `prepare_remote_refresh` fills in.
pub async fn fetch(input: &str, option: Option<&PrfOption>) -> Result<Downloaded, String> {
    let url = fix_dirty_url(input)?;
    let client = client(option)?;
    let mut response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|error| format!("failed to fetch subscription: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "failed to fetch subscription with status {status}"
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err("the subscription is larger than 4 MiB".into());
    }
    let headers = response.headers().clone();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("failed to fetch subscription: {error}"))?
    {
        if body.len() as u64 + chunk.len() as u64 > MAX_BODY_BYTES {
            return Err("the subscription is larger than 4 MiB".into());
        }
        body.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(body)
        .map_err(|_| "the subscription response is not UTF-8 text".to_owned())?;

    // YAML parsing and validation are CPU work (`docs/p2-runtime.md` R7).
    let decoded = nsh_core::element::blocking(move || decode(&url, &headers, &text))
        .await
        .map_err(|join| format!("the subscription decode task failed: {join}"))??;

    let option = PrfOption {
        user_agent: option.and_then(|option| option.user_agent.clone()),
        with_proxy: option.and_then(|option| option.with_proxy),
        self_proxy: option.and_then(|option| option.self_proxy),
        timeout_seconds: option.and_then(|option| option.timeout_seconds),
        danger_accept_invalid_certs: option.and_then(|option| option.danger_accept_invalid_certs),
        allow_auto_update: Some(
            option
                .and_then(|option| option.allow_auto_update)
                .unwrap_or(true),
        ),
        update_interval: option
            .and_then(|option| option.update_interval)
            .or(decoded.update_interval_minutes),
        merge: option.and_then(|option| option.merge.clone()),
        script: option.and_then(|option| option.script.clone()),
        rules: option.and_then(|option| option.rules.clone()),
        proxies: option.and_then(|option| option.proxies.clone()),
        groups: option.and_then(|option| option.groups.clone()),
    };
    Ok(Downloaded {
        url: decoded.url,
        suggested_name: decoded.filename,
        extra: decoded.extra,
        home: decoded.home,
        body: decoded.body,
        option: Some(option),
    })
}

struct Decoded {
    url: String,
    filename: Option<String>,
    extra: Option<PrfExtra>,
    update_interval_minutes: Option<u64>,
    home: Option<String>,
    body: String,
}

fn decode(
    url: &Url,
    headers: &http::HeaderMap,
    text: &str,
) -> Result<Decoded, String> {
    let SubscriptionDocument {
        body,
        filename,
        usage,
        update_interval_minutes,
        home,
    } = decode_subscription(url, headers, text)
        .map_err(|error| format!("the subscription could not be decoded: {error}"))?;
    Ok(Decoded {
        url: url.as_str().to_owned(),
        filename,
        extra: usage.map(|usage| PrfExtra {
            upload: usage.upload,
            download: usage.download,
            total: usage.total,
            expire: usage.expire,
        }),
        update_interval_minutes,
        home,
        body: body.to_owned(),
    })
}
