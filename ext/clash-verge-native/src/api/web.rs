//! What the web target answers for the core's API.
//!
//! The web build is the screenshot path (`mise run screenshot`), and it has no
//! socket to call (`docs/p2-runtime.md` R1): every function here has the native
//! one's signature, so TSX has a single call shape, and answers with nothing to
//! show — an empty list, a zero, or "the core is not running" where a page would
//! otherwise wait. What the pages draw from that is their own skeleton.

use nsh_core::prelude::{Signal, global};

use super::{
    ApiConfigs, ApiVersion, ConnectionsSnapshot, IpInfo, Memory, NodeDelay, ProxyProviderInfo,
    RuleProviderInfo, SiteTestResult, Traffic,
};

const NO_CORE: &str = "the core's API needs a native target: the web build has no socket to call";

pub async fn version() -> Result<ApiVersion, String> {
    Err(NO_CORE.into())
}

pub async fn configs() -> Result<ApiConfigs, String> {
    Err(NO_CORE.into())
}

pub async fn proxy_view() -> Result<String, String> {
    Err(NO_CORE.into())
}

pub async fn rules() -> Result<String, String> {
    Err(NO_CORE.into())
}

pub async fn proxy_providers() -> Result<Vec<ProxyProviderInfo>, String> {
    Err(NO_CORE.into())
}

pub async fn update_proxy_provider(_name: String) -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn rule_providers() -> Result<Vec<RuleProviderInfo>, String> {
    Err(NO_CORE.into())
}

pub async fn update_rule_provider(_name: String) -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn delay(_name: String, _provider: String) -> Result<u32, String> {
    Err(NO_CORE.into())
}

pub async fn delay_nodes(_group: String) -> Result<Vec<NodeDelay>, String> {
    Err(NO_CORE.into())
}

pub async fn ip_info(_refresh: bool) -> Result<IpInfo, String> {
    Err(NO_CORE.into())
}

pub async fn test_delay(url: String) -> SiteTestResult {
    SiteTestResult {
        url,
        status: 0,
        delay_ms: 0,
        error: NO_CORE.into(),
    }
}

pub async fn select(_group: String, _node: String) -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn patch_config(_patch: String) -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn close_connection(_id: String) -> Result<(), String> {
    Err(NO_CORE.into())
}

pub async fn close_all_connections() -> Result<(), String> {
    Err(NO_CORE.into())
}

/// The one call that cannot refuse: the page reads the accessor it gets, and
/// what it reads stays at zero.
pub async fn traffic() -> Signal<Traffic> {
    global::<Traffic>()
}

pub async fn connections_count() -> Signal<u32> {
    global::<u32>()
}

pub async fn connections() -> Signal<ConnectionsSnapshot> {
    global::<ConnectionsSnapshot>()
}

pub async fn memory() -> Signal<Memory> {
    global::<Memory>()
}
