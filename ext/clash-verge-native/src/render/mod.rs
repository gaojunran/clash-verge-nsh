//! The rendering chain (`docs/p2-runtime.md` §1.3, §2 P2-B): what turns the
//! current profile into the one file the core reads.
//!
//! ```text
//! profiles.yaml → the current profile's body (store::profiles)
//!   + Merge / Script / Rules / Proxies / Groups (chain.rs, with the file cache)
//!   + config.yaml's GUI settings and verge.yaml's switches (render settings)
//!   ──► clash_verge_config_render::render, scripts run by clash_verge_profile_script
//!   ──► provider paths, tunnels, YAML (write.rs)
//!   ──► <home>/clash-verge.yaml
//! ```
//!
//! The renderer, the script engine and the provider-path fix are upstream's
//! crates; this file only assembles their inputs, so what the core reads matches
//! what the Tauri app would have written.
//!
//! Not here, on purpose: the DNS override (`dns_config.yaml`) is passed as `None`
//! and upstream's discarded-keys toast becomes the per-item logs the caller
//! already receives.

use nsh_core::prelude::JsObject;

/// What `Native.generateConfig()` resolves with.
#[derive(Debug, Clone, JsObject)]
pub struct Generated {
    /// `<home>/clash-verge.yaml`: the file the core must be pointed at.
    pub path: String,
    /// The keys the pipeline produced, sorted (upstream's `exists_keys`).
    pub keys: Vec<String>,
    /// Per chain item, one line per message: `"warn: …"`. The renderer notes a
    /// key it discarded from a merge or script here.
    pub logs: serde_json::Value,
}

/// What `Native.profileSummary()` returns.
#[derive(Debug, Clone, JsObject)]
pub struct ProfileSummary {
    /// The uid of the profile being rendered, if `profiles.yaml` names one.
    pub current: Option<String>,
    /// Every entry of `profiles.yaml`, in the order it renders them.
    pub items: Vec<ProfileEntry>,
    /// The chain items the current profile renders through.
    pub chain: ChainSummary,
}

/// One entry of `profiles.yaml` (`clash_verge_profile::PrfItem`), as the page
/// lists it.
#[derive(Debug, Clone, JsObject)]
pub struct ProfileEntry {
    pub uid: String,
    pub name: String,
    /// `remote` / `local` / `merge` / `script`.
    #[prop(rename = "type")]
    pub kind: String,
    /// Unix seconds of the last write, when the file says.
    pub updated: Option<usize>,
    /// A remote entry's subscription URL.
    pub url: Option<String>,
    /// A remote entry's traffic usage, when the response sent `subscription-userinfo`.
    pub extra: Option<ProfileUsage>,
    /// Whether the scheduled timer refreshes this remote subscription.
    pub auto_update: bool,
}

/// Subscription traffic usage (`clash_verge_profile::PrfExtra`).
#[derive(Debug, Clone, Copy, Default, JsObject)]
pub struct ProfileUsage {
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire: u64,
}

/// What `Native.updateAllProfiles()` resolves with: the refreshed summary and
/// the remote profiles that could not be updated.
#[derive(Debug, Clone, JsObject)]
pub struct ProfileUpdateAll {
    pub summary: ProfileSummary,
    pub failures: Vec<ProfileUpdateFailure>,
}

/// One remote profile that failed during `Native.updateAllProfiles()`.
#[derive(Debug, Clone, JsObject)]
pub struct ProfileUpdateFailure {
    pub uid: String,
    pub name: String,
    pub message: String,
}

/// What `Native.saveProfileFile()` resolves with: the updated summary and the
/// rendered runtime config when the saved item takes part in it.
#[derive(Debug, Clone, JsObject)]
pub struct ProfileFileSaved {
    pub summary: ProfileSummary,
    pub generated: Option<Generated>,
}

/// The uids the renderer reads for the current profile, with upstream's
/// fallbacks when it names none.
#[derive(Debug, Clone, Default, JsObject)]
pub struct ChainSummary {
    pub merge: String,
    pub script: String,
    pub rules: String,
    pub proxies: String,
    pub groups: String,
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{ChainSummary, Generated, ProfileSummary};

