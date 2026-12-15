//! The core's API as the shell asks for it (`docs/p2-runtime.md` §1.5, §2 P2-D):
//! the endpoints the home and proxies pages read, and the streams that feed
//! numbers instead of answers.
//!
//! Everything here is mihomo's own contract, reached through `mihomo`'s fork of
//! `tauri-plugin-mihomo`; the one place where a shape is ours is the proxy page,
//! which is upstream's `clash_verge_proxy_view::ProxyViewV1` — the same
//! rearrangement the Tauri app draws — and crosses to TSX as its JSON.
//!
//! The web target has no socket to talk to (`docs/p2-runtime.md` R1), so `web`
//! answers the same calls with empty data and one sentence of why.

use nsh_core::prelude::JsObject;

/// `GET /version`: what the core says it is.
#[derive(Debug, Clone, Default, JsObject)]
pub struct ApiVersion {
    /// `"v1.19.35"`, as the binary prints it.
    pub version: String,
    /// Whether this is a Meta (`clash.meta`-derived) core, which every core since
    /// 2023 is.
    pub meta: bool,
}

/// What the home page reads from `GET /configs`: the few fields a card shows.
#[derive(Debug, Clone, Default, JsObject)]
pub struct ApiConfigs {
    /// `rule`, `global` or `direct` — the mode the core is running.
    pub mode: String,
    /// The port the core accepts mixed traffic on.
    pub mixed_port: u16,
    /// `config.yaml`'s `log-level`, as the core reports it.
    pub log_level: String,
}

/// One sample of `ws /traffic` (`clash_verge_native::mihomo::models::Traffic`):
/// bytes per second so far, and the totals since the core started.
#[derive(Debug, Clone, Copy, Default, PartialEq, JsObject)]
pub struct Traffic {
    pub up: u64,
    pub down: u64,
    pub up_total: u64,
    pub down_total: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<crate::mihomo::models::Traffic> for Traffic {
    fn from(sample: crate::mihomo::models::Traffic) -> Self {
        Self {
            up: sample.up,
            down: sample.down,
            up_total: sample.up_total,
            down_total: sample.down_total,
        }
    }
}

/// One sample of `ws /memory` (`clash_verge_native::mihomo::models::Memory`): the bytes
/// the core holds now, and the limit the system gives it (`0`: none).
#[derive(Debug, Clone, Copy, Default, PartialEq, JsObject)]
pub struct Memory {
    pub inuse: u64,
    pub oslimit: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<crate::mihomo::models::Memory> for Memory {
    fn from(sample: crate::mihomo::models::Memory) -> Self {
        Self {
            inuse: sample.inuse,
            oslimit: sample.oslimit,
        }
    }
}

/// One live connection as the connections page draws it: the display strings
/// follow upstream's `createConnectionRowView`, and the speeds are the byte
/// difference between two consecutive `/connections` frames.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ConnectionRow {
    pub id: String,
    pub host: String,
    pub process: String,
    pub network: String,
    /// `metadata.type`, the inbound protocol (e.g. `HTTPS`).
    pub kind: String,
    pub source: String,
    pub destination: String,
    pub chains: String,
    pub rule: String,
    pub start: String,
    pub upload: u64,
    pub download: u64,
    pub upload_speed: u64,
    pub download_speed: u64,
}

/// One frame of `ws /connections`: the core's totals and every connection it
/// holds now.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ConnectionsSnapshot {
    pub upload_total: u64,
    pub download_total: u64,
    pub active: Vec<ConnectionRow>,
}

/// One node's latency as the tests page draws it: the view's display name, the
/// core call target (a provider's node has its own path) and the delay in
/// milliseconds (`0`: mihomo timed out).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, JsObject)]
#[serde(rename_all = "camelCase")]
pub struct NodeDelay {
    pub name: String,
    pub proxy_name: String,
    pub provider: String,
    pub delay: u32,
    /// Why no number came back; empty when the core answered.
    pub error: String,
}

