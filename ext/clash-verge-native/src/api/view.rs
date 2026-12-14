//! The proxies page's data (`docs/p2-runtime.md` §1.5): `GET /proxies` and
//! `GET /providers/proxies` rearranged into upstream's
//! `clash_verge_proxy_view::ProxyViewV1`, which is what the Tauri app draws too.
//!
//! Both files are copies of upstream's — `src-tauri/src/feat/proxy_view.rs:14`
//! and `feat/proxy_view/groups.rs` — because the rearrangement is where the
//! judgements live: which group a member resolves to when two providers both
//! hold a proxy of that name, which members the group's `use` list covers, and
//! in which order the groups are drawn. Writing a second, simpler version would
//! make the two apps show different lists for the same core.
//!
//! The one input that is ours is `rendered`: the mapping P2-B wrote to
//! `<home>/clash-verge.yaml`, which is where the group order and the members'
//! `use` scopes come from. It is empty until the app renders a profile, and the
//! view then falls back to the core's own order (`order_source: "fallback"`).

use std::{collections::BTreeMap, future::Future};

use clash_verge_proxy_view::{
    DelayHistory, GroupScope, ProviderSnapshot, ProxyCapabilities, ProxyProviderVehicleType,
    ProxySnapshot, ProxySubscriptionInfo, ProxyViewInput, ProxyViewV1,
};
use serde_yaml_ng::Mapping;
use tristr::alias::String as ViewString;

use crate::mihomo::{
    Result,
    models::{Proxies, Proxy, ProxyProvider, ProxyProviders, ProxyType, VehicleType},
};

/// [`load_proxy_view`] of upstream: both requests run together, and a
/// `providers` failure still yields a view (the page then says the list is
/// incomplete instead of showing nothing).
pub async fn load(
    rendered: Option<&Mapping>,
    proxies: impl Future<Output = Result<Proxies>>,
    providers: impl Future<Output = Result<ProxyProviders>>,
) -> Result<ProxyViewV1> {
    let (runtime_group_order, group_scopes) = runtime_groups(rendered);
    let (proxies, providers) = tokio::join!(proxies, providers);
    let proxies = proxies?;

    Ok(ProxyViewInput {
        runtime_group_order,
        group_scopes,
        proxies: proxies
            .proxies
            .into_iter()
            .map(|(name, proxy)| (name.into(), proxy_snapshot(proxy)))
            .collect(),
        providers: providers.ok().map(|providers| {
            providers
                .providers
                .into_iter()
                .filter_map(|(name, provider)| {
                    provider_snapshot(provider).map(|snapshot| (name.into(), snapshot))
                })
                .collect()
        }),
    }
    .into_view())
}

fn proxy_snapshot(proxy: Proxy) -> ProxySnapshot {
    ProxySnapshot {
        name: proxy.name.into(),
        proxy_type: match proxy.proxy_type {
            ProxyType::Unknown(value) => value.into(),
            proxy_type => proxy_type.as_str().into(),
        },
        all: proxy
            .all
            .map(|all| all.into_iter().map(Into::into).collect()),
        fixed: proxy.fixed.map(Into::into),
        hidden: proxy.hidden,
        icon: proxy.icon.map(Into::into),
        now: proxy.now.map(Into::into),
        test_url: proxy.test_url.map(Into::into),
        id: proxy.id.map(Into::into),
        history: proxy
            .history
            .into_iter()
            .map(|entry| DelayHistory {
                time: entry.time.into(),
                delay: entry.delay,
            })
            .collect(),
        capabilities: ProxyCapabilities {
            udp: proxy.udp,
            xudp: proxy.xudp,
            tfo: proxy.tfo,
            mptcp: proxy.mptcp,
            smux: proxy.smux,
        },
    }
}

/// A provider the view has no kind for drops out rather than lying: mihomo
/// gained `Compatible` after the view last listed kinds.
fn provider_snapshot(provider: ProxyProvider) -> Option<ProviderSnapshot> {
    let vehicle_type = match provider.vehicle_type {
        VehicleType::HTTP => ProxyProviderVehicleType::Http,
        VehicleType::File => ProxyProviderVehicleType::File,
        VehicleType::Inline => ProxyProviderVehicleType::Inline,
        _ => return None,
    };

    Some(ProviderSnapshot {
        vehicle_type,
        proxies: provider.proxies.into_iter().map(proxy_snapshot).collect(),
        updated_at: provider.updated_at.map(Into::into),
        subscription_info: provider
            .subscription_info
            .map(|info| ProxySubscriptionInfo {
                upload: info.upload,
                download: info.download,
                total: info.total,
                expire: info.expire,
            }),
    })
}