    /// The web build has no data directory (`docs/p2-runtime.md` §1.6), so there
    /// is no `profiles.yaml` to read and no file to write.
    const NO_FILES: &str =
        "the config renderer needs a native target: the web build has no data directory";

    pub fn summary() -> ProfileSummary {
        ProfileSummary {
            current: None,
            items: Vec::new(),
            chain: ChainSummary::default(),
        }
    }

    pub async fn generate() -> Result<Generated, String> {
        Err(NO_FILES.into())
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{generate, summary};

#[cfg(not(target_arch = "wasm32"))]
pub use native::{generate, summary};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{render_current, summary_at};

#[cfg(not(target_arch = "wasm32"))]
mod chain;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod write;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::{
        collections::{BTreeMap, HashMap, HashSet},
        sync::Arc,
    };

    use clash_verge_config_render::{
        ChainItem, ChainType, ITEM_SCRIPT, RenderProfile, RenderSettings, RenderedConfig, SeqMap,
    };
    use clash_verge_profile::IProfiles;
    use serde_yaml_ng::Mapping;

    use super::{ChainSummary, Generated, ProfileEntry, ProfileSummary, chain, write};
    use crate::store::{
        Config, IRuntime, Paths, RuntimeGroups, clash::IClashTemp, profiles,
        profiles::ChainUids, verge::IVerge,
    };

    /// The store's own chain logs: per chain item, `(level, message)`.
    type ChainLogs = HashMap<String, Vec<(String, String)>>;

    pub fn summary() -> ProfileSummary {
        summary_at(crate::store::config())
    }

    pub(crate) fn summary_at(store: &Config) -> ProfileSummary {
        let profiles = store.profiles_snapshot();
        let items = profiles
            .items
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|item| ProfileEntry {
                uid: item.uid.as_deref().unwrap_or_default().to_owned(),
                name: item.name.as_deref().unwrap_or_default().to_owned(),
                kind: item.itype.as_deref().unwrap_or_default().to_owned(),
                updated: item.updated,
                url: item.url.as_deref().map(str::to_owned),
                extra: item.extra.map(|extra| super::ProfileUsage {
                    upload: extra.upload,
                    download: extra.download,
                    total: extra.total,
                    expire: extra.expire,
                }),
                auto_update: item.itype.as_deref() == Some("remote")
                    && item
                        .option
                        .as_ref()
                        .and_then(|option| option.allow_auto_update)
                        .unwrap_or(true),
            })
            .collect();
        let current = profiles.current.as_deref().map(str::to_owned);
        let chain = profiles
            .current
            .as_deref()
            .and_then(|uid| profiles.get_item(uid).ok())
            .map(|item| ChainSummary::from(ChainUids::of(Some(item))))
            .unwrap_or_default();

        ProfileSummary {
            current,
            items,
            chain,
        }
    }

    pub async fn generate() -> Result<Generated, String> {
        generate_at(crate::store::config()).await
    }

    /// Renders whatever is on disk, so a hand edit of `config.yaml` or of a
    /// profile takes effect on the next generate. Upstream renders the drafts its
    /// own UI writes; P2 has no such UI yet, and the files are the only input.
    pub(super) async fn generate_at(store: &Config) -> Result<Generated, String> {
        crate::perf::mark("render-generate-start");
        // The reload below replaces committed layers, so it belongs to one
        // transaction with the runtime replacement at the end.
        let _write = crate::store::lock_write().await;
        crate::perf::mark("render-lock-acquired");
        store
            .reload()
            .map_err(|error| format!("reading the config store: {error}"))?;
        crate::perf::mark("render-reloaded");
        render_current(store).await
    }

