//! The core's API as one call per thing the shell asks for (`docs/p2-runtime.md`
//! §1.5). Every function here is one request to the core the app runs, on its own
//! socket, and one sentence back when the core refuses or is not there.
//!
//! The numbers that change on their own are not here but in `streams`: a page
//! that asked for them would show what the request found, not what is happening.

use super::{ApiConfigs, ApiVersion, ProxyProviderInfo, RuleProviderInfo};
use crate::{
    mihomo::{
        self,
        models::{ProxyDelay, ProxyProviders, RuleProviders, VehicleType},
    },
    store,
};

/// Upstream's `DEFAULT_DELAY_TIMEOUT` (`src/utils/delay.ts:3`) and
/// `DEFAULT_TEST_URL` (`src/components/proxy/proxy-head.tsx:71`): what a delay
/// test uses when `verge.yaml` names neither.
const DELAY_TIMEOUT: u32 = 10_000;
const TEST_URL: &str = "http://cp.cloudflare.com/generate_204";

fn core() -> Result<&'static mihomo::Mihomo, String> {
    mihomo::app()
}

/// `GET /version`: the core's own name for itself.
pub async fn version() -> Result<ApiVersion, String> {
    let reply = core()?
        .get_version()
        .await
        .map_err(|error| error.to_string())?;
    Ok(ApiVersion {
        version: reply.version,
        meta: reply.meta,
    })
}

/// `GET /configs`: what mode the core is running and on which ports, which is
/// what the mode card switches and the clash-info card shows.
pub async fn configs() -> Result<ApiConfigs, String> {
    let config = core()?
        .get_base_config()
        .await
        .map_err(|error| error.to_string())?;
    Ok(ApiConfigs {
        // `ClashMode`'s `Display` is mihomo's own spelling: `rule`, `global`, `direct`.
        mode: config.mode.to_string(),
        mixed_port: config.mixed_port,
        log_level: config.log_level.to_string(),
    })
}

/// `GET /proxies` + `GET /providers/proxies`, as `ProxyViewV1`'s JSON: the group
/// list, its members, and the delay each was last measured at.
///
/// The rendered config (`store`'s runtime layer, which P2-B fills) is what gives
/// the groups their order; without it the view uses the core's.
pub async fn proxy_view() -> Result<String, String> {
    let view = load_view().await?;
    nsh_core::element::blocking(move || serde_json::to_string(&view))
        .await
        .map_err(|error| format!("the proxy view task failed: {error}"))?
        .map_err(|error| format!("the proxy view does not serialize: {error}"))
}

/// The assembled view every proxy-reading page works from (the proxies page's
/// JSON and the tests page's node list).
pub(super) async fn load_view() -> Result<clash_verge_proxy_view::ProxyViewV1, String> {
    let client = core()?;
    let runtime = store::config().runtime();
    let rendered = runtime.latest_arc();
    super::view::load(
        rendered.config.as_ref(),
        client.get_json::<super::view::ViewProxies>("/proxies"),
        client.get_json::<super::view::ViewProviders>("/providers/proxies"),
    )
    .await
    .map_err(|error| error.to_string())
}

/// `GET /providers/proxies`: the provider list for the proxies page's dialog,
/// sorted by name. The core lists its own groups as `Compatible` pseudo-providers;
/// those are dropped here exactly as the proxy view drops them (upstream's
/// `provider-button.tsx` only shows real providers).
pub async fn proxy_providers() -> Result<Vec<ProxyProviderInfo>, String> {
    let providers = core()?
        .get_proxy_providers()
        .await
        .map_err(|error| error.to_string())?;
    Ok(provider_infos(providers))
}

/// The core's provider timestamp as the shell receives it: the RFC 3339 text
/// it sent, or an empty string when it had none. Shared by proxy and rule
/// providers so both dialogs format the same value the same way.
fn provider_updated_at(updated_at: Option<String>) -> String {
    updated_at.unwrap_or_default()
}

