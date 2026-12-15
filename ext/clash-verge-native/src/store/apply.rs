//! The shared "save → render → hot-reload" transaction (`docs/p3-plan.md` §0.1-1).
//!
//! A change writes its layer under the cross-layer write lock, renders
//! `clash-verge.yaml` from the drafts (without re-reading the files, which would
//! discard an uncommitted draft), commits the layers, and hands a running core
//! the new config. Every touched file is snapshotted first; a failure at any
//! step puts the files and the in-memory layers back as they were.

use std::path::PathBuf;

use clash_verge_draft::DraftTransaction;
use clash_verge_profile::IProfiles;
use serde_yaml_ng::{Mapping, Value};

use super::{
    CLASH_HEADER, Config, PROFILES_HEADER, VERGE_HEADER,
    clash::{CoreEffect, IClashTemp},
    io,
    verge::IVerge,
};

/// One file's contents before a transaction, so a failed change can put it back.
pub struct Snapshot {
    path: PathBuf,
    before: Option<Vec<u8>>,
}

impl Snapshot {
    pub fn capture(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        let before = match std::fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        Ok(Self { path, before })
    }

    pub fn restore(&self) -> Result<(), String> {
        match &self.before {
            Some(bytes) => io::save_bytes(&self.path, bytes),
            None => match std::fs::remove_file(&self.path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(format!("{}: {error}", self.path.display())),
            },
        }
    }
}

/// Records a path to restore if the transaction fails; each file is captured once.
pub fn capture(snapshots: &mut Vec<Snapshot>, path: impl Into<PathBuf>) -> Result<(), String> {
    let path = path.into();
    if !snapshots.iter().any(|snapshot| snapshot.path == path) {
        snapshots.push(Snapshot::capture(path)?);
    }
    Ok(())
}

fn restore_all(snapshots: &[Snapshot]) {
    for snapshot in snapshots.iter().rev() {
        if let Err(error) = snapshot.restore() {
            eprintln!(
                "profiles: could not restore {}: {error}",
                snapshot.path.display()
            );
        }
    }
}

/// Applies `change` to a draft of `profiles.yaml` under the write lock, writes the
/// index, and — when `affects_runtime` — renders `clash-verge.yaml` from the drafts
/// and reloads the core if it is running. A failure restores every snapshot, the
/// drafts and the committed layers.
///
/// `change` may stage profile body files; it must call `capture` first for each one
/// so a later failure deletes or restores it too.
pub async fn commit_profiles<R>(
    store: &Config,
    snapshots: &mut Vec<Snapshot>,
    affects_runtime: bool,
    change: impl FnOnce(&mut IProfiles, &mut Vec<Snapshot>) -> Result<R, String>,
) -> Result<(R, Option<crate::render::Generated>), String> {
    let _write = super::lock_write().await;
    capture(snapshots, store.paths().profiles_index())?;
    if affects_runtime {
        capture(snapshots, &store.paths().runtime_config)?;
    }

    let previous_profiles = store.profiles_snapshot();
    let previous_runtime = store.runtime_snapshot();

    let profiles = store.profiles();
    let runtime = store.runtime();
    let transaction = DraftTransaction::begin(vec![&profiles, &runtime])
        .map_err(|busy| format!("another configuration update is running: {busy}"))?;

    let applied = async {
        let changed = profiles.edit_draft(|draft| change(draft, snapshots))?;
        let latest = profiles.latest_arc();
        io::save_yaml(
            &store.paths().profiles_index(),
            &**latest,
            Some(PROFILES_HEADER),
        )?;
        let generated = match affects_runtime {
            true => Some(crate::render::render_current(store).await?),
            false => None,
        };
        Ok::<_, String>((changed, generated))
    }
    .await;

    let (changed, generated) = match applied {
        Ok(applied) => applied,
        Err(error) => {
            transaction.rollback();
            restore_all(snapshots);
            store.reset_layers(previous_profiles, previous_runtime);
            return Err(error);
        }
    };

    transaction.commit();

    if affects_runtime
        && crate::core::status().mode != "notRunning"
        && let Err(error) = crate::core::reload().await
    {
        // The files and layers stay as written: the save succeeded, only handing
        // them to the core did not (upstream reports the same distinction).
        return Err(format!(
            "the configuration was saved, but the core did not apply it: {error}"
        ));
    }

    Ok((changed, generated))
}