    /// Renders from the store's current layers without re-reading the files: the
    /// shared apply pipeline calls this while its profiles draft is uncommitted
    /// (and already holds the write lock).
    pub(crate) async fn render_current(store: &Config) -> Result<Generated, String> {
        crate::perf::mark("render-current-start");
        let profiles = store.profiles_snapshot();
        let proxy_chain = store.runtime_snapshot().proxy_chain;
        let (mut rendered, keys, logs) = render_runtime_config(store, &profiles)
            .await
            .map_err(|error| format!("rendering the profile: {error}"))?;
        crate::perf::mark("render-pipeline-done");
        if !proxy_chain.is_empty() {
            crate::store::chain::apply(&mut rendered, &proxy_chain, false)?;
        }
        let groups = RuntimeGroups::from_config(&rendered);
        let path = write::write(store.paths(), &mut rendered)
            .map_err(|error| format!("writing the runtime config: {error}"))?;
        crate::perf::mark("render-written");
        drop(rendered);

        store.replace_runtime(IRuntime {
            groups: Some(groups),
            exists_keys: keys.clone(),
            chain_logs: logs.clone(),
            proxy_chain,
        });
        crate::perf::mark("render-replaced");

        let mut keys: Vec<String> = keys.iter().map(String::from).collect();
        keys.sort();

        Ok(Generated {
            path: path.to_string_lossy().into_owned(),
            keys,
            logs: logs_json(logs),
        })
    }

    /// The chain logs as TSX takes them: `{ <uid>: ["warn: …"] }`, one line per
    /// message. A `uid` of `""` is a chain item the profile did not name, so the
    /// renderer used its default.
    fn logs_json(logs: ChainLogs) -> serde_json::Value {
        let lines: BTreeMap<String, Vec<String>> = logs
            .into_iter()
            .map(|(uid, entries)| {
                let entries = entries
                    .into_iter()
                    .map(|(level, message)| format!("{level}: {message}"))
                    .collect();
                (uid, entries)
            })
            .collect();
        serde_json::to_value(lines).unwrap_or(serde_json::Value::Null)
    }

    /// Upstream's `render_runtime_config` (`src-tauri/src/enhance/mod.rs:248`)
    /// without the DNS override, which P2 passes as `None`.
    async fn render_runtime_config(
        store: &Config,
        profiles: &IProfiles,
    ) -> Result<(Mapping, HashSet<String>, ChainLogs), String> {
        let settings = settings(&store.clash_snapshot(), &store.verge_snapshot());
        let profile = collect_profile_items(store.paths(), profiles).await?;
        crate::perf::mark("render-profile-read");
        let RenderedConfig {
            config,
            exists_keys,
            logs,
            // The per-item notes already name every key a merge or script tried
            // to set; upstream's toast only summarizes them.
            discarded_keys: _,
        } = clash_verge_config_render::render(
            profile,
            settings,
            None,
            clash_verge_profile_script::execute,
        )
        .await;
        crate::perf::mark("render-pipeline-ran");

        let logs = logs
            .into_iter()
            .map(|(uid, entries)| {
                let entries = entries
                    .into_iter()
                    .map(|(level, message)| (String::from(level), String::from(message)))
                    .collect();
                (String::from(uid), entries)
            })
            .collect();

        // The upstream crates spell strings with `tristr` (`tristr::alias::String`);
        // the store and TSX take `std` ones.
        let exists_keys = exists_keys
            .iter()
            .map(|key| key.as_str().to_owned())
            .collect();

        Ok((config, exists_keys, logs))
    }

    /// Upstream's `get_config_values` (`src-tauri/src/enhance/mod.rs:76`): which
    /// GUI switches the renderer applies on top of the profile.
    fn settings(clash: &IClashTemp, verge: &IVerge) -> RenderSettings {
        RenderSettings {
            clash_config: clash.0.clone(),
            enable_tun: verge.enable_tun_mode.unwrap_or(false),
            enable_builtin: verge.enable_builtin_enhanced.unwrap_or(true),
            socks_enabled: verge.verge_socks_enabled.unwrap_or(false),
            http_enabled: verge.verge_http_enabled.unwrap_or(false),
            enable_external_controller: verge.enable_external_controller.unwrap_or(false),
            #[cfg(not(target_os = "windows"))]
            redir_enabled: verge.verge_redir_enabled.unwrap_or(false),
            #[cfg(target_os = "linux")]
            tproxy_enabled: verge.verge_tproxy_enabled.unwrap_or(false),
        }
    }