fn provider_infos(providers: ProxyProviders) -> Vec<ProxyProviderInfo> {
    let mut infos: Vec<ProxyProviderInfo> = providers
        .providers
        .into_values()
        .filter(|provider| !matches!(provider.vehicle_type, VehicleType::Compatible))
        .map(|provider| ProxyProviderInfo {
            name: provider.name,
            provider_type: provider.provider_type.as_str().to_owned(),
            vehicle_type: provider.vehicle_type.as_str().to_owned(),
            updated_at: provider_updated_at(provider.updated_at),
            proxy_count: provider.proxies.len() as u32,
        })
        .collect();
    infos.sort_by(|left, right| left.name.cmp(&right.name));
    infos
}

/// `PUT /providers/proxies/{name}`: asks the core to fetch the provider again.
/// The core answers only once the fetch finished, so a fresh `proxyProviders()`
/// carries its new `updatedAt`.
pub async fn update_proxy_provider(name: String) -> Result<(), String> {
    core()?
        .update_proxy_provider(&name)
        .await
        .map_err(|error| error.to_string())
}

/// `GET /rules`: the rule list, for the rules page (P3). Its JSON is mihomo's
/// own shape, which `models::Rules` keeps field for field.
pub async fn rules() -> Result<String, String> {
    let rules = core()?
        .get_rules()
        .await
        .map_err(|error| error.to_string())?;
    serde_json::to_string(&rules)
        .map_err(|error| format!("the rule list does not serialize: {error}"))
}

/// `GET /providers/rules`: the rule provider list for the rules page's dialog,
/// sorted by name, with the same fields and timestamp handling as
/// [`proxy_providers`].
pub async fn rule_providers() -> Result<Vec<RuleProviderInfo>, String> {
    let providers = core()?
        .get_rule_providers()
        .await
        .map_err(|error| error.to_string())?;
    Ok(rule_provider_infos(providers))
}

fn rule_provider_infos(providers: RuleProviders) -> Vec<RuleProviderInfo> {
    let mut infos: Vec<RuleProviderInfo> = providers
        .providers
        .into_values()
        .map(|provider| RuleProviderInfo {
            name: provider.name,
            provider_type: provider.provider_type.as_str().to_owned(),
            vehicle_type: provider.vehicle_type.as_str().to_owned(),
            updated_at: provider_updated_at(Some(provider.updated_at)),
            rule_count: provider.rule_count,
            behavior: provider.behavior.as_str().to_owned(),
            format: provider.format.as_str().to_owned(),
        })
        .collect();
    infos.sort_by(|left, right| left.name.cmp(&right.name));
    infos
}

/// `PUT /providers/rules/{name}`: re-fetches one rule provider; the next
/// `rule_providers()` read carries its new `updatedAt`.
pub async fn update_rule_provider(name: String) -> Result<(), String> {
    core()?
        .update_rule_provider(&name)
        .await
        .map_err(|error| error.to_string())
}

/// `GET /proxies/{name}/delay` — or, for a node a provider holds,
/// `/providers/proxies/{provider}/{name}/healthcheck` — measuring one node in
/// milliseconds; `0` is mihomo's way of saying it timed out (upstream draws that
/// as `timeout`).
///
/// The core answers a provider's node only on the provider's own path (404
/// otherwise), which is why the page hands over the record's source
/// (`ProxyViewV1` says which) — upstream's `unifiedDelayCheck` picks the same two
/// calls by the same test.
///
/// The URL and timeout are `verge.yaml`'s `default_latency_test` /
/// `default_latency_timeout` when they are set, as the Tauri app uses them.
pub async fn delay(name: String, provider: String) -> Result<u32, String> {
    let (url, timeout) = latency_settings();
    measure(core()?, &name, &provider, &url, timeout).await
}

/// `verge.yaml`'s latency test URL and timeout, or upstream's defaults.
pub(super) fn latency_settings() -> (String, u32) {
    let verge = store::config().verge_snapshot();
    let url = verge
        .default_latency_test
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or(TEST_URL)
        .to_owned();
    let timeout = verge
        .default_latency_timeout
        .filter(|timeout| *timeout > 0)
        .map_or(DELAY_TIMEOUT, |timeout| timeout as u32);
    (url, timeout)
}