/// The public IP and its attribution, as upstream's `IpInfo` (`api.ts:47-60`)
/// plus the timestamp of the successful fetch. Every field is left empty/zero
/// when the source did not report it; the page draws those as `N/A`.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, JsObject)]
#[serde(rename_all = "camelCase")]
pub struct IpInfo {
    pub ip: String,
    pub country_code: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub organization: String,
    pub asn: u32,
    pub asn_organization: String,
    pub longitude: f64,
    pub latitude: f64,
    pub timezone: String,
    /// Unix milliseconds when the source answered.
    pub last_fetch_ts: u64,
}

/// The outcome of one website connectivity test through the core's mixed port.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, JsObject)]
#[serde(rename_all = "camelCase")]
pub struct SiteTestResult {
    pub url: String,
    /// HTTP status code; `0` when the probe failed before a reply.
    pub status: u16,
    /// Milliseconds from dialling to the status line (or the failure).
    pub delay_ms: u32,
    /// The failure sentence, empty when a status came back.
    pub error: String,
}

/// One entry of the providers dialog: what `/providers/proxies` answers about a
/// proxy provider, without its node list. `Compatible` pseudo-providers (the
/// core's own groups) are left out as upstream's dialog does.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, JsObject)]
#[serde(rename_all = "camelCase")]
pub struct ProxyProviderInfo {
    pub name: String,
    /// `"Proxy"` (rule providers are a different endpoint).
    #[serde(rename = "type")]
    #[prop(rename = "type")]
    pub provider_type: String,
    /// `"HTTP"`, `"File"` or `"Inline"`.
    pub vehicle_type: String,
    /// The core's RFC 3339 timestamp, empty when it has none.
    pub updated_at: String,
    /// How many nodes the provider holds.
    pub proxy_count: u32,
}

/// One entry of the rules page's provider dialog: what `/providers/rules`
/// answers about a rule provider, without its rule list. Mirrors
/// [`ProxyProviderInfo`] with the rule provider's own count and kind.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, JsObject)]
#[serde(rename_all = "camelCase")]
pub struct RuleProviderInfo {
    pub name: String,
    /// `"Rule"`.
    #[serde(rename = "type")]
    #[prop(rename = "type")]
    pub provider_type: String,
    /// `"HTTP"`, `"File"` or `"Inline"`.
    pub vehicle_type: String,
    /// The core's RFC 3339 timestamp, empty when it has none.
    pub updated_at: String,
    /// How many rules the provider holds.
    pub rule_count: u32,
    /// `Domain`, `IPCIDR` or `Classical`.
    pub behavior: String,
    /// `YamlRule`, `TextRule` or `MrsRule`.
    pub format: String,
}

#[cfg(not(target_arch = "wasm32"))]
mod endpoints;
#[cfg(not(target_arch = "wasm32"))]
mod ip;
#[cfg(not(target_arch = "wasm32"))]
mod streams;
#[cfg(not(target_arch = "wasm32"))]
mod test;
#[cfg(not(target_arch = "wasm32"))]
mod view;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub use endpoints::{
    close_all_connections, close_connection, configs, delay, patch_config, proxy_providers,
    proxy_view, rule_providers, rules, select, update_proxy_provider, update_rule_provider, version,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ip::ip_info;
#[cfg(not(target_arch = "wasm32"))]
pub use streams::{connections, connections_count, memory, traffic};
#[cfg(not(target_arch = "wasm32"))]
pub use test::{delay_nodes, test_delay};
#[cfg(target_arch = "wasm32")]
pub use web::{
    close_all_connections, close_connection, configs, connections, connections_count, delay,
    delay_nodes, ip_info, memory, patch_config, proxy_providers, proxy_view, rule_providers, rules,
    select, test_delay, traffic, update_proxy_provider, update_rule_provider, version,
};