    /// Upstream's `collect_profile_items` (`src-tauri/src/enhance/mod.rs:134`):
    /// the body plus the seven chain items, each falling back to an empty one so
    /// a profile with no companions still renders.
    async fn collect_profile_items(
        paths: &Paths,
        profiles: &IProfiles,
    ) -> Result<RenderProfile, String> {
        let Some(current) = profiles.current.as_deref() else {
            return Ok(default_profile());
        };
        let body = profiles::current_body(paths, profiles).await?;
        let item = profiles
            .get_item(current)
            .map_err(|_| format!("profiles.yaml has no entry \"{current}\""))?;
        let uids = ChainUids::of(Some(item));
        let name = item.name.clone().unwrap_or_default();

        let RenderProfile {
            merge_item: default_merge,
            script_item: default_script,
            rules_item: default_rules,
            proxies_item: default_proxies,
            groups_item: default_groups,
            global_merge: default_global_merge,
            global_script: default_global_script,
            ..
        } = default_profile();

        Ok(RenderProfile {
            config: body,
            merge_item: chain_item_or_default(paths, profiles, &uids.merge, || default_merge).await,
            script_item: chain_item_or_default(paths, profiles, &uids.script, || default_script)
                .await,
            rules_item: chain_item_or_default(paths, profiles, &uids.rules, || default_rules).await,
            proxies_item: chain_item_or_default(paths, profiles, &uids.proxies, || default_proxies)
                .await,
            groups_item: chain_item_or_default(paths, profiles, &uids.groups, || default_groups)
                .await,
            global_merge: chain_item_or_default(paths, profiles, "Merge", || default_global_merge)
                .await,
            global_script: chain_item_or_default(paths, profiles, "Script", || {
                default_global_script
            })
            .await,
            profile_name: name,
        })
    }

    /// The item `uid` names, or the empty default. A file that cannot be read is
    /// not an error: the profile still renders, without that enhancement.
    async fn chain_item_or_default(
        paths: &Paths,
        profiles: &IProfiles,
        uid: &str,
        fallback: impl FnOnce() -> Arc<ChainItem>,
    ) -> Arc<ChainItem> {
        match profiles.get_item(uid) {
            Ok(item) => chain::load_chain_item(&paths.profiles, item)
                .await
                .unwrap_or_else(fallback),
            Err(_) => fallback(),
        }
    }

    /// Upstream's `default_profile` (`src-tauri/src/enhance/mod.rs:30`): the empty
    /// chain the fixed `Merge` and `Script` entries start from.
    fn default_profile() -> RenderProfile {
        let item = |uid: &str, data: ChainType| {
            Arc::new(ChainItem {
                uid: uid.into(),
                data,
            })
        };
        RenderProfile {
            config: Mapping::new(),
            profile_name: "".into(),
            merge_item: item("", ChainType::Merge(Mapping::new())),
            script_item: item("", ChainType::Script(ITEM_SCRIPT.into())),
            rules_item: item("", ChainType::Rules(SeqMap::default())),
            proxies_item: item("", ChainType::Proxies(SeqMap::default())),
            groups_item: item("", ChainType::Groups(SeqMap::default())),
            global_merge: item("Merge", ChainType::Merge(Mapping::new())),
            global_script: item("Script", ChainType::Script(ITEM_SCRIPT.into())),
        }
    }