/// One delay measurement on the path upstream's `unifiedDelayCheck` picks: a
/// provider's node on the provider's healthcheck endpoint, everything else on
/// the proxy's own delay endpoint.
pub(super) async fn measure(
    client: &mihomo::Mihomo,
    name: &str,
    provider: &str,
    url: &str,
    timeout: u32,
) -> Result<u32, String> {
    let measured = match provider.is_empty() {
        true => client.delay_proxy_by_name(name, url, timeout).await,
        false => {
            client
                .healthcheck_node_in_provider(provider, name, url, timeout)
                .await
        }
    };
    let ProxyDelay { delay } = measured.map_err(|error| error.to_string())?;
    Ok(delay)
}

/// `PUT /proxies/{group}`: the group now uses `node`. mihomo answers 400 for a
/// group that cannot be chosen from, which is the sentence the page shows.
pub async fn select(group: String, node: String) -> Result<(), String> {
    core()?
        .select_node_for_group(&group, &node)
        .await
        .map_err(|error| error.to_string())
}

/// `PATCH /configs`: part of the core's settings, as JSON — `{"mode":"global"}`
/// when the mode card is switched. The core applies it without a restart, so
/// the page re-reads `configs()` rather than assuming it worked.
pub async fn patch_config(patch: String) -> Result<(), String> {
    let patch: serde_json::Value =
        serde_json::from_str(&patch).map_err(|error| format!("patchConfig: {error}"))?;
    core()?
        .patch_base_config(&patch)
        .await
        .map_err(|error| error.to_string())
}

/// `DELETE /connections/{id}`: closes one live connection. The next
/// `/connections` frame drops it.
pub async fn close_connection(id: String) -> Result<(), String> {
    core()?
        .close_connection(&id)
        .await
        .map_err(|error| error.to_string())
}

/// `DELETE /connections`: closes every live connection.
pub async fn close_all_connections() -> Result<(), String> {
    core()?
        .close_all_connections()
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{patch_config, provider_infos, rule_provider_infos};
    use crate::mihomo::models::{ProxyProviders, RuleProviders};

    /// The providers the dialog lists come from a real core's `/providers/proxies`
    /// snapshot: the File provider keeps its name, type, vehicle, timestamp and
    /// count, and the core's `Compatible` pseudo-providers stay out.
    #[test]
    fn providers_parse_from_the_core_snapshot() {
        let providers: ProxyProviders =
            serde_json::from_str(include_str!("../../tests/fixtures/providers.json"))
                .expect("a real core's provider list");
        let infos = provider_infos(providers);
        assert_eq!(infos.len(), 1, "{infos:?}");
        let file = &infos[0];
        assert_eq!(file.name, "fixture-provider");
        assert_eq!(file.provider_type, "Proxy");
        assert_eq!(file.vehicle_type, "File");
        assert_eq!(file.proxy_count, 1);
        assert_eq!(file.updated_at, "2026-12-14T17:56:23.406688635+08:00");
    }

    /// Rule providers come back in the same struct shape as proxy providers and
    /// share the timestamp field: names, kind, vehicle, count, behavior, format
    /// and timestamp all survive, sorted by name.
    #[test]
    fn rule_providers_parse_from_the_core_snapshot_sorted_by_name() {
        let providers: RuleProviders =
            serde_json::from_str(include_str!("../../tests/fixtures/rule-providers.json"))
                .expect("a real core's rule provider list");
        let infos = rule_provider_infos(providers);
        let names: Vec<&str> = infos.iter().map(|provider| provider.name.as_str()).collect();
        assert_eq!(names, ["fixture-domain", "fixture-http"], "{infos:?}");
        let domain = &infos[0];
        assert_eq!(domain.provider_type, "Rule");
        assert_eq!(domain.vehicle_type, "File");
        assert_eq!(domain.rule_count, 2);
        assert_eq!(domain.behavior, "Domain");
        assert_eq!(domain.format, "YamlRule");
        assert!(domain.updated_at.contains('T'), "{}", domain.updated_at);
        let http = &infos[1];
        assert_eq!(http.vehicle_type, "HTTP");
        assert_eq!(http.behavior, "Classical");
        assert_eq!(http.format, "TextRule");
    }

    /// A patch that is not JSON never reaches the core: the page's own mistake is
    /// answered where it was made.
    #[tokio::test]
    async fn a_patch_that_is_not_json_is_refused_before_the_core_sees_it() {
        let error = patch_config("{".into()).await.expect_err("not JSON");
        assert!(error.starts_with("patchConfig: "), "{error}");
    }
}