/// Upstream's `feat/proxy_view/groups.rs`: the groups in the order the config
/// declares them, and the providers each one draws from.
fn runtime_groups(config: Option<&Mapping>) -> (Vec<ViewString>, BTreeMap<ViewString, GroupScope>) {
    let mut order = Vec::new();
    let mut scopes = BTreeMap::new();
    let Some(config) = config else {
        return (order, scopes);
    };
    let Some(groups) = config
        .get("proxy-groups")
        .and_then(|groups| groups.as_sequence())
    else {
        return (order, scopes);
    };
    let mut all_providers = None;
    let flag =
        |group: &Mapping, key: &str| group.get(key).and_then(|value| value.as_bool()) == Some(true);

    for group in groups.iter().filter_map(|group| group.as_mapping()) {
        let Some(name) = group.get("name").and_then(|name| name.as_str()) else {
            continue;
        };
        let name = ViewString::from(name);
        // Mihomo sorts all providers when either flag replaces the explicit use list.
        let providers = if flag(group, "include-all") || flag(group, "include-all-providers") {
            all_providers
                .get_or_insert_with(|| {
                    let mut names = config
                        .get("proxy-providers")
                        .and_then(|providers| providers.as_mapping())
                        .into_iter()
                        .flat_map(|providers| providers.keys())
                        .filter_map(|name| name.as_str())
                        .map(ViewString::from)
                        .collect::<Vec<_>>();
                    names.sort();
                    names
                })
                .clone()
        } else {
            group
                .get("use")
                .and_then(|providers| providers.as_sequence())
                .into_iter()
                .flatten()
                .filter_map(|provider| provider.as_str())
                .map(ViewString::from)
                .collect()
        };
        let exclude_types = group
            .get("exclude-type")
            .and_then(|types| types.as_str())
            .filter(|types| !types.is_empty())
            .map(|types| types.split('|').map(ViewString::from).collect::<Vec<_>>())
            .unwrap_or_default();
        let scope = GroupScope {
            providers,
            exclude_types,
        };
        if scopes.insert(name.clone(), scope).is_none() && !name.is_empty() && name != "GLOBAL" {
            order.push(name);
        }
    }
    (order, scopes)
}

#[cfg(test)]
mod tests {
    use super::load;
    use crate::mihomo::{Error, models::Proxies};
    use std::future::ready;

    fn proxies() -> Proxies {
        serde_json::from_str(
            r#"{"proxies":{
                "GLOBAL":{"type":"Selector","all":["Select"]},
                "Select":{"type":"Selector","all":["shared"],"now":"shared"},
                "Another":{"type":"Selector","all":[]},
                "DIRECT":{"type":"Direct"}
            }}"#,
        )
        .expect("the core's own shape")
    }

    fn providers() -> crate::mihomo::models::ProxyProviders {
        serde_json::from_str(
            r#"{"providers":{"a":{"vehicleType":"HTTP","proxies":[{"name":"shared","type":"Direct"}]}}}"#,
        )
        .expect("the core's own shape")
    }

    /// Two providers holding a proxy of the same name: the group's `use` list
    /// decides which one a member resolves to, and the config's order decides
    /// where the group is drawn. Without the rendered config the view still
    /// lists every group, in the core's order.
    #[tokio::test]
    async fn the_rendered_config_orders_the_groups_and_scopes_their_providers() {
        let config: serde_yaml_ng::Mapping = serde_yaml_ng::from_str(
            "proxy-providers: {z: {}, a: {}}\n\
             proxy-groups:\n\
             - {name: GLOBAL}\n\
             - {name: Select, use: [a]}\n\
             - {name: Another}\n",
        )
        .expect("a rendered config");

        let scoped = load(Some(&config), ready(Ok(proxies())), ready(Ok(providers())))
            .await
            .expect("a view");
        assert_eq!(
            scoped
                .groups
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>(),
            ["Select", "Another"],
            "the config's order, with GLOBAL kept apart"
        );
        assert_eq!(
            scoped.order_source,
            clash_verge_proxy_view::ProxyViewOrderSource::Runtime
        );
        assert_eq!(scoped.groups[0].now.as_deref(), Some("shared"));

        let fallback = load(None, ready(Ok(proxies())), ready(Ok(providers())))
            .await
            .expect("a view");
        assert_eq!(
            fallback.order_source,
            clash_verge_proxy_view::ProxyViewOrderSource::Fallback
        );
        assert_eq!(fallback.groups.len(), 2, "a group is never dropped");
    }

    /// A providers request that failed is a view that says so, not an error:
    /// the page draws the groups the core reported.
    #[tokio::test]
    async fn an_unavailable_provider_list_still_yields_the_groups() {
        let view = load(
            None,
            ready(Ok(proxies())),
            ready(Err(Error::FailedResponse("providers unavailable".into()))),
        )
        .await
        .expect("a view without providers");
        assert_eq!(
            view.provider_state,
            clash_verge_proxy_view::ProxyViewProviderState::Unavailable
        );
        assert_eq!(view.groups.len(), 2);
    }
}