    impl From<ChainUids> for ChainSummary {
        fn from(uids: ChainUids) -> Self {
            Self {
                merge: uids.merge,
                script: uids.script,
                rules: uids.rules,
                proxies: uids.proxies,
                groups: uids.groups,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::native::{generate_at, summary_at};
    use crate::store::{Config, Paths, ensure_defaults, io};

    /// A subscription as P3's downloader would leave it: two proxies, one group,
    /// two rules, and the two fixed enhancement items.
    const SUBSCRIPTION: &str = r#"
proxies:
  - name: one
    type: ss
    server: 127.0.0.1
    port: 8388
    cipher: aes-128-gcm
    password: one
  - name: two
    type: ss
    server: 127.0.0.1
    port: 8389
    cipher: aes-128-gcm
    password: two
proxy-groups:
  - name: Group
    type: select
    proxies: [one, two]
rules:
  - DOMAIN,example.com,one
  - MATCH,Group
"#;

    /// `mode` and `log-level` are the app's own (`CONTROL_PLANE_KEYS`): the
    /// renderer reverts them and says so, which is what the logs below assert.
    /// `tcp-concurrent` and `geodata-mode` are the profile's to set, so they prove
    /// the merge and the script both ran.
    const MERGE: &str = "mode: global\ntcp-concurrent: true\n";
    const SCRIPT: &str = r#"function main(config, profileName) {
  config['log-level'] = 'debug';
  config['geodata-mode'] = true;
  return config;
}
"#;

    fn home() -> (tempfile::TempDir, Paths) {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("the first launch creates its files");
        std::fs::write(paths.profiles.join("sub.yaml"), SUBSCRIPTION).expect("a subscription");
        std::fs::write(
            paths.profiles_index(),
            "current: sub\nitems:\n  - uid: sub\n    type: local\n    name: Sub\n    file: sub.yaml\n  \
             - uid: Merge\n    type: merge\n    name: Merge\n    file: Merge.yaml\n  \
             - uid: Script\n    type: script\n    name: Script\n    file: Script.js\n",
        )
        .expect("an index");
        std::fs::write(paths.profiles.join("Merge.yaml"), MERGE).expect("a merge");
        std::fs::write(paths.profiles.join("Script.js"), SCRIPT).expect("a script");
        (tmp, paths)
    }

    fn written(paths: &Paths) -> serde_yaml_ng::Mapping {
        let text = std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).expect("YAML");
        value.as_mapping().cloned().expect("a mapping")
    }

    fn keys_of(map: &serde_yaml_ng::Mapping, key: &str) -> usize {
        map.get(key)
            .and_then(|value| value.as_sequence())
            .map(Vec::len)
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn a_profile_renders_through_its_merge_and_script_and_the_gui_settings() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());

        let generated = generate_at(&store).await.expect("the profile renders");

        assert_eq!(
            generated.path,
            paths.runtime_config.to_string_lossy(),
            "the file is the one the core reads"
        );
        let text = std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");
        assert!(
            text.starts_with("# Generated by Clash Verge\n"),
            "the upstream header comes first: {text}"
        );

        let config = written(&paths);
        assert_eq!(keys_of(&config, "proxies"), 2, "both proxies: {config:?}");
        assert_eq!(keys_of(&config, "proxy-groups"), 1, "the one group");
        assert_eq!(keys_of(&config, "rules"), 2, "both rules");
        let groups = store
            .runtime_snapshot()
            .groups
            .expect("the runtime keeps the group summary");
        assert_eq!(groups.order, ["Group"], "the config's group order");

        let port = config.get("mixed-port").and_then(|value| value.as_u64());
        assert_eq!(port, Some(7897), "config.yaml's mixed port: {config:?}");

        let setting = |key: &str| {
            config
                .get(key)
                .cloned()
                .unwrap_or(serde_yaml_ng::Value::Null)
        };
        assert_eq!(
            setting("tcp-concurrent"),
            serde_yaml_ng::Value::Bool(true),
            "the merge ran"
        );
        assert_eq!(
            setting("geodata-mode"),
            serde_yaml_ng::Value::Bool(true),
            "the script ran"
        );
        assert_eq!(
            setting("mode"),
            serde_yaml_ng::Value::String("rule".into()),
            "a profile cannot move a key the app owns"
        );