/// Under TUN, DNS must stay on and in fake-ip mode so the virtual adapter's
/// hijacked queries keep resolving to the fake range the kernel routes.
fn normalize_dns_for_tun(store: &Config, patch: &mut Mapping) -> Result<(), String> {
    if !store.verge_snapshot().enable_tun_mode.unwrap_or(false) {
        return Ok(());
    }
    match patch.get_mut("dns") {
        None => Ok(()),
        Some(Value::Null) => Err(
            "TUN mode requires fake-ip DNS: DNS overwrite cannot be disabled while TUN mode is enabled"
                .into(),
        ),
        Some(Value::Mapping(dns)) => {
            dns.insert("enable".into(), true.into());
            dns.insert("enhanced-mode".into(), "fake-ip".into());
            dns.entry("fake-ip-range".into())
                .or_insert("198.18.0.1/16".into());
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

/// Applies `patch` to `config.yaml` under the write lock, renders
/// `clash-verge.yaml`, and hands a running core the new config according to
/// `effect`. A failure before the commit restores every snapshot, the drafts and
/// the committed layers; a failure to apply to the core keeps the saved files
/// and says so, as `commit_profiles` does.
///
/// The applier is a parameter so a test can record which effect was chosen
/// without a running core (`tests::a_patch_hot_reloads_and_a_port_restarts`).
pub async fn commit_clash<F, Fut>(
    store: &Config,
    mut patch: Mapping,
    apply: F,
) -> Result<IClashTemp, String>
where
    F: FnOnce(CoreEffect) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let _write = super::lock_write().await;
    normalize_dns_for_tun(store, &mut patch)?;
    let mut snapshots = Vec::new();
    capture(&mut snapshots, store.paths().clash())?;
    capture(&mut snapshots, &store.paths().runtime_config)?;

    let previous_clash = store.clash_snapshot();
    let previous_runtime = store.runtime_snapshot();

    let clash = store.clash();
    let runtime = store.runtime();
    let transaction = DraftTransaction::begin(vec![&clash, &runtime])
        .map_err(|busy| format!("another configuration update is running: {busy}"))?;
    let effect = CoreEffect::for_patch(&patch);

    let applied = async {
        clash.edit_draft(|draft| draft.patch_config(&patch))?;
        let latest = clash.latest_arc();
        io::save_yaml(&store.paths().clash(), &(**latest).0, Some(CLASH_HEADER))?;
        crate::render::render_current(store).await?;
        Ok::<IClashTemp, String>((**latest).clone())
    }
    .await;

    let patched = match applied {
        Ok(patched) => patched,
        Err(error) => {
            transaction.rollback();
            restore_all(&snapshots);
            store.reset_clash_layers(previous_clash, previous_runtime);
            return Err(error);
        }
    };

    transaction.commit();

    if let Err(error) = apply(effect).await {
        return Err(format!(
            "the configuration was saved, but the core did not apply it: {error}"
        ));
    }

    Ok(patched)
}

/// Hands a saved config to the core this app runs, if it runs: keys the core
/// cannot change under a reload (ports, controller address, secret) restart it.
async fn apply_to_core(effect: CoreEffect) -> Result<(), String> {
    if crate::core::status().mode == "notRunning" {
        return Ok(());
    }
    match effect {
        CoreEffect::Reload => crate::core::reload().await,
        CoreEffect::Restart => crate::core::restart().await,
    }
}

/// Rewrites the runtime config's `dialer-proxy` links for `chain`, writes
/// `clash-verge.yaml`, and hot-reloads or restarts a running core. The chain is
/// kept in the runtime layer so the next render reapplies it. An empty `chain`
/// clears the links and forgets the chain.
pub async fn update_proxy_chain(store: &Config, chain: Vec<String>) -> Result<(), String> {
    update_proxy_chain_with(store, chain, || apply_to_core(CoreEffect::Reload)).await
}

async fn update_proxy_chain_with<F, Fut>(
    store: &Config,
    chain: Vec<String>,
    apply: F,
) -> Result<(), String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let _write = super::lock_write().await;
    if store.runtime_snapshot().config.is_none() {
        crate::render::render_current(store).await?;
    }
    let mut snapshots = Vec::new();
    capture(&mut snapshots, store.paths().runtime_state())?;
    capture(&mut snapshots, &store.paths().runtime_config)?;

    let mut runtime = store.runtime_snapshot();
    let config = runtime
        .config
        .as_mut()
        .ok_or_else(|| "the profile has not been rendered yet".to_owned())?;
    super::chain::apply(config, &chain, true)?;
    let saved = crate::render::write::write(store.paths(), config).and_then(|_| {
        super::save_runtime_state(
            store.paths(),
            &super::RuntimeState {
                proxy_chain: chain.clone(),
            },
        )
    });
    if let Err(error) = saved {
        restore_all(&snapshots);
        return Err(error);
    }
    runtime.proxy_chain = chain;
    store.replace_runtime(runtime);
    apply().await.map_err(|error| {
        format!("the configuration was saved, but the core did not apply it: {error}")
    })
}

/// Replays the persisted proxy chain into `clash-verge.yaml` at startup, so the
/// `dialer-proxy` links survive an app restart even if the rendered config was
/// replaced in between. With no chain this is a no-op.
pub async fn replay_proxy_chain(store: &Config) -> Result<(), String> {
    let _write = super::lock_write().await;
    let chain = super::read_runtime_state(store.paths()).proxy_chain;
    let mut runtime = store.runtime_snapshot();
    runtime.proxy_chain = chain.clone();
    if chain.is_empty() {
        store.replace_runtime(runtime);
        return Ok(());
    }

    let mut config = match runtime.config.clone() {
        Some(config) => config,
        None => match io::read_mapping(&store.paths().runtime_config) {
            Ok(config) => config,
            Err(_) => {
                store.replace_runtime(runtime);
                crate::render::render_current(store).await?;
                return Ok(());
            }
        },
    };
    super::chain::apply(&mut config, &chain, false)?;
    crate::render::write::write(store.paths(), &mut config)?;
    runtime.config = Some(config);
    store.replace_runtime(runtime);
    Ok(())
}

/// The production entry point: a patch saved by the settings page is rendered
/// and handed to a running core with the effect its keys call for.
pub async fn patch_clash(store: &Config, patch: Mapping) -> Result<IClashTemp, String> {
    commit_clash(store, patch, apply_to_core).await
}

/// Applies a verge patch under the write lock. Patches that do not touch
/// `enable_tun_mode` only write `verge.yaml`; a TUN switch writes the TUN
/// section of `config.yaml`, renders `clash-verge.yaml`, and runs the core
/// transition through `apply` (with `restore` putting the previous running
/// core back when the transition fails).
pub async fn commit_verge_tun<F, Fut, R, RFut>(
    store: &Config,
    patch: &IVerge,
    apply: F,
    restore: R,
) -> Result<IVerge, String>
where
    F: FnOnce(bool, String) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
    R: FnOnce(String) -> RFut,
    RFut: std::future::Future<Output = Result<(), String>>,
{
    let Some(enable) = patch.enable_tun_mode else {
        return store.patch_verge(patch).await;
    };

    let _write = super::lock_write().await;
    let mut snapshots = Vec::new();
    capture(&mut snapshots, store.paths().verge())?;
    capture(&mut snapshots, store.paths().clash())?;
    capture(&mut snapshots, &store.paths().runtime_config)?;

    let previous_clash = store.clash_snapshot();
    let previous_verge = store.verge_snapshot();
    let previous_runtime = store.runtime_snapshot();
    let previous_mode = crate::core::status().mode;

    let clash = store.clash();
    let verge = store.verge();
    let runtime = store.runtime();
    let transaction = DraftTransaction::begin(vec![&clash, &verge, &runtime])
        .map_err(|busy| format!("another configuration update is running: {busy}"))?;

    let applied = async {
        verge.edit_draft(|draft| draft.patch_config(patch));
        clash.edit_draft(|draft| {
            if enable {
                draft.ensure_tun_defaults();
                draft.ensure_dns_fake_ip();
            } else {
                draft.remove_tun();
            }
        });
        let latest_verge = verge.latest_arc();
        io::save_yaml(&store.paths().verge(), &**latest_verge, Some(VERGE_HEADER))?;
        let latest_clash = clash.latest_arc();
        io::save_yaml(
            &store.paths().clash(),
            &(**latest_clash).0,
            Some(CLASH_HEADER),
        )?;
        crate::render::render_current(store).await?;
        Ok::<IVerge, String>((**latest_verge).clone())
    }
    .await;

    let patched = match applied {
        Ok(patched) => patched,
        Err(error) => {
            transaction.rollback();
            restore_all(&snapshots);
            store.reset_tun_layers(
                previous_clash.clone(),
                previous_verge.clone(),
                previous_runtime.clone(),
            );
            return Err(error);
        }
    };

    transaction.commit();

    if let Err(error) = apply(enable, previous_mode.clone()).await {
        restore_all(&snapshots);
        store.reset_tun_layers(previous_clash, previous_verge, previous_runtime);
        return match restore(previous_mode).await {
            Ok(()) => Err(error),
            Err(restore_error) => Err(format!(
                "{error}; the previous core state could not be restored: {restore_error}"
            )),
        };
    }

    Ok(patched)
}

/// The core-side effect of a TUN switch: enabling requires the service and
/// restarts a running sidecar core under it; disabling stops a service core
/// and returns to sidecar when one was running.
async fn apply_tun_effect(enabled: bool, previous_mode: String) -> Result<(), String> {
    if enabled {
        let service = crate::service::service_status().await;
        if service.state != "installed" {
            return Err(match service.state.as_str() {
                "notInstalled" => {
                    "TUN mode requires the privileged service: install it first".to_owned()
                }
                _ if !service.detail.is_empty() => format!(
                    "TUN mode requires a compatible privileged service: {}",
                    service.detail
                ),
                _ => "TUN mode requires a compatible privileged service: reinstall it first"
                    .to_owned(),
            });
        }
        if previous_mode == "sidecar" || previous_mode == "service" {
            crate::core::stop().await?;
            crate::core::start_service_explicit().await?;
        }
        return Ok(());
    }

    match previous_mode.as_str() {
        "service" => {
            crate::core::stop().await?;
            crate::core::start_sidecar_explicit().await?;
        }
        "sidecar" => {
            crate::core::restart().await?;
        }
        _ => {}
    }
    Ok(())
}

/// Puts the core that was running before a failed TUN switch back.
async fn restore_core_mode(previous_mode: String) -> Result<(), String> {
    match previous_mode.as_str() {
        "sidecar" => crate::core::start_sidecar_explicit().await,
        "service" => crate::core::start_service_explicit().await,
        _ => Ok(()),
    }
}

/// The production entry point for `patchVerge`: a TUN switch renders and
/// changes the running core; every other field just writes `verge.yaml`.
pub async fn patch_verge(store: &Config, patch: &IVerge) -> Result<IVerge, String> {
    commit_verge_tun(store, patch, apply_tun_effect, restore_core_mode).await
}

/// Startup reconcile (`feat/tun.rs::reconcile_startup_tun_availability`): when
/// the service is unavailable, clear `enable_tun_mode` in `verge.yaml` and
/// re-render so a sidecar start cannot inherit an enabled TUN config. This
/// path only writes preferences and renders; it never touches the core.
pub async fn reconcile_tun_unavailable(store: &Config) -> Result<(), String> {
    let _write = super::lock_write().await;
    let mut snapshots = Vec::new();
    capture(&mut snapshots, store.paths().verge())?;
    capture(&mut snapshots, &store.paths().runtime_config)?;
    let previous_clash = store.clash_snapshot();
    let previous_verge = store.verge_snapshot();
    let previous_runtime = store.runtime_snapshot();

    let verge = store.verge();
    let runtime = store.runtime();
    let transaction = DraftTransaction::begin(vec![&verge, &runtime])
        .map_err(|busy| format!("another configuration update is running: {busy}"))?;
    let applied = async {
        verge.edit_draft(|draft| draft.enable_tun_mode = Some(false));
        let latest = verge.latest_arc();
        io::save_yaml(&store.paths().verge(), &**latest, Some(VERGE_HEADER))?;
        crate::render::render_current(store).await?;
        Ok::<(), String>(())
    }
    .await;
    match applied {
        Ok(()) => {
            transaction.commit();
            Ok(())
        }
        Err(error) => {
            transaction.rollback();
            restore_all(&snapshots);
            store.reset_tun_layers(previous_clash, previous_verge, previous_runtime);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_yaml_ng::{Mapping, Value};

    use super::{
        CoreEffect, commit_clash, commit_verge_tun, replay_proxy_chain, update_proxy_chain_with,
    };
    use crate::store::{Config, Paths, clash::IClashTemp, ensure_defaults, verge::IVerge};

    const SUBSCRIPTION: &str = r#"
proxies:
  - name: one
    type: ss
    server: 127.0.0.1
    port: 8388
    cipher: aes-128-gcm
    password: one
rules:
  - MATCH,DIRECT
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
        (tmp, paths)
    }

    fn patch(json: &str) -> Mapping {
        IClashTemp::patch_from_json(json).expect("a JSON patch")
    }

    fn rendered(paths: &Paths) -> Mapping {
        let text = std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");
        serde_yaml_ng::from_str(&text).expect("YAML")
    }

    #[tokio::test]
    async fn a_patch_writes_renders_and_hot_reloads() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        let effects = std::cell::RefCell::new(Vec::new());

        commit_clash(
            &store,
            patch(r#"{"mixed-port":7890,"log-level":"debug"}"#),
            |effect| {
                effects.borrow_mut().push(effect);
                async { Ok(()) }
            },
        )
        .await
        .expect("the patch is applied");

        assert_eq!(
            effects.borrow().as_slice(),
            [CoreEffect::Restart],
            "a port restarts the core"
        );
        let text = std::fs::read_to_string(paths.clash()).expect("config.yaml");
        assert!(text.starts_with("# Generated by Clash Verge\n"), "{text}");
        let clash = store.clash_snapshot();
        assert_eq!(
            clash.0.get("mixed-port"),
            Some(&7890u64.into()),
            "the port is saved"
        );
        assert_eq!(clash.get_log_level(), "debug");
        assert_eq!(
            clash.0.get("allow-lan"),
            Some(&false.into()),
            "an untouched key keeps its value"
        );
        let config = rendered(&paths);
        assert_eq!(
            config.get("mixed-port").and_then(|value| value.as_u64()),
            Some(7890),
            "the renderer follows config.yaml: {config:?}"
        );
        assert_eq!(config.get("log-level"), Some(&"debug".into()));
    }

    #[tokio::test]
    async fn a_log_level_patch_hot_reloads() {
        let (_tmp, paths) = home();
        let store = Config::at(paths);
        let effects = std::cell::RefCell::new(Vec::new());

        commit_clash(&store, patch(r#"{"log-level":"debug"}"#), |effect| {
            effects.borrow_mut().push(effect);
            async { Ok(()) }
        })
        .await
        .expect("the patch is applied");

        assert_eq!(effects.borrow().as_slice(), [CoreEffect::Reload]);
    }

    #[tokio::test]
    async fn an_invalid_patch_changes_nothing_and_does_not_apply() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        let before = std::fs::read(paths.clash()).expect("config.yaml");
        let touched = std::cell::Cell::new(false);

        let error = commit_clash(&store, patch(r#"{"tun":{"unknown":true}}"#), |_| {
            touched.set(true);
            async { Ok(()) }
        })
        .await
        .expect_err("an unknown tun key is refused");

        assert!(error.contains("not an editable TUN setting"), "{error}");
        assert!(!touched.get(), "the core is not touched");
        assert_eq!(std::fs::read(paths.clash()).expect("config.yaml"), before);
        assert_eq!(store.clash_snapshot().get_log_level(), "info");
        assert!(
            !paths.runtime_config.exists(),
            "nothing is rendered from a refused patch"
        );
    }

    #[tokio::test]
    async fn dns_overwrite_patch_renders_fake_ip_dns_and_removes_it_when_disabled() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        let effects = std::cell::RefCell::new(Vec::new());
        let default_dns = IClashTemp::default_dns_json();

        commit_clash(&store, patch(&default_dns), |effect| {
            effects.borrow_mut().push(effect);
            async { Ok(()) }
        })
        .await
        .expect("the default DNS patch is applied");

        assert_eq!(effects.borrow().as_slice(), [CoreEffect::Reload]);
        let saved = store.clash_snapshot();
        let dns = saved
            .0
            .get("dns")
            .and_then(|value| value.as_mapping())
            .expect("dns saved");
        assert_eq!(dns.get("enable"), Some(&true.into()));
        assert_eq!(dns.get("enhanced-mode"), Some(&"fake-ip".into()));
        assert_eq!(dns.get("fake-ip-range"), Some(&"198.18.0.1/16".into()));
        let rendered_dns = rendered(&paths)
            .get("dns")
            .and_then(|value| value.as_mapping())
            .expect("dns rendered")
            .clone();
        assert_eq!(rendered_dns.get("enable"), Some(&true.into()));
        assert_eq!(rendered_dns.get("enhanced-mode"), Some(&"fake-ip".into()));

        commit_clash(&store, patch(r#"{"dns":null}"#), |_| async { Ok(()) })
            .await
            .expect("DNS overwrite is removed");
        assert!(store.clash_snapshot().0.get("dns").is_none());
        assert!(rendered(&paths).get("dns").is_none());
    }

    #[tokio::test]
    async fn tun_forces_fake_ip_dns_and_refuses_disabling_it() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        store
            .patch_verge(&IVerge {
                enable_tun_mode: Some(true),
                ..Default::default()
            })
            .await
            .expect("TUN is on");

        commit_clash(
            &store,
            patch(
                r#"{"dns":{"enable":false,"enhanced-mode":"redir-host","nameserver":["1.1.1.1"]}}"#,
            ),
            |_| async { Ok(()) },
        )
        .await
        .expect("the DNS patch is accepted under TUN");
        let saved = store.clash_snapshot();
        let dns = saved
            .0
            .get("dns")
            .and_then(|value| value.as_mapping())
            .expect("dns saved")
            .clone();
        assert_eq!(dns.get("enable"), Some(&true.into()));
        assert_eq!(dns.get("enhanced-mode"), Some(&"fake-ip".into()));
        assert_eq!(dns.get("fake-ip-range"), Some(&"198.18.0.1/16".into()));
        assert_eq!(
            dns.get("nameserver"),
            Some(&serde_yaml_ng::Value::Sequence(vec!["1.1.1.1".into()]))
        );
        let rendered_dns = rendered(&paths)
            .get("dns")
            .and_then(|value| value.as_mapping())
            .expect("dns rendered")
            .clone();
        assert_eq!(rendered_dns.get("enhanced-mode"), Some(&"fake-ip".into()));

        let before = std::fs::read(paths.clash()).expect("config.yaml");
        let error = commit_clash(&store, patch(r#"{"dns":null}"#), |_| async { Ok(()) })
            .await
            .expect_err("TUN refuses disabling DNS overwrite");
        assert!(error.contains("TUN mode requires fake-ip DNS"), "{error}");
        assert_eq!(std::fs::read(paths.clash()).expect("config.yaml"), before);
    }

    #[tokio::test]
    async fn enabling_tun_turns_an_existing_redir_host_dns_section_into_fake_ip() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        commit_clash(
            &store,
            patch(
                r#"{"dns":{"enable":true,"enhanced-mode":"redir-host","nameserver":["1.1.1.1"]}}"#,
            ),
            |_| async { Ok(()) },
        )
        .await
        .expect("redir-host DNS saved before TUN");
        commit_verge_tun(
            &store,
            &IVerge {
                enable_tun_mode: Some(true),
                ..Default::default()
            },
            |_enabled, _mode| async { Ok(()) },
            |_mode| async { Ok(()) },
        )
        .await
        .expect("TUN switches on");
        let saved = IClashTemp::load(&paths).expect("config.yaml parses");
        let dns = saved
            .0
            .get("dns")
            .and_then(|value| value.as_mapping())
            .expect("dns saved")
            .clone();
        assert_eq!(dns.get("enhanced-mode"), Some(&"fake-ip".into()));
        assert_eq!(dns.get("fake-ip-range"), Some(&"198.18.0.1/16".into()));
        assert_eq!(
            dns.get("nameserver"),
            Some(&serde_yaml_ng::Value::Sequence(vec!["1.1.1.1".into()]))
        );
    }

    #[tokio::test]
    async fn a_render_failure_rolls_back_the_file_and_the_memory() {
        let (_tmp, paths) = home();
        std::fs::write(paths.profiles.join("sub.yaml"), "proxies: [").expect("a broken body");
        let store = Config::at(paths.clone());
        let before = std::fs::read(paths.clash()).expect("config.yaml");
        let touched = std::cell::Cell::new(false);

        let error = commit_clash(&store, patch(r#"{"log-level":"debug"}"#), |_| {
            touched.set(true);
            async { Ok(()) }
        })
        .await
        .expect_err("the profile does not parse");

        assert!(error.contains("rendering the profile"), "{error}");
        assert!(!touched.get(), "a failed render never reaches the core");
        assert_eq!(
            std::fs::read(paths.clash()).expect("config.yaml"),
            before,
            "config.yaml is put back"
        );
        assert_eq!(
            store.clash_snapshot().get_log_level(),
            "info",
            "the in-memory layer is put back"
        );
    }

    #[tokio::test]
    async fn a_core_failure_keeps_the_saved_file_and_says_so() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());

        let error = commit_clash(&store, patch(r#"{"log-level":"debug"}"#), |_| async {
            Err("the core refused it".to_owned())
        })
        .await
        .expect_err("the core refused the reload");

        assert_eq!(
            error,
            "the configuration was saved, but the core did not apply it: the core refused it"
        );
        assert_eq!(store.clash_snapshot().get_log_level(), "debug");
        assert!(
            std::fs::read_to_string(paths.clash())
                .expect("config.yaml")
                .contains("log-level: debug")
        );
    }

    #[tokio::test]
    async fn a_patch_keeps_keys_outside_the_whitelist_that_are_already_in_the_file() {
        let (_tmp, paths) = home();
        let text = std::fs::read_to_string(paths.clash()).expect("config.yaml");
        std::fs::write(paths.clash(), format!("{text}\nsniffer:\n  enable: true\n"))
            .expect("a hand-edited key");
        let store = Config::at(paths.clone());

        commit_clash(&store, patch(r#"{"log-level":"debug"}"#), |_| async {
            Ok(())
        })
        .await
        .expect("the log level is patched");

        let saved = std::fs::read_to_string(paths.clash()).expect("config.yaml");
        assert!(
            saved.contains("sniffer:\n  enable: true"),
            "an unknown key already in config.yaml survives: {saved}"
        );
        assert_eq!(
            store.clash_snapshot().get_log_level(),
            "debug",
            "the known key is written too"
        );
    }

    fn verge_patch(json: &str) -> IVerge {
        serde_json::from_str(json).expect("a verge patch")
    }

    #[tokio::test]
    async fn enabling_tun_writes_the_template_and_renders_tun_and_fake_ip_dns() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        let calls = std::cell::RefCell::new(Vec::new());

        commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":true}"#),
            |enabled, previous| {
                calls.borrow_mut().push((enabled, previous));
                async { Ok(()) }
            },
            |_| async { Ok(()) },
        )
        .await
        .expect("tun mode turns on");

        assert_eq!(calls.borrow().as_slice(), [(true, "notRunning".to_owned())]);
        assert_eq!(store.verge_snapshot().enable_tun_mode, Some(true));
        let saved = std::fs::read_to_string(paths.clash()).expect("config.yaml");
        assert!(
            saved.contains("tun:\n"),
            "config.yaml has the tun section: {saved}"
        );
        let clash = store.clash_snapshot();
        let tun = clash
            .0
            .get("tun")
            .and_then(|value| value.as_mapping())
            .expect("tun mapping");
        assert_eq!(tun.get("stack"), Some(&"mips".into()));
        assert_eq!(tun.get("auto-route"), Some(&true.into()));
        assert_eq!(tun.get("auto-detect-interface"), Some(&true.into()));

        let config = rendered(&paths);
        let tun = config
            .get("tun")
            .and_then(|value| value.as_mapping())
            .expect("rendered tun");
        assert_eq!(tun.get("enable"), Some(&true.into()));
        assert_eq!(tun.get("stack"), Some(&"mips".into()));
        assert_eq!(tun.get("auto-route"), Some(&true.into()));
        assert_eq!(tun.get("auto-detect-interface"), Some(&true.into()));
        assert_eq!(
            tun.get("dns-hijack"),
            Some(&serde_yaml_ng::Value::Sequence(vec!["any:53".into()]))
        );
        let dns = config
            .get("dns")
            .and_then(|value| value.as_mapping())
            .expect("rendered dns");
        assert_eq!(dns.get("enable"), Some(&true.into()));
        assert_eq!(dns.get("enhanced-mode"), Some(&"fake-ip".into()));
        assert_eq!(dns.get("fake-ip-range"), Some(&"198.18.0.1/16".into()));
    }

    #[tokio::test]
    async fn tun_advanced_patch_renders_into_tun_and_a_failed_render_rolls_back() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":true}"#),
            |_, _| async { Ok(()) },
            |_| async { Ok(()) },
        )
        .await
        .expect("tun mode turns on");
        let effects = std::cell::RefCell::new(Vec::new());

        commit_clash(
            &store,
            patch(
                r#"{"tun":{"stack":"mixed","device":"utun9","auto-route":false,"auto-detect-interface":false,"dns-hijack":["any:53","8.8.8.8:53"],"strict-route":true,"mtu":1400}}"#,
            ),
            |effect| {
                effects.borrow_mut().push(effect);
                async { Ok(()) }
            },
        )
        .await
        .expect("advanced tun fields are saved");
        assert_eq!(effects.borrow().as_slice(), [CoreEffect::Reload]);
        let saved = store.clash_snapshot();
        let tun = saved
            .0
            .get("tun")
            .and_then(|value| value.as_mapping())
            .expect("saved tun");
        assert_eq!(tun.get("enable"), Some(&serde_yaml_ng::Value::Bool(false)));
        assert_eq!(tun.get("stack"), Some(&"mixed".into()));
        assert_eq!(tun.get("device"), Some(&"utun9".into()));
        assert_eq!(tun.get("mtu"), Some(&1400u64.into()));
        let rendered_tun = rendered(&paths)
            .get("tun")
            .and_then(|value| value.as_mapping())
            .expect("rendered tun")
            .clone();
        assert_eq!(rendered_tun.get("enable"), Some(&true.into()));
        assert_eq!(rendered_tun.get("stack"), Some(&"mixed".into()));
        assert_eq!(rendered_tun.get("device"), Some(&"utun9".into()));
        assert_eq!(rendered_tun.get("auto-route"), Some(&false.into()));
        assert_eq!(rendered_tun.get("auto-detect-interface"), Some(&false.into()));
        assert_eq!(rendered_tun.get("strict-route"), Some(&true.into()));
        assert_eq!(rendered_tun.get("mtu"), Some(&1400u64.into()));
        assert_eq!(
            rendered_tun.get("dns-hijack"),
            Some(&serde_yaml_ng::Value::Sequence(vec![
                "any:53".into(),
                "8.8.8.8:53".into()
            ]))
        );

        let clash_before = std::fs::read(paths.clash()).expect("config.yaml");
        let runtime_before = std::fs::read(&paths.runtime_config).expect("clash-verge.yaml");
        let touched = std::cell::Cell::new(false);
        std::fs::write(paths.profiles.join("sub.yaml"), "proxies: [").expect("broken profile");
        let error = commit_clash(
            &store,
            patch(r#"{"tun":{"mtu":1300}}"#),
            |_| {
                touched.set(true);
                async { Ok(()) }
            },
        )
        .await
        .expect_err("a failed render must reject the patch");
        assert!(error.contains("rendering the profile"), "{error}");
        assert!(!touched.get(), "a failed render never reaches the core");
        assert_eq!(std::fs::read(paths.clash()).expect("config.yaml"), clash_before);
        assert_eq!(
            std::fs::read(&paths.runtime_config).expect("clash-verge.yaml"),
            runtime_before
        );
        let after = store.clash_snapshot();
        let tun = after
            .0
            .get("tun")
            .and_then(|value| value.as_mapping())
            .expect("tun rolled back");
        assert_eq!(tun.get("mtu"), Some(&1400u64.into()));
        assert_eq!(tun.get("stack"), Some(&"mixed".into()));
    }

    #[tokio::test]
    async fn disabling_tun_removes_the_section_and_renders_tun_disabled() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());

        commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":true}"#),
            |_, _| async { Ok(()) },
            |_| async { Ok(()) },
        )
        .await
        .expect("tun mode turns on");
        assert!(
            std::fs::read_to_string(paths.clash())
                .expect("config.yaml")
                .contains("tun:\n")
        );

        let calls = std::cell::RefCell::new(Vec::new());
        commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":false}"#),
            |enabled, previous| {
                calls.borrow_mut().push((enabled, previous));
                async { Ok(()) }
            },
            |_| async { Ok(()) },
        )
        .await
        .expect("tun mode turns off");

        assert_eq!(
            calls.borrow().as_slice(),
            [(false, "notRunning".to_owned())]
        );
        assert_eq!(store.verge_snapshot().enable_tun_mode, Some(false));
        let saved = std::fs::read_to_string(paths.clash()).expect("config.yaml");
        assert!(
            !saved.contains("\ntun:\n"),
            "config.yaml drops the tun section: {saved}"
        );
        let config = rendered(&paths);
        let tun = config
            .get("tun")
            .and_then(|value| value.as_mapping())
            .expect("rendered tun");
        assert_eq!(tun.get("enable"), Some(&false.into()));
    }

    #[tokio::test]
    async fn a_failed_tun_switch_restores_files_and_layers_and_restores_the_core() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":true}"#),
            |_, _| async { Ok(()) },
            |_| async { Ok(()) },
        )
        .await
        .expect("tun mode turns on");
        let verge_before = std::fs::read(paths.verge()).expect("verge.yaml");
        let clash_before = std::fs::read(paths.clash()).expect("config.yaml");
        let runtime_before = std::fs::read(&paths.runtime_config).expect("clash-verge.yaml");
        let restored = std::cell::RefCell::new(Vec::new());

        let error = commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":false}"#),
            |_, _| async { Err("the core refused to switch".to_owned()) },
            |previous| {
                restored.borrow_mut().push(previous);
                async { Ok(()) }
            },
        )
        .await
        .expect_err("the switch fails");

        assert_eq!(error, "the core refused to switch");
        assert_eq!(
            std::fs::read(paths.verge()).expect("verge.yaml"),
            verge_before
        );
        assert_eq!(
            std::fs::read(paths.clash()).expect("config.yaml"),
            clash_before
        );
        assert_eq!(
            std::fs::read(&paths.runtime_config).expect("clash-verge.yaml"),
            runtime_before
        );
        assert_eq!(store.verge_snapshot().enable_tun_mode, Some(true));
        assert!(store.clash_snapshot().0.get("tun").is_some());
        assert_eq!(restored.borrow().as_slice(), ["notRunning".to_owned()]);
    }

    #[tokio::test]
    async fn a_render_failure_during_a_tun_switch_rolls_back_without_touching_the_core() {
        let (_tmp, paths) = home();
        std::fs::write(paths.profiles.join("sub.yaml"), "proxies: [").expect("a broken body");
        let store = Config::at(paths.clone());
        let verge_before = std::fs::read(paths.verge()).expect("verge.yaml");
        let clash_before = std::fs::read(paths.clash()).expect("config.yaml");
        let touched = std::cell::Cell::new(false);

        let error = commit_verge_tun(
            &store,
            &verge_patch(r#"{"enable_tun_mode":true}"#),
            |_, _| {
                touched.set(true);
                async { Ok(()) }
            },
            |_| async { Ok(()) },
        )
        .await
        .expect_err("the profile does not parse");

        assert!(error.contains("rendering the profile"), "{error}");
        assert!(!touched.get(), "a failed render never reaches the core");
        assert_eq!(
            std::fs::read(paths.verge()).expect("verge.yaml"),
            verge_before
        );
        assert_eq!(
            std::fs::read(paths.clash()).expect("config.yaml"),
            clash_before
        );
        assert_eq!(store.verge_snapshot().enable_tun_mode, None);
        assert!(!paths.runtime_config.exists());
    }

    #[tokio::test]
    async fn a_non_tun_verge_patch_only_writes_verge_without_rendering() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        let touched = std::cell::Cell::new(false);

        commit_verge_tun(
            &store,
            &verge_patch(r#"{"theme_mode":"dark"}"#),
            |_, _| {
                touched.set(true);
                async { Ok(()) }
            },
            |_| async { Ok(()) },
        )
        .await
        .expect("theme mode writes");

        assert!(!touched.get());
        assert!(
            !paths.runtime_config.exists(),
            "no render for an unrelated field"
        );
        assert_eq!(store.verge_snapshot().theme_mode.as_deref(), Some("dark"));
    }

    #[tokio::test]
    async fn the_external_controller_switch_reaches_the_rendered_config() {
        let (_tmp, paths) = home();
        let store = Config::at(paths.clone());
        let mut verge = crate::store::verge::IVerge::default();
        verge.enable_external_controller = Some(true);
        store.patch_verge(&verge).await.expect("the switch is on");

        commit_clash(
            &store,
            patch(r#"{"external-controller":"127.0.0.1:9099","secret":"abc"}"#),
            |_| async { Ok(()) },
        )
        .await
        .expect("the controller is patched");
        let config = rendered(&paths);
        assert_eq!(
            config.get("external-controller"),
            Some(&"127.0.0.1:9099".into()),
            "enabled: the rendered config carries the address: {config:?}"
        );
        assert_eq!(config.get("secret"), Some(&"abc".into()));

        let mut off = crate::store::verge::IVerge::default();
        off.enable_external_controller = Some(false);
        store.patch_verge(&off).await.expect("the switch is off");
        commit_clash(&store, patch(r#"{"external-controller":""}"#), |_| async {
            Ok(())
        })
        .await
        .expect("the address is cleared");
        let config = rendered(&paths);
        assert_eq!(
            config.get("external-controller"),
            Some(&"".into()),
            "disabled: the rendered config has an empty address: {config:?}"
        );
    }

    fn project() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Runs the whole settings path against a real core: the patch renders
    /// `clash-verge.yaml`, a log-level change hot reloads without changing the
    /// PID, and a port change restarts the core onto the new listener.
    ///
    /// ```text
    /// cargo test --manifest-path ext/clash-verge-native/Cargo.toml \
    ///   -- --ignored patch_clash_live --nocapture
    /// ```
    #[tokio::test]
    #[ignore = "starts a real core: run with `--ignored patch_clash_live` alone"]
    async fn patch_clash_live_changes_a_real_core() {
        let core_name = if cfg!(windows) {
            "verge-mihomo.exe"
        } else {
            "verge-mihomo"
        };
        let core = std::env::var("NSH_CLASH_CORE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| project().join(".tmp/core").join(core_name));
        assert!(
            core.is_file(),
            "no core at {}: put one in .tmp/core or set NSH_CLASH_CORE",
            core.display()
        );

        let local = project().join(".tmp/settings-live");
        // A long worktree path makes Unix's socket path exceed sun_path; use a
        // short temp home there (macOS resolves its own short socket anyway).
        let home = if cfg!(windows) || local.join("verge-mihomo.sock").as_os_str().len() < 100 {
            local
        } else {
            std::env::temp_dir().join("clash-verge-nsh-settings-live")
        };
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a home");
        let home = std::fs::canonicalize(&home).expect("a canonical home");
        let paths = Paths::at(&home);
        ensure_defaults(&paths).expect("the first launch creates its files");
        std::fs::write(paths.profiles.join("sub.yaml"), SUBSCRIPTION).expect("a subscription");
        std::fs::write(
            paths.profiles_index(),
            "current: sub\nitems:\n  - uid: sub\n    type: local\n    name: Sub\n    file: sub.yaml\n  \
             - uid: Merge\n    type: merge\n    name: Merge\n    file: Merge.yaml\n  \
             - uid: Script\n    type: script\n    name: Script\n    file: Script.js\n",
        )
        .expect("an index");
        crate::store::install_for_tests(paths.clone());
        let initial_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a free port");
        let initial_port = initial_listener.local_addr().expect("an address").port();
        drop(initial_listener);
        crate::store::patch_clash(serde_json::json!({ "mixed-port": initial_port }).to_string())
            .await
            .expect("the first render on a free port");

        let managed = paths.core_binary("verge-mihomo");
        if let Some(parent) = managed.parent() {
            std::fs::create_dir_all(parent).expect("the managed core directory");
        }
        std::fs::copy(&core, &managed).expect("the core is copied into the app home");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&managed, std::fs::Permissions::from_mode(0o755))
                .expect("an executable core");
        }

        crate::core::start().await.expect("the core starts");
        let outcome: Result<(), String> = async {
            let started = crate::core::status();
            assert_eq!(started.mode, "sidecar");
            assert!(started.pid > 0);
            let before = crate::api::configs().await?;
            assert_eq!(before.log_level, "info");
            assert_eq!(before.mixed_port, initial_port);

            let updated = crate::store::patch_clash(r#"{"log-level":"debug"}"#.into()).await?;
            let level: serde_json::Value =
                serde_json::from_str(&updated).map_err(|error| error.to_string())?;
            assert_eq!(level["log-level"], "debug");
            let after_log = crate::api::configs().await?;
            assert_eq!(after_log.log_level, "debug", "the core took the log level");
            assert_eq!(
                crate::core::status().pid,
                started.pid,
                "a log-level change is a hot reload, not a restart"
            );

            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .map_err(|error| error.to_string())?;
            let port = listener
                .local_addr()
                .map_err(|error| error.to_string())?
                .port();
            drop(listener);
            let patch = serde_json::json!({ "mixed-port": port }).to_string();
            crate::store::patch_clash(patch).await?;
            let restarted = crate::core::status();
            assert_ne!(
                restarted.pid, started.pid,
                "a port change restarts the core"
            );
            assert_eq!(restarted.mode, "sidecar");
            let after_port = crate::api::configs().await?;
            assert_eq!(after_port.mixed_port, port);
            let mut last = String::new();
            let mut reachable = false;
            for _ in 0..50 {
                match tokio::net::TcpStream::connect(("127.0.0.1", port)).await {
                    Ok(_) => {
                        reachable = true;
                        break;
                    }
                    Err(error) => last = error.to_string(),
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            assert!(
                reachable,
                "the new mixed port {port} refused: {last}"
            );
            let text = std::fs::read_to_string(&paths.runtime_config)
                .map_err(|error| error.to_string())?;
            assert!(
                text.contains(&format!("mixed-port: {port}")),
                "clash-verge.yaml has the new port: {text}"
            );
            Ok(())
        }
        .await;
        let _ = crate::core::stop().await;
        outcome.expect("the settings patch works against the real core");
    }

    #[tokio::test]
    async fn a_proxy_chain_writes_dialer_proxy_links_and_a_later_render_keeps_them() {
        let (_tmp, paths) = home();
        std::fs::write(
            paths.profiles.join("sub.yaml"),
            "proxies:\n  - {name: one, type: http, server: 127.0.0.1, port: 18080}\n  \
             - {name: two, type: http, server: 127.0.0.1, port: 18080}\n  \
             - {name: three, type: http, server: 127.0.0.1, port: 18080}\nrules:\n  - MATCH,DIRECT\n",
        )
        .expect("a subscription with three nodes");
        let store = Config::at(paths.clone());
        let effects = std::cell::RefCell::new(Vec::new());

        update_proxy_chain_with(
            &store,
            vec!["one".into(), "two".into(), "three".into()],
            || {
                effects.borrow_mut().push("reload");
                async { Ok(()) }
            },
        )
        .await
        .expect("the chain is applied");
        let dialer = |config: &Mapping, name: &str| {
            config
                .get("proxies")
                .and_then(Value::as_sequence)
                .and_then(|proxies| {
                    proxies.iter().find_map(|proxy| {
                        let map = proxy.as_mapping()?;
                        (map.get("name").and_then(Value::as_str) == Some(name))
                            .then(|| {
                                map.get("dialer-proxy")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            })
                            .flatten()
                    })
                })
        };
        let config = rendered(&paths);
        assert_eq!(dialer(&config, "one"), None);
        assert_eq!(dialer(&config, "two").as_deref(), Some("one"));
        assert_eq!(dialer(&config, "three").as_deref(), Some("two"));
        assert_eq!(effects.borrow().as_slice(), ["reload"]);

        commit_clash(&store, patch(r#"{"log-level":"debug"}"#), |_| async {
            Ok(())
        })
        .await
        .expect("a settings patch after a chain");
        let config = rendered(&paths);
        assert_eq!(
            dialer(&config, "three").as_deref(),
            Some("two"),
            "the next render reapplies the chain: {config:?}"
        );

        let error = update_proxy_chain_with(&store, vec!["one".into(), "nope".into()], || async {
            Ok(())
        })
        .await
        .expect_err("an unknown node is refused");
        assert!(error.contains("nope"), "{error}");
        assert_eq!(dialer(&rendered(&paths), "three").as_deref(), Some("two"));

        update_proxy_chain_with(&store, vec![], || async { Ok(()) })
            .await
            .expect("clearing the chain");
        let config = rendered(&paths);
        assert_eq!(dialer(&config, "two"), None);
        assert_eq!(dialer(&config, "three"), None);
        assert!(store.runtime_snapshot().proxy_chain.is_empty());
    }

    #[tokio::test]
    async fn a_proxy_chain_survives_a_restart_and_replays_into_the_runtime_config() {
        let (_tmp, paths) = home();
        std::fs::write(
            paths.profiles.join("sub.yaml"),
            "proxies:\n  - {name: one, type: http, server: 127.0.0.1, port: 18080}\n  \
             - {name: two, type: http, server: 127.0.0.1, port: 18080}\n  \
             - {name: three, type: http, server: 127.0.0.1, port: 18080}\nrules:\n  - MATCH,DIRECT\n",
        )
        .expect("a subscription with three nodes");
        let store = Config::at(paths.clone());
        update_proxy_chain_with(
            &store,
            vec!["one".into(), "two".into(), "three".into()],
            || async { Ok(()) },
        )
        .await
        .expect("the chain is applied");

        let state = std::fs::read_to_string(paths.runtime_state()).expect("runtime.yaml");
        assert!(state.contains("one"), "the chain is on disk: {state}");
        assert!(state.contains("three"), "the chain is on disk: {state}");

        let dialer = |config: &Mapping, name: &str| {
            config
                .get("proxies")
                .and_then(Value::as_sequence)
                .and_then(|proxies| {
                    proxies.iter().find_map(|proxy| {
                        let map = proxy.as_mapping()?;
                        (map.get("name").and_then(Value::as_str) == Some(name))
                            .then(|| {
                                map.get("dialer-proxy")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            })
                            .flatten()
                    })
                })
        };

        // A new store (the next app launch) loads the chain from runtime.yaml.
        let restarted = Config::at(paths.clone());
        assert_eq!(
            restarted.runtime_snapshot().proxy_chain,
            vec!["one".to_owned(), "two".to_owned(), "three".to_owned()]
        );
        // Even when the rendered config lost its links, startup replay puts them back.
        std::fs::remove_file(&paths.runtime_config).expect("the rendered config is gone");
        replay_proxy_chain(&restarted)
            .await
            .expect("the chain replays");
        let config = rendered(&paths);
        assert_eq!(dialer(&config, "two").as_deref(), Some("one"));
        assert_eq!(dialer(&config, "three").as_deref(), Some("two"));

        // Clearing the chain clears runtime.yaml too, so the next launch stays clear.
        update_proxy_chain_with(&restarted, vec![], || async { Ok(()) })
            .await
            .expect("clearing the chain");
        let cleared = Config::at(paths.clone());
        assert!(cleared.runtime_snapshot().proxy_chain.is_empty());
        assert_eq!(dialer(&rendered(&paths), "two"), None);
    }
}
