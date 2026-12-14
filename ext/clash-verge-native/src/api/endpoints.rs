//! The core's API as one call per thing the shell asks for (`docs/p2-runtime.md`
//! §1.5). Every function here is one request to the core the app runs, on its own
//! socket, and one sentence back when the core refuses or is not there.
//!
//! The numbers that change on their own are not here but in `streams`: a page
//! that asked for them would show what the request found, not what is happening.

use super::{ApiConfigs, ApiVersion};
use crate::{
    mihomo::{self, models::ProxyDelay},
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
    let client = core()?;
    let runtime = store::config().runtime();
    let rendered = runtime.latest_arc();
    let view = super::view::load(
        rendered.config.as_ref(),
        client.get_proxies(),
        client.get_proxy_providers(),
    )
    .await
    .map_err(|error| error.to_string())?;
    serde_json::to_string(&view)
        .map_err(|error| format!("the proxy view does not serialize: {error}"))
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
    let verge = store::config().verge_snapshot();
    let url = verge
        .default_latency_test
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or(TEST_URL);
    let timeout = verge
        .default_latency_timeout
        .filter(|timeout| *timeout > 0)
        .map_or(DELAY_TIMEOUT, |timeout| timeout as u32);

    let measured = match provider.is_empty() {
        true => core()?.delay_proxy_by_name(&name, url, timeout).await,
        false => {
            core()?
                .healthcheck_node_in_provider(&provider, &name, url, timeout)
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

#[cfg(test)]
mod tests {
    use super::patch_config;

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
    //! It needs the core `.tmp/core/verge-mihomo` (P2-C0's downloader puts it there)
    //! or `NSH_CLASH_CORE`, and it runs in `.tmp/api-live`, its own home, which is
    //! also the socket the client dials (`store::install_for_tests`).

    use std::{
        path::{Path, PathBuf},
        time::Duration,
    };

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::store::Paths;

    const CORE: &str = ".tmp/core/verge-mihomo";

    /// The project root: `cargo test` runs in the crate's directory, and the core the
    /// app would use lives at the root's `.tmp`.
    fn project() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// A port nothing is listening on: bound to find it, then released for the core.
    async fn free_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        listener.local_addr().expect("an address").port()
    }

    /// A page that answers `204`, which is what a delay test asks for and all it needs:
    /// nothing here goes near the network.
    async fn serve_a_page() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let port = listener.local_addr().expect("an address").port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = [0u8; 1024];
                    let _ = socket.read(&mut request).await;
                    let _ = socket
                        .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                        .await;
                });
            }
        });
        port
    }

    /// The core's own config: two nodes of its own, one group over them, and a rule that
    /// sends traffic out directly so nothing depends on a server.
    fn core_config(socket: &Path, mixed: u16, page: u16) -> String {
        format!(
            "mixed-port: {mixed}\n\
             mode: rule\n\
             log-level: silent\n\
             external-controller-unix: {}\n\
             proxies:\n\
             \x20 - {{name: node-a, type: http, server: 127.0.0.1, port: {page}}}\n\
             \x20 - {{name: node-b, type: socks5, server: 127.0.0.1, port: 1080}}\n\
             proxy-groups:\n\
             \x20 - {{name: Select, type: select, proxies: [node-a, node-b, DIRECT]}}\n\
             rules:\n\
             \x20 - MATCH,DIRECT\n",
            socket.display()
        )
    }

    #[tokio::test]
    #[ignore = "starts a real core: run with `--ignored live`"]
    async fn the_pages_calls_change_the_core_and_the_streams_feed() {
        let core = std::env::var("NSH_CLASH_CORE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| project().join(CORE));
        assert!(
            core.is_file(),
            "no core at {}: P2-C0's downloader puts one in {CORE}, or set NSH_CLASH_CORE",
            core.display()
        );

        let home = project().join(".tmp/api-live");
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a home");
        let paths = Paths::at(&home);
        // The store the client and the delay test read: this home, not the app's.
        crate::store::install_for_tests(paths.clone());

        let page = serve_a_page().await;
        let mixed = free_port().await;
        std::fs::write(
            paths.verge(),
            format!("default_latency_test: \"http://127.0.0.1:{page}/\"\n"),
        )
        .expect("verge.yaml");
        let socket = paths.core_ipc();
        std::fs::write(paths.clash(), core_config(&socket, mixed, page)).expect("config.yaml");

        let mut child = std::process::Command::new(&core)
            .arg("-d")
            .arg(&home)
            .arg("-f")
            .arg(paths.clash())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("the core starts");
        for _ in 0..100 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(socket.exists(), "no socket at {}", socket.display());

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

        // `PUT /proxies/{group}`: the press on a node, and the core's own answer that it
        // took it — a second read, not the value `select` was given.
        select_node_for_group_through(&drawn).await;

        // `GET /proxies/DIRECT/delay`: the refresh action, measured against the local page.
        let measured = delay("DIRECT".into(), String::new())
            .await
            .expect("a delay");
        assert!(measured > 0, "DIRECT reached the page in {measured}ms");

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

        let _ = child.kill();
        let _ = child.wait();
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