        assert!(
            generated.keys.iter().any(|key| key == "proxies"),
            "the keys name what the pipeline saw: {:?}",
            generated.keys
        );
        assert!(
            generated.keys.iter().any(|key| key == "tcp-concurrent"),
            "the merge's key too: {:?}",
            generated.keys
        );

        let logs = generated.logs.as_object().expect("logs are an object");
        let merge_log = logs.get("Merge").and_then(|lines| lines.as_array());
        assert!(
            merge_log.is_some_and(|lines| lines.iter().any(|line| line
                .as_str()
                .is_some_and(|line| line.contains("`mode` is managed by Settings")))),
            "the discarded key is reported on the merge item: {logs:?}"
        );
    }

    #[tokio::test]
    async fn a_new_mixed_port_in_config_yaml_reaches_the_next_render() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        generate_at(&store).await.expect("the first render");

        let clash = io::read_mapping(&paths.clash()).expect("config.yaml");
        let mut clash = clash;
        clash.insert("mixed-port".into(), 7890u64.into());
        io::save_yaml(&paths.clash(), &clash, Some("# Generated by Clash Verge"))
            .expect("a hand-edited port");

        generate_at(&store).await.expect("the second render");

        let config = written(&paths);
        assert_eq!(
            config.get("mixed-port").and_then(|value| value.as_u64()),
            Some(7890),
            "the next render follows config.yaml: {config:?}"
        );
    }

    #[tokio::test]
    async fn a_broken_profile_fails_the_step_that_read_it() {
        let (_tmp, paths) = home();
        std::fs::write(paths.profiles.join("sub.yaml"), "proxies: [").expect("a broken body");
        let store = Config::at(paths.clone());

        let error = generate_at(&store)
            .await
            .expect_err("the profile does not parse");

        assert!(
            error.starts_with("rendering the profile:"),
            "the message says which step failed: {error}"
        );
        assert!(error.contains("sub.yaml"), "and which file: {error}");
        assert!(
            !paths.runtime_config.exists(),
            "nothing is written from a profile that does not parse"
        );
    }

    /// The end-to-end check `docs/p2-runtime.md` §2 P2-B asks for: the core reads
    /// the file this layer writes. It needs a core binary, so it is opt-in:
    ///
    /// ```text
    /// NSH_CLASH_CORE=/path/to/mihomo cargo test -- --ignored --nocapture
    /// ```
    #[tokio::test]
    #[ignore = "needs a core binary: NSH_CLASH_CORE=/path/to/mihomo"]
    async fn the_core_accepts_the_file_this_layer_wrote() {
        let core = std::env::var("NSH_CLASH_CORE").expect("NSH_CLASH_CORE names the core binary");
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        generate_at(&store).await.expect("the profile renders");

        println!(
            "--- {} ---\n{}",
            paths.runtime_config.display(),
            std::fs::read_to_string(&paths.runtime_config).expect("the runtime config")
        );

        let output = std::process::Command::new(&core)
            .arg("-t")
            .arg("-d")
            .arg(&paths.home)
            .arg("-f")
            .arg(&paths.runtime_config)
            .output()
            .expect("the core runs");
        println!("--- {core} -t ---");
        print!("{}", String::from_utf8_lossy(&output.stdout));
        print!("{}", String::from_utf8_lossy(&output.stderr));
        println!("exit: {:?}", output.status.code());

        assert!(
            output.status.success(),
            "the core rejected the rendered config: {:?}",
            output.status
        );
    }

    #[test]
    fn the_summary_lists_the_index_and_the_chain_of_the_current_profile() {
        let (_tmp, paths) = home();
        let store = Config::at(paths);

        let summary = summary_at(&store);

        assert_eq!(summary.current.as_deref(), Some("sub"));
        assert_eq!(
            summary.items.len(),
            3,
            "the subscription and the two fixed items"
        );
        assert_eq!(summary.items[0].kind, "local");
        assert_eq!(summary.chain.merge, "Merge");
        assert_eq!(summary.chain.script, "Script");
        assert_eq!(summary.chain.groups, "Groups", "the fallback, unnamed here");
    }
}