#[cfg(test)]
mod live {
    //! The calls the two pages make, against a real core: the one thing a fixture
    //! cannot prove. Ignored by default, because it starts a process and a socket:
    //!
    //!   cargo test --manifest-path ext/clash-verge-native/Cargo.toml -- --ignored live
    //!
    //! It needs the core `.tmp/core/verge-mihomo` (`.exe` on Windows; P2-C0's
    //! downloader puts it there) or `NSH_CLASH_CORE`, and it runs in `.tmp/api-live`
    //! (or a short temp home when a worktree path exceeds Unix's socket limit), its
    //! own home. The endpoint the client dials comes from `Paths::core_ipc()`
    //! (`store::install_for_tests`): a unix socket on Unix, a named pipe on Windows.

    use std::{
        path::{Path, PathBuf},
        time::Duration,
    };

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::store::Paths;

    fn core_name() -> &'static str {
        if cfg!(windows) {
            "verge-mihomo.exe"
        } else {
            "verge-mihomo"
        }
    }

    /// The project root: `cargo test` runs in the crate's directory, and the core the
    /// app would use lives at the root's `.tmp`.
    fn project() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn default_core() -> PathBuf {
        project().join(".tmp/core").join(core_name())
    }

    fn ipc_flag() -> &'static str {
        if cfg!(windows) {
            "-ext-ctl-pipe"
        } else {
            "-ext-ctl-unix"
        }
    }

    fn ipc_config_key() -> &'static str {
        if cfg!(windows) {
            "external-controller-pipe"
        } else {
            "external-controller-unix"
        }
    }

    /// A port nothing is listening on: bound to find it, then released for the core.
    async fn free_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        listener.local_addr().expect("an address").port()
    }

    /// A page that answers `204`, which is what a delay test asks for and all it needs:
    /// nothing here goes near the network.
    async fn serve_a_page() -> u16 {
        serve_page("204 No Content").await
    }

    /// A page that answers `200`, for the tests page's status-code check.
    async fn serve_ok_page() -> u16 {
        serve_page("200 OK").await
    }

    async fn serve_page(status: &'static str) -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let port = listener.local_addr().expect("an address").port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = [0u8; 1024];
                    let _ = socket.read(&mut request).await;
                    let reply = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n");
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        port
    }

    /// The core's own config: two nodes of its own, one group over them, and a rule that
    /// sends traffic out directly so nothing depends on a server.
    /// The live test's home: `.tmp/api-live` when its socket path fits Unix's
    /// limit, else a short temp directory (a long worktree path does not).
    fn live_home() -> PathBuf {
        let local = project().join(".tmp/api-live");
        if cfg!(windows) || local.join("verge-mihomo.sock").as_os_str().len() < 100 {
            local
        } else {
            std::env::temp_dir().join("clash-verge-nsh-api-live")
        }
    }

    fn core_config(socket: &Path, mixed: u16, page: u16) -> String {
        format!(
            "mixed-port: {mixed}\n\
             mode: rule\n\
             log-level: silent\n\
             {}: '{}'\n\
             proxies:\n\
             \x20 - {{name: node-a, type: http, server: 127.0.0.1, port: {page}}}\n\
             \x20 - {{name: node-b, type: socks5, server: 127.0.0.1, port: 1080}}\n\
             proxy-groups:\n\
             \x20 - {{name: Select, type: select, proxies: [node-a, node-b, DIRECT]}}\n\
             rules:\n\
             \x20 - MATCH,DIRECT\n",
            ipc_config_key(),
            socket.display()
        )
    }

    #[tokio::test]
    #[ignore = "starts a real core: run with `--ignored live`"]
    async fn the_pages_calls_change_the_core_and_the_streams_feed() {
        let core = std::env::var("NSH_CLASH_CORE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| default_core());
        assert!(
            core.is_file(),
            "no core at {}: P2-C0's downloader puts one in .tmp/core, or set NSH_CLASH_CORE",
            core.display()
        );

        let home = live_home();
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a home");
        let paths = Paths::at(&home);

        let page = serve_a_page().await;
        let mixed = free_port().await;
        std::fs::write(
            paths.verge(),
            format!("default_latency_test: \"http://127.0.0.1:{page}/\"\n"),
        )
        .expect("verge.yaml");
        let provider_file = home.join("provider.yaml");
        std::fs::write(
            &provider_file,
            "proxies:\n  - {name: provider-node, type: http, server: 127.0.0.1, port: 18080}\n",
        )
        .expect("a provider file");
        let socket = paths.core_ipc();
        // The macOS/Unix-sidecar socket can be shared by successive live runs.
        let _ = std::fs::remove_file(&socket);
        std::fs::write(
            paths.clash(),
            format!(
                "{}\nproxy-providers:\n  local:\n    type: file\n    path: {}\n",
                core_config(&socket, mixed, page),
                provider_file.display()
            ),
        )
        .expect("config.yaml");
        // The store the client and the delay test read: this home, not the app's.
        // Installed after the files so its first read sees this test's mixed port
        // and latency URL rather than the templates.
        crate::store::install_for_tests(paths.clone());

        let mut child = std::process::Command::new(&core)
            .arg("-d")
            .arg(&home)
            .arg("-f")
            .arg(paths.clash())
            .arg(ipc_flag())
            .arg(&socket)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("the core starts");
        #[cfg(not(windows))]
        {
            for _ in 0..100 {
                if socket.exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            assert!(socket.exists(), "no socket at {}", socket.display());
        }
        #[cfg(windows)]
        {
            let client = crate::core::ready::client(&socket).expect("the pipe client builds");
            crate::core::ready::wait(&client)
                .await
                .expect("the core answers on its named pipe");
        }

        // `GET /version` and `GET /configs`: what the clash-info and mode cards show.
        let version = version().await.expect("a version");
        assert!(version.version.starts_with('v'), "{version:?}");
        assert!(version.meta);
        let reported = configs().await.expect("configs");
        assert_eq!(reported.mixed_port, mixed);
        assert_eq!(reported.mode, "rule");

        // `PATCH /configs`: the mode card, one field at a time, and back.
        patch_config(r#"{"mode":"global"}"#.into())
            .await
            .expect("a patch");
        assert_eq!(configs().await.expect("configs").mode, "global");
        patch_config(r#"{"mode":"rule"}"#.into())
            .await
            .expect("a patch");
        assert_eq!(configs().await.expect("configs").mode, "rule");

        // The proxies page's data: the group, its members, and the node it uses.
        let drawn: serde_json::Value =
            serde_json::from_str(&proxy_view().await.expect("a view")).expect("the view's JSON");
        let groups = drawn["groups"].as_array().expect("groups");
        assert!(
            groups.iter().any(|group| group["name"] == "Select"),
            "{groups:?}"
        );
        let select_group = || {
            groups
                .iter()
                .find(|group| group["name"] == "Select")
                .expect("the group")
        };
        assert_eq!(select_group()["now"], "node-a");

        // `GET /providers/proxies` and `PUT /providers/proxies/{name}`: the
        // provider dialog's list and its update action. The local file provider
        // starts with an empty `updatedAt` and the core stamps it on update.
        let providers = proxy_providers().await.expect("providers");
        assert!(
            providers.iter().any(|provider| provider.name == "local"
                && provider.vehicle_type == "File"
                && provider.proxy_count == 1),
            "{providers:?}"
        );
        let before = providers
            .iter()
            .find(|provider| provider.name == "local")
            .map(|provider| provider.updated_at.clone())
            .unwrap_or_default();
        update_proxy_provider("local".into())
            .await
            .expect("the provider update");
        let after = proxy_providers()
            .await
            .expect("providers")
            .into_iter()
            .find(|provider| provider.name == "local")
            .map(|provider| provider.updated_at)
            .unwrap_or_default();
        assert!(!after.is_empty(), "the core stamped updatedAt");
        assert_ne!(before, after, "updatedAt changed after the refresh");

        // `PUT /proxies/{group}`: the press on a node, and the core's own answer that it
        // took it — a second read, not the value `select` was given.
        select_node_for_group_through(&drawn).await;

        // `GET /proxies/DIRECT/delay`: the refresh action, measured against the local page.
        let measured = delay("DIRECT".into(), String::new())
            .await
            .expect("a delay");
        assert!(measured > 0, "DIRECT reached the page in {measured}ms");

        // The tests page: all nodes of a group measured concurrently, and one
        // website HEAD through the mixed port answering with its real status code.
        let group_delays = crate::api::delay_nodes("Select".into())
            .await
            .expect("group delays");
        assert_eq!(group_delays.len(), 3, "{group_delays:?}");
        assert!(
            group_delays
                .iter()
                .any(|node| node.proxy_name == "DIRECT" && node.delay > 0),
            "{group_delays:?}"
        );
        let ok_page = serve_ok_page().await;
        let site = crate::api::test_delay(format!("http://127.0.0.1:{ok_page}/site")).await;
        assert_eq!(site.status, 200, "{site:?}");
        assert!(site.error.is_empty(), "{site:?}");
        assert!(site.delay_ms >= 1 && site.delay_ms < 10_000, "{site:?}");

        // The two streams the home page follows: a frame each, from the real socket.
        let (sender, mut frames) = tokio::sync::mpsc::unbounded_channel::<String>();
        crate::mihomo::app()
            .expect("a client")
            .ws_traffic(move |text| {
                let _ = sender.send(text.to_owned());
            })
            .await
            .expect("the traffic stream opens");
        let frame = tokio::time::timeout(Duration::from_secs(5), frames.recv())
            .await
            .expect("a traffic frame within 5s")
            .expect("a frame");
        let _: crate::mihomo::models::Traffic = serde_json::from_str(&frame).expect("a sample");

        // The sidebar's memory line: a frame of `/memory` that parses into what it shows.
        let (sender, mut frames) = tokio::sync::mpsc::unbounded_channel::<String>();
        crate::mihomo::app()
            .expect("a client")
            .ws_memory(move |text| {
                let _ = sender.send(text.to_owned());
            })
            .await
            .expect("the memory stream opens");
        let memory = loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), frames.recv())
                .await
                .expect("a memory frame within 5s")
                .expect("a frame");
            let sample: crate::mihomo::models::Memory =
                serde_json::from_str(&frame).expect("a memory sample");
            // The core's first frame can report nothing yet; the next one has the heap.
            if sample.inuse > 0 {
                break crate::api::Memory::from(sample);
            }
        };
        assert!(memory.inuse > 0, "{memory:?}");

        // The connections page's stream and the two close actions. mihomo only
        // tracks traffic that enters a tunnel (`CONNECT`), so the target is a
        // local listener that accepts and holds the tunnelled socket.
        let tunnel = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a tunnel target");
        let tunnel_port = tunnel.local_addr().expect("an address").port();
        let hold = tokio::spawn(async move {
            let mut sockets = Vec::new();
            while let Ok((socket, _)) = tunnel.accept().await {
                sockets.push(socket);
            }
        });
        let _tunnel = open_tunnel(mixed, tunnel_port).await;
        let (sender, mut frames) = tokio::sync::mpsc::unbounded_channel::<String>();
        crate::mihomo::app()
            .expect("a client")
            .ws_connections(move |text| {
                let _ = sender.send(text.to_owned());
            })
            .await
            .expect("the connections stream opens");
        let connection = loop {
            let open = next_connections(&mut frames).await;
            if let Some(connection) = open
                .into_iter()
                .find(|c| c.metadata.inbound_name == "DEFAULT-MIXED")
            {
                break connection;
            }
        };
        assert!(!connection.id.is_empty());
        assert!(!connection.metadata.destination_ip.is_empty());
        assert!(!connection.rule.is_empty());
        assert!(!connection.chains.is_empty());
        assert!(!connection.start.is_empty());

        // Closing one connection: gone from `/connections` and the next pushed frame.
        close_connection(connection.id.clone())
            .await
            .expect("close one");
        let remaining = crate::mihomo::app()
            .expect("a client")
            .get_connections()
            .await
            .expect("connections after close");
        assert!(
            remaining
                .connections
                .unwrap_or_default()
                .iter()
                .all(|c| c.id != connection.id),
            "the closed connection is still listed"
        );
        loop {
            if next_connections(&mut frames)
                .await
                .iter()
                .all(|c| c.id != connection.id)
            {
                break;
            }
        }

        // Closing all: two fresh tunnels, then neither survives.
        let _second = open_tunnel(mixed, tunnel_port).await;
        let _third = open_tunnel(mixed, tunnel_port).await;
        loop {
            if next_connections(&mut frames).await.len() >= 2 {
                break;
            }
        }
        close_all_connections().await.expect("close all");
        let after = crate::mihomo::app()
            .expect("a client")
            .get_connections()
            .await
            .expect("connections after close all");
        assert!(
            after.connections.as_deref().unwrap_or_default().is_empty(),
            "connections remain after close all: {after:?}"
        );
        hold.abort();

        let _ = child.kill();
        let _ = child.wait();
        #[cfg(not(windows))]
        let _ = std::fs::remove_file(&socket);
        #[cfg(windows)]
        let _ = &socket;
    }

    /// A `CONNECT` tunnel through the mixed port, held open by the caller;
    /// mihomo registers it in `/connections` once it enters the tunnel.
    async fn open_tunnel(mixed: u16, target: u16) -> tokio::net::TcpStream {
        let mut client = tokio::net::TcpStream::connect(("127.0.0.1", mixed))
            .await
            .expect("the mixed port accepts");
        let request =
            format!("CONNECT 127.0.0.1:{target} HTTP/1.1\r\nHost: 127.0.0.1:{target}\r\n\r\n");
        client
            .write_all(request.as_bytes())
            .await
            .expect("the CONNECT request is written");
        let mut response = Vec::new();
        let mut buffer = [0u8; 512];
        while !response.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = client.read(&mut buffer).await.expect("the CONNECT reply");
            assert!(read > 0, "the mixed port closed before replying");
            response.extend_from_slice(&buffer[..read]);
        }
        let text = String::from_utf8_lossy(&response);
        assert!(text.starts_with("HTTP/1.1 200"), "{text}");
        client
    }

    /// The next pushed connection list that parses, skipping frames this test
    /// does not care about (for example an error text).
    async fn next_connections(
        frames: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
    ) -> Vec<crate::mihomo::models::Connection> {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), frames.recv())
                .await
                .expect("a connections frame within 5s")
                .expect("a frame");
            if let Ok(parsed) = serde_json::from_str::<crate::mihomo::models::Connections>(&frame) {
                return parsed.connections.unwrap_or_default();
            }
        }
    }

    /// The press, through the function the page calls, then a fresh read of the view.
    async fn select_node_for_group_through(_drawn: &serde_json::Value) {
        select("Select".into(), "node-b".into())
            .await
            .expect("the switch");
        let after: serde_json::Value =
            serde_json::from_str(&proxy_view().await.expect("a view")).expect("the view's JSON");
        let select = after["groups"]
            .as_array()
            .expect("groups")
            .iter()
            .find(|group| group["name"] == "Select")
            .expect("the group");
        assert_eq!(select["now"], "node-b", "the core kept the choice");
    }
}
