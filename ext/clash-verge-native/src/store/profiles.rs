//! `profiles.yaml` and the profile bodies it indexes (`docs/p2-runtime.md` §1.3).
//!
//! Subscriptions are imported, refreshed, selected and deleted here
//! (`docs/p3-plan.md` §1). Every change to the index goes through the shared
//! transaction in `store::apply`, so a failed render never leaves `profiles.yaml`
//! or `clash-verge.yaml` out of step with memory.

use std::path::{Component, PathBuf};

use clash_verge_profile::{IProfiles, PrfItem};
use serde_yaml_ng::Mapping;

use super::{Config, Paths, apply, io, subscription};
use crate::render::{Generated, ProfileSummary};

/// Upstream's `ITEM_MERGE` / `ITEM_RULES` / `ITEM_PROXIES` / `ITEM_GROUPS`
/// templates (`src-tauri/src/utils/tmpl.rs`) for chain items the index does not
/// have yet (a fresh `profiles.yaml` only carries `Merge` and `Script`).
pub(super) const ITEM_MERGE: &str =
    "# Profile Enhancement Merge Template for Clash Verge\n\nprofile:\n  store-selected: true\n";
const ITEM_RULES: &str = "# Profile Enhancement Rules Template for Clash Verge\n\nprepend: []\n\nappend: []\n\ndelete: []\n";
const ITEM_PROXIES: &str = "# Profile Enhancement Proxies Template for Clash Verge\n\nprepend: []\n\nappend: []\n\ndelete: []\n";
const ITEM_GROUPS: &str = "# Profile Enhancement Groups Template for Clash Verge\n\nprepend: []\n\nappend: []\n\ndelete: []\n";

/// The uids a profile renders through when its own options name none
/// (`src-tauri/src/enhance/mod.rs:151-164`): the fixed `Merge` and `Script`
/// entries, and the per-profile `Rules` / `Proxies` / `Groups`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainUids {
    pub merge: String,
    pub script: String,
    pub rules: String,
    pub proxies: String,
    pub groups: String,
}

impl ChainUids {
    /// The chain `item` points at, or the uids the renderer falls back to.
    pub fn of(item: Option<&PrfItem>) -> Self {
        let pick = |current: Option<&str>, fallback: &str| current.unwrap_or(fallback).to_owned();
        Self {
            merge: pick(
                item.and_then(|item| item.current_merge())
                    .map(|uid| uid.as_str()),
                "Merge",
            ),
            script: pick(
                item.and_then(|item| item.current_script())
                    .map(|uid| uid.as_str()),
                "Script",
            ),
            rules: pick(
                item.and_then(|item| item.current_rules())
                    .map(|uid| uid.as_str()),
                "Rules",
            ),
            proxies: pick(
                item.and_then(|item| item.current_proxies())
                    .map(|uid| uid.as_str()),
                "Proxies",
            ),
            groups: pick(
                item.and_then(|item| item.current_groups())
                    .map(|uid| uid.as_str()),
                "Groups",
            ),
        }
    }
}

/// The body of the current profile: the YAML at `<home>/profiles/<file>` with
/// its `<<` merge keys applied, which is what the renderer merges into
/// (upstream `config/profiles.rs:217 current_mapping`).
///
/// A store with no current profile renders from an empty body, as upstream does;
/// a current uid that names no entry, or an entry with no file, is an error the
/// caller reports as-is.
pub async fn current_body(paths: &Paths, profiles: &IProfiles) -> Result<Mapping, String> {
    let Some(current) = profiles.current.as_deref() else {
        return Ok(Mapping::new());
    };
    let item = profiles
        .get_item(current)
        .map_err(|_| format!("profiles.yaml has no entry \"{current}\""))?;
    let file = item
        .file
        .as_deref()
        .ok_or_else(|| format!("profile \"{current}\" has no file"))?;

    // Reading and parsing a subscription is CPU and disk work on the engine
    // thread's budget (`docs/p2-runtime.md` R7).
    let path = paths.profiles.join(file);
    nsh_core::element::blocking(move || io::read_mapping(&path))
        .await
        .map_err(|join| format!("profile \"{current}\": the parse task failed: {join}"))?
}

/// A profile body path inside `<home>/profiles`. `file` must be a single plain file
/// name, so a hand-edited index cannot point outside the directory.
fn profile_path(paths: &Paths, file: &str) -> Result<PathBuf, String> {
    let mut components = std::path::Path::new(file).components();
    let single =
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none();
    if !single || file.is_empty() {
        return Err(format!("invalid profile file name \"{file}\""));
    }
    Ok(paths.profiles.join(file))
}

fn new_uid(prefix: &str) -> String {
    let simple = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}{}", &simple[..10])
}

/// The fixed chain item `uid` falls back to when it is not in `profiles.yaml`
/// yet: its type, file name and upstream's template text.
fn chain_default(uid: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match uid {
        "Merge" => Some(("merge", "Merge.yaml", ITEM_MERGE)),
        "Script" => Some((
            "script",
            "Script.js",
            clash_verge_config_render::ITEM_SCRIPT,
        )),
        "Rules" => Some(("rules", "Rules.yaml", ITEM_RULES)),
        "Proxies" => Some(("proxies", "Proxies.yaml", ITEM_PROXIES)),
        "Groups" => Some(("groups", "Groups.yaml", ITEM_GROUPS)),
        _ => None,
    }
}

fn validate_mapping(text: &str) -> Result<(), String> {
    let mut value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(text).map_err(|error| error.to_string())?;
    value.apply_merge().map_err(|error| error.to_string())?;
    match value {
        serde_yaml_ng::Value::Mapping(_) => Ok(()),
        _ => Err("not a YAML mapping".to_owned()),
    }
}

/// Rejects a chain or profile file before it replaces a working one. Scripts are
/// not parsed here: the script engine reports their errors in the render logs.
fn validate_file(kind: &str, text: &str) -> Result<(), String> {
    match kind {
        "merge" => validate_mapping(text)
            .map_err(|error| format!("the merge file is not valid YAML: {error}")),
        "local" | "remote" => validate_mapping(text)
            .map_err(|error| format!("the profile is not valid YAML: {error}")),
        "rules" | "proxies" | "groups" => {
            let _: clash_verge_config_render::SeqMap = serde_yaml_ng::from_str(text)
                .map_err(|error| format!("the {kind} file is not valid: {error}"))?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn resolve_local_path(input: &str) -> Result<PathBuf, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("no profile file path was given".to_owned());
    }
    if trimmed.starts_with("file:") {
        let url = url::Url::parse(trimmed).map_err(|error| format!("invalid file URL: {error}"))?;
        return url
            .to_file_path()
            .map_err(|_| format!("not a local file URL: {trimmed}"));
    }
    Ok(PathBuf::from(trimmed))
}

fn chain_affects_runtime(profiles: &IProfiles, uid: &str) -> bool {
    let Some(current) = profiles.current.as_deref() else {
        return false;
    };
    if uid == current || matches!(uid, "Merge" | "Script") {
        return true;
    }
    let uids = ChainUids::of(profiles.get_item(current).ok());
    [
        uids.merge,
        uids.script,
        uids.rules,
        uids.proxies,
        uids.groups,
    ]
    .iter()
    .any(|chain_uid| chain_uid == uid)
}

fn now() -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs() as usize)
        .unwrap_or_default()
}

fn saved_but_not_applied(error: String) -> String {
    match error.strip_prefix("the configuration was saved, but the core did not apply it") {
        Some(rest) => format!("the subscription was saved, but the core did not apply it{rest}"),
        None => error,
    }
}

/// Downloads `url`, stores its body under `profiles/<uid>.yaml` and appends a
/// remote entry to `profiles.yaml` (upstream `build_remote_profile`). The first
/// profile becomes current, so the runtime config is rendered and a running core
/// is reloaded.
///
/// Deliberately not creating the five companion items upstream's
/// `prepare_profile_options` makes: the renderer falls back to the fixed
/// `Merge`/`Script` and empty rule/proxy/group items (`ChainUids::of`).
#[cfg(test)]
pub async fn import_url(store: &Config, url: String) -> Result<ProfileSummary, String> {
    import_url_with_name(store, url, None).await
}

/// [`import_url`] with an explicit display name, which wins over the name the
/// response header or URL suggests (a deep link's `name=`).
pub async fn import_url_with_name(
    store: &Config,
    url: String,
    name: Option<String>,
) -> Result<ProfileSummary, String> {
    let downloaded = subscription::fetch(&url, None).await?;
    let name = name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| downloaded.name());
    let uid = new_uid("R");
    let file = format!("{uid}.yaml");
    let body_path = profile_path(store.paths(), &file)?;
    let item = PrfItem {
        uid: Some(uid.into()),
        itype: Some("remote".into()),
        name: Some(name.into()),
        file: Some(file.into()),
        url: Some(downloaded.url.into()),
        extra: downloaded.extra,
        updated: Some(now()),
        option: downloaded.option,
        home: downloaded.home.map(Into::into),
        ..PrfItem::default()
    };

    let mut snapshots = Vec::new();
    apply::commit_profiles(store, &mut snapshots, true, |profiles, snapshots| {
        apply::capture(snapshots, &body_path)?;
        io::save_bytes(&body_path, downloaded.body.as_bytes())?;
        profiles.append_item(&item);
        Ok(())
    })
    .await
    .map_err(saved_but_not_applied)?;
    Ok(crate::render::summary_at(store))
}

/// Re-downloads the remote profile `uid` and replaces its body, keeping uid,
/// name, selection and companion options (upstream `save_remote_refresh`). The
/// network request runs before the write lock is taken; the entry is checked
/// again under the lock so an edit made meanwhile is not overwritten.
pub async fn update_uid(store: &Config, uid: String) -> Result<ProfileSummary, String> {
    let snapshot = store.profiles_snapshot();
    let item = snapshot
        .get_item(&uid)
        .map_err(|_| format!("profiles.yaml has no entry \"{uid}\""))?;
    if item.itype.as_deref() != Some("remote") {
        return Err(format!("profile \"{uid}\" is not a remote subscription"));
    }
    let url = item
        .url
        .clone()
        .ok_or_else(|| format!("profile \"{uid}\" has no URL"))?;
    let option = item.option.clone();
    let file = item
        .file
        .clone()
        .ok_or_else(|| format!("profile \"{uid}\" has no file"))?;
    let body_path = profile_path(store.paths(), &file)?;
    let affects_runtime = snapshot.current.as_deref() == Some(uid.as_str());

    let downloaded = subscription::fetch(&url, option.as_ref()).await?;
    let mut snapshots = Vec::new();
    apply::commit_profiles(
        store,
        &mut snapshots,
        affects_runtime,
        |profiles, snapshots| {
            let current = profiles
                .get_item_mut(&uid)
                .map_err(|_| format!("profiles.yaml has no entry \"{uid}\""))?;
            if current.itype.as_deref() != Some("remote") {
                return Err(format!("profile \"{uid}\" is not a remote subscription"));
            }
            if current.url.as_deref() != Some(url.as_str()) {
                return Err(format!("profile \"{uid}\" changed while it was updating"));
            }
            if current.file.as_deref() != Some(file.as_str()) {
                return Err(format!("profile \"{uid}\" changed while it was updating"));
            }
            apply::capture(snapshots, &body_path)?;
            io::save_bytes(&body_path, downloaded.body.as_bytes())?;
            current.extra = downloaded.extra;
            current.home = downloaded.home.clone().map(Into::into);
            current.updated = Some(now());
            current.option = downloaded.option.clone();
            current.url = Some(downloaded.url.clone().into());
            Ok(())
        },
    )
    .await
    .map_err(saved_but_not_applied)?;
    Ok(crate::render::summary_at(store))
}

/// Makes `uid` the current profile and applies it: writes `profiles.yaml`,
/// renders `clash-verge.yaml` and reloads a running core. A failed render puts the
/// previous `profiles.yaml`, runtime config and in-memory layers back.
pub async fn select_uid(store: &Config, uid: String) -> Result<Generated, String> {
    let mut snapshots = Vec::new();
    let ((), generated) = apply::commit_profiles(store, &mut snapshots, true, |profiles, _| {
        let kind = profiles
            .get_item(&uid)
            .map_err(|_| format!("profiles.yaml has no entry \"{uid}\""))?
            .itype
            .clone();
        if !matches!(kind.as_deref(), Some("remote" | "local")) {
            return Err(format!("profile \"{uid}\" cannot be selected"));
        }
        let uid_key = uid.clone().into();
        profiles.patch_current(Some(&uid_key));
        Ok(())
    })
    .await?;
    Ok(generated.expect("a runtime-affecting transaction renders"))
}

/// Deletes a local/remote profile, its body and any companion items its options
/// point at (`IProfiles::plan_delete_item`). Deleting the current profile promotes
/// the next one and re-renders; other deletions only update the index.
pub async fn delete_uid(store: &Config, uid: String) -> Result<ProfileSummary, String> {
    let snapshot = store.profiles_snapshot();
    let kind = snapshot
        .get_item(&uid)
        .map_err(|_| format!("profiles.yaml has no entry \"{uid}\""))?
        .itype
        .clone();
    if !matches!(kind.as_deref(), Some("remote" | "local")) {
        return Err(format!("profile \"{uid}\" cannot be deleted"));
    }
    let affects_runtime = snapshot.current.as_deref() == Some(uid.as_str());
    let mut snapshots = Vec::new();
    apply::commit_profiles(
        store,
        &mut snapshots,
        affects_runtime,
        |profiles, snapshots| {
            let plan = profiles
                .plan_delete_item(&uid)
                .map_err(|_| format!("profiles.yaml has no entry \"{uid}\""))?;
            for file in &plan.files {
                let path = profile_path(store.paths(), file)?;
                apply::capture(snapshots, &path)?;
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("{}: {error}", path.display())),
                }
            }
            Ok(())
        },
    )
    .await?;
    Ok(crate::render::summary_at(store))
}

/// Copies a local YAML file into `profiles/<uid>.yaml` and appends a `local`
/// entry (upstream `build_profile`'s `local` branch). `input` is a path or a
/// `file:` URL, as a file drop gives it. The first profile becomes current and
/// is rendered, like a remote import.
pub async fn import_local(store: &Config, input: String) -> Result<ProfileSummary, String> {
    let path = resolve_local_path(&input)?;
    let label = path.display().to_string();
    let (body, name) = nsh_core::element::blocking(move || {
        let body = std::fs::read_to_string(&path)
            .map_err(|error| format!("failed to read {label}: {error}"))?;
        validate_mapping(&body)
            .map_err(|error| format!("{label} is not a valid profile: {error}"))?;
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::trim)
            .filter(|stem| !stem.is_empty())
            .unwrap_or("Local File")
            .to_owned();
        Ok::<_, String>((body, name))
    })
    .await
    .map_err(|join| format!("the local profile read task failed: {join}"))??;

    let uid = new_uid("L");
    let file = format!("{uid}.yaml");
    let body_path = profile_path(store.paths(), &file)?;
    let item = PrfItem {
        uid: Some(uid.into()),
        itype: Some("local".into()),
        name: Some(name.into()),
        file: Some(file.into()),
        updated: Some(now()),
        ..PrfItem::default()
    };
    let affects_runtime = store.profiles_snapshot().current.is_none();
    let mut snapshots = Vec::new();
    apply::commit_profiles(
        store,
        &mut snapshots,
        affects_runtime,
        |profiles, snapshots| {
            apply::capture(snapshots, &body_path)?;
            io::save_bytes(&body_path, body.as_bytes())?;
            profiles.append_item(&item);
            Ok(())
        },
    )
    .await?;
    Ok(crate::render::summary_at(store))
}

/// Opens the desktop's file dialog for a local profile and resolves with the
/// chosen path, or `None` when the user cancelled. On a platform without a file
/// dialog the error explains that; the page also accepts a typed path and drops.
pub async fn pick_local_file() -> Result<Option<String>, String> {
    let dialog = nsh_core::file_dialog::OpenDialog::files()
        .multiple(false)
        .filter(nsh_core::file_dialog::FileFilter::new(
            "YAML",
            ["yaml", "yml"],
        ));
    let picked = nsh_core::prelude::pick_paths(dialog).await?;
    Ok(picked
        .and_then(|paths| paths.into_iter().next())
        .map(|path| path.to_string_lossy().into_owned()))
}

/// Turns the scheduled auto update on or off for one remote subscription,
/// keeping its other options. Upstream stores this as `option.allow_auto_update`.
pub async fn set_auto_update(
    store: &Config,
    uid: String,
    enabled: bool,
) -> Result<ProfileSummary, String> {
    let mut snapshots = Vec::new();
    apply::commit_profiles(store, &mut snapshots, false, |profiles, _| {
        let item = profiles
            .get_item_mut(&uid)
            .map_err(|_| format!("profiles.yaml has no entry \"{uid}\""))?;
        if item.itype.as_deref() != Some("remote") {
            return Err(format!("profile \"{uid}\" is not a remote subscription"));
        }
        let option = item.option.get_or_insert_with(Default::default);
        option.allow_auto_update = Some(enabled);
        Ok(())
    })
    .await?;
    Ok(crate::render::summary_at(store))
}

/// Re-downloads every remote profile in order, continuing past a failure so one
/// broken subscription does not stop the rest. The refreshed summary and each
/// failure come back together.
pub async fn update_all(store: &Config) -> Result<crate::render::ProfileUpdateAll, String> {
    let snapshot = store.profiles_snapshot();
    let remotes: Vec<(String, String)> = snapshot
        .items
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|item| item.itype.as_deref() == Some("remote"))
        .filter_map(|item| {
            item.uid.as_ref().map(|uid| {
                (
                    uid.to_string(),
                    item.name
                        .as_ref()
                        .map(|name| name.to_string())
                        .unwrap_or_default(),
                )
            })
        })
        .collect();
    let mut failures = Vec::new();
    for (uid, name) in remotes {
        if let Err(message) = update_uid(store, uid.clone()).await {
            failures.push(crate::render::ProfileUpdateFailure { uid, name, message });
        }
    }
    Ok(crate::render::ProfileUpdateAll {
        summary: crate::render::summary_at(store),
        failures,
    })
}

/// Moves the subscription `uid` to `over_uid`'s place (`IProfiles::reorder`).
/// Only local/remote profiles are reordered, so the chain items stay before
/// them and the selection and runtime config are untouched.
pub async fn reorder_uid(
    store: &Config,
    uid: String,
    over_uid: String,
) -> Result<ProfileSummary, String> {
    let mut snapshots = Vec::new();
    apply::commit_profiles(store, &mut snapshots, false, |profiles, _| {
        for id in [&uid, &over_uid] {
            let kind = profiles
                .get_item(id)
                .map_err(|_| format!("profiles.yaml has no entry \"{id}\""))?
                .itype
                .clone();
            if !matches!(kind.as_deref(), Some("remote" | "local")) {
                return Err(format!("profile \"{id}\" cannot be reordered"));
            }
        }
        if !profiles.reorder(&uid, &over_uid) {
            return Err(format!("could not move \"{uid}\" over \"{over_uid}\""));
        }
        Ok(())
    })
    .await?;
    Ok(crate::render::summary_at(store))
}

/// The text of the chain item `uid`'s file under `<home>/profiles`. A chain
/// item whose entry does not exist yet answers with its template so the editor
/// can create it on save; a missing file answers as empty, as upstream does.
pub async fn read_file(store: &Config, uid: String) -> Result<String, String> {
    let snapshot = store.profiles_snapshot();
    let path = match snapshot.get_item(&uid) {
        Ok(item) => {
            let file = item
                .file
                .as_deref()
                .ok_or_else(|| format!("profile \"{uid}\" has no file"))?;
            profile_path(store.paths(), file)?
        }
        Err(_) => {
            if let Some((_, _, template)) = chain_default(&uid) {
                return Ok(template.to_owned());
            }
            return Err(format!("profiles.yaml has no entry \"{uid}\""));
        }
    };
    let label = path.display().to_string();
    nsh_core::element::blocking(move || match std::fs::read_to_string(&path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("{label}: {error}")),
    })
    .await
    .map_err(|join| format!("the profile read task failed: {join}"))?
}

/// Replaces the chain item `uid`'s file with `content`, validates it by type,
/// creates a known default chain entry when the index has none yet, and — when
/// the item takes part in the current profile — renders `clash-verge.yaml` and
/// hot-reloads a running core through the shared apply pipeline. A failed
/// validation or render leaves the old file, index and runtime config in place.
pub async fn save_file(
    store: &Config,
    uid: String,
    content: String,
) -> Result<crate::render::ProfileFileSaved, String> {
    let snapshot = store.profiles_snapshot();
    let kind = match snapshot.get_item(&uid) {
        Ok(item) => item
            .itype
            .as_ref()
            .map(|kind| kind.to_string())
            .unwrap_or_default(),
        Err(_) => match chain_default(&uid) {
            Some((kind, _, _)) => kind.to_owned(),
            None => return Err(format!("profiles.yaml has no entry \"{uid}\"")),
        },
    };
    let content = nsh_core::element::blocking(move || {
        validate_file(&kind, &content)?;
        Ok::<String, String>(content)
    })
    .await
    .map_err(|join| format!("the profile validation task failed: {join}"))??;
    let affects_runtime = chain_affects_runtime(&snapshot, &uid);
    let mut snapshots = Vec::new();
    let ((), generated) = apply::commit_profiles(
        store,
        &mut snapshots,
        affects_runtime,
        |profiles, snapshots| {
            let (path, create) = match profiles.get_item(&uid) {
                Ok(item) => {
                    let file = item
                        .file
                        .as_deref()
                        .ok_or_else(|| format!("profile \"{uid}\" has no file"))?;
                    (profile_path(store.paths(), file)?, None)
                }
                Err(_) => match chain_default(&uid) {
                    Some((kind, file, _)) => (
                        profile_path(store.paths(), file)?,
                        Some((kind, file.to_owned())),
                    ),
                    None => return Err(format!("profiles.yaml has no entry \"{uid}\"")),
                },
            };
            apply::capture(snapshots, &path)?;
            io::save_bytes(&path, content.as_bytes())?;
            if let Some((kind, file)) = create {
                profiles.append_item(&PrfItem {
                    uid: Some(uid.clone().into()),
                    itype: Some(kind.into()),
                    file: Some(file.into()),
                    updated: Some(now()),
                    ..PrfItem::default()
                });
            } else if let Ok(item) = profiles.get_item_mut(&uid) {
                item.updated = Some(now());
            }
            Ok(())
        },
    )
    .await?;
    Ok(crate::render::ProfileFileSaved {
        summary: crate::render::summary_at(store),
        generated,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        ChainUids, ITEM_GROUPS, ITEM_RULES, current_body, delete_uid, import_local, import_url,
        import_url_with_name, read_file, reorder_uid, save_file, select_uid, update_all,
        update_uid,
    };
    use crate::store::{Config, Paths, ensure_defaults, io};
    use clash_verge_profile::IProfiles;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    const V1: &str = "# keep this comment
proxies:
  - name: one
    type: ss
    server: 127.0.0.1
    port: 8388
    cipher: aes-128-gcm
    password: one
proxy-groups:
  - name: Group
    type: select
    proxies: [one]
rules:
  - MATCH,Group
";

    const V2: &str = "# updated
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
  - MATCH,Group
";

    const HEADERS_V1: &str = "Content-Disposition: attachment; filename=\"Demo Subscription.yaml\"\r\n\
Subscription-Userinfo: upload=1; download=2; total=3; expire=4\r\n\
Profile-Update-Interval: 2\r\n\
Profile-Web-Page-Url: https://example.com/\r\n";

    const HEADERS_V2: &str = "Content-Disposition: attachment; filename=Changed.yaml\r\n\
Subscription-Userinfo: upload=5; download=6; total=7; expire=8\r\n";

    /// A tiny one-shot-per-response HTTP server on loopback: each connection is
    /// answered with the next response in order (`docs/p3-plan.md` §1 acceptance).
    async fn serve(
        responses: Vec<(u16, &'static str, &'static str)>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a loopback listener");
        let addr = listener.local_addr().expect("the listener's address");
        let handle = tokio::spawn(async move {
            for (status, headers, body) in responses {
                let (mut socket, _) = listener.accept().await.expect("a connection");
                let mut seen = Vec::new();
                let mut chunk = [0u8; 512];
                loop {
                    let read = socket.read(&mut chunk).await.expect("the request reads");
                    if read == 0 {
                        break;
                    }
                    seen.extend_from_slice(&chunk[..read]);
                    if seen.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    _ => "Status",
                };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket
                    .write_all(response.as_bytes())
                    .await
                    .expect("the response writes");
                let _ = socket.shutdown().await;
            }
        });
        (format!("http://{addr}/subscribe.yaml"), handle)
    }

    fn store_home() -> (tempfile::TempDir, Paths, Config) {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("the first launch creates its files");
        let store = Config::at(paths.clone());
        (tmp, paths, store)
    }

    fn profile_files(paths: &Paths) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(&paths.profiles)
            .expect("the profiles directory")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn runtime_proxy_names(paths: &Paths) -> Vec<String> {
        let text = std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).expect("YAML");
        value
            .get("proxies")
            .and_then(|proxies| proxies.as_sequence())
            .map(|proxies| {
                proxies
                    .iter()
                    .filter_map(|proxy| {
                        proxy
                            .get("name")
                            .and_then(|name| name.as_str())
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn imported_uid(store: &Config, url: String) -> String {
        let summary = import_url(store, url).await.expect("the import succeeds");
        summary.current.expect("a profile is current")
    }

    #[tokio::test]
    async fn importing_a_subscription_stores_its_body_and_metadata() {
        let _guard = crate::env_lock();
        let (url, server) = serve(vec![(200, HEADERS_V1, V1)]).await;
        let (_tmp, paths, store) = store_home();

        let summary = import_url(&store, url.clone()).await.expect("the import");
        server.await.expect("the server finishes");

        let uid = summary
            .current
            .clone()
            .expect("the first profile is current");
        assert!(uid.starts_with('R') && uid.len() == 11, "{uid}");
        let body = std::fs::read_to_string(paths.profiles.join(format!("{uid}.yaml")))
            .expect("the stored body");
        assert_eq!(body, V1, "the original text and comments are kept");

        let profiles: IProfiles =
            io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        let item = profiles.get_item(&uid).expect("the new entry");
        assert_eq!(item.itype.as_deref(), Some("remote"));
        assert_eq!(item.name.as_deref(), Some("Demo Subscription"));
        assert_eq!(item.url.as_deref(), Some(url.as_str()));
        let extra = item.extra.expect("subscription usage");
        assert_eq!(
            (extra.upload, extra.download, extra.total, extra.expire),
            (1, 2, 3, 4)
        );
        assert!(item.updated.is_some_and(|updated| updated > 0));
        let option = item.option.as_ref().expect("entry options");
        assert_eq!(option.update_interval, Some(120));
        assert_eq!(option.allow_auto_update, Some(true));
        assert_eq!(item.home.as_deref(), Some("https://example.com/"));
        assert_eq!(
            runtime_proxy_names(&paths),
            vec!["one".to_owned()],
            "the first import renders the runtime config"
        );
        let listed = summary
            .items
            .iter()
            .find(|entry| entry.uid == uid)
            .expect("the summary lists the entry");
        assert_eq!(listed.kind, "remote");
        assert!(listed.extra.is_some());

        let leftover: Vec<_> = profile_files(&paths)
            .into_iter()
            .filter(|name| name.contains(".tmp-"))
            .collect();
        assert!(leftover.is_empty(), "no temporary files: {leftover:?}");
    }

    #[tokio::test]
    async fn a_deep_link_name_wins_over_the_response_and_empty_names_fall_back() {
        let _guard = crate::env_lock();
        let (url, server) = serve(vec![(200, HEADERS_V1, V1), (200, HEADERS_V1, V1)]).await;
        let (_tmp, paths, store) = store_home();

        let summary = import_url_with_name(&store, url.clone(), Some("Work VPN".into()))
            .await
            .expect("the named import");
        let named_uid = summary.current.expect("the first profile is current");
        assert_eq!(
            store
                .profiles_snapshot()
                .get_item(&named_uid)
                .expect("the named entry")
                .name
                .as_deref(),
            Some("Work VPN"),
            "the deep link name overrides the header filename"
        );

        let summary = import_url_with_name(&store, url, Some("   ".into()))
            .await
            .expect("the blank name falls back");
        let fallback_uid = summary
            .items
            .iter()
            .find(|entry| entry.kind == "remote" && entry.uid != named_uid)
            .expect("the second entry")
            .uid
            .clone();
        assert_eq!(
            store
                .profiles_snapshot()
                .get_item(&fallback_uid)
                .expect("the fallback entry")
                .name
                .as_deref(),
            Some("Demo Subscription")
        );
        server.await.expect("the server finishes");
        let _ = paths;
    }

    #[tokio::test]
    async fn a_refused_or_unrelated_subscription_leaves_the_store_untouched() {
        let _guard = crate::env_lock();
        let (url, server) = serve(vec![(404, "", "not found"), (200, "", "hello: world\n")]).await;
        let (_tmp, paths, store) = store_home();
        let before_index = std::fs::read_to_string(paths.profiles_index()).expect("the index");
        let before_files = profile_files(&paths);

        let error = import_url(&store, url.clone())
            .await
            .expect_err("a 404 is rejected");
        assert!(error.contains("status 404"), "{error}");

        let error = import_url(&store, url)
            .await
            .expect_err("a document without proxies is rejected");
        assert!(error.contains("proxies"), "{error}");
        server.await.expect("the server finishes");

        assert_eq!(
            std::fs::read_to_string(paths.profiles_index()).expect("the index"),
            before_index,
            "profiles.yaml is unchanged"
        );
        assert_eq!(
            profile_files(&paths),
            before_files,
            "no body is left behind"
        );
        assert!(
            !paths.runtime_config.exists(),
            "no render is written when the import fails"
        );
    }

    #[tokio::test]
    async fn updating_replaces_the_body_and_runtime_config_and_a_failed_update_keeps_the_old_one() {
        let _guard = crate::env_lock();
        let (url, server) = serve(vec![
            (200, HEADERS_V1, V1),
            (200, HEADERS_V2, V2),
            (500, "", "boom"),
        ])
        .await;
        let (_tmp, paths, store) = store_home();
        let uid = imported_uid(&store, url).await;
        assert_eq!(runtime_proxy_names(&paths), vec!["one".to_owned()]);

        let summary = update_uid(&store, uid.clone())
            .await
            .expect("the update succeeds");
        assert_eq!(summary.current.as_deref(), Some(uid.as_str()));
        let body = std::fs::read_to_string(paths.profiles.join(format!("{uid}.yaml")))
            .expect("the updated body");
        assert_eq!(body, V2);
        assert_eq!(
            runtime_proxy_names(&paths),
            vec!["one".to_owned(), "two".to_owned()]
        );

        let profiles: IProfiles =
            io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        let item = profiles.get_item(&uid).expect("the entry stayed");
        assert_eq!(
            item.name.as_deref(),
            Some("Demo Subscription"),
            "the name is kept"
        );
        assert_eq!(
            profiles.current.as_deref(),
            Some(uid.as_str()),
            "the selection is kept"
        );
        let extra = item.extra.expect("the refreshed usage");
        assert_eq!(
            (extra.upload, extra.download, extra.total, extra.expire),
            (5, 6, 7, 8)
        );

        let before_body =
            std::fs::read_to_string(paths.profiles.join(format!("{uid}.yaml"))).expect("the body");
        let before_index = std::fs::read_to_string(paths.profiles_index()).expect("the index");
        let before_runtime =
            std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");
        let error = update_uid(&store, uid.clone())
            .await
            .expect_err("a 500 rejects the update");
        server.await.expect("the server finishes");
        assert!(error.contains("status 500"), "{error}");
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join(format!("{uid}.yaml"))).expect("the body"),
            before_body,
            "a failed update leaves the old body"
        );
        assert_eq!(
            std::fs::read_to_string(paths.profiles_index()).expect("the index"),
            before_index
        );
        assert_eq!(
            std::fs::read_to_string(&paths.runtime_config).expect("the runtime config"),
            before_runtime
        );
    }

    #[tokio::test]
    async fn selecting_a_broken_profile_rolls_back_the_index_and_runtime_config() {
        let _guard = crate::env_lock();
        let (url_a, server_a) = serve(vec![(200, "", V1)]).await;
        let (url_b, server_b) = serve(vec![(200, "", V2)]).await;
        let (_tmp, paths, store) = store_home();

        let uid_a = imported_uid(&store, url_a).await;
        let summary_b = import_url(&store, url_b).await.expect("the second import");
        server_a.await.expect("server a");
        server_b.await.expect("server b");
        let uid_b = summary_b
            .items
            .iter()
            .find(|entry| entry.kind == "remote" && entry.uid != uid_a)
            .expect("the second entry")
            .uid
            .clone();
        assert_eq!(
            store.profiles_snapshot().current.as_deref(),
            Some(uid_a.as_str()),
            "importing a second profile keeps the first current"
        );

        select_uid(&store, uid_b.clone())
            .await
            .expect("selecting the second profile");
        assert_eq!(
            store.profiles_snapshot().current.as_deref(),
            Some(uid_b.as_str())
        );
        assert_eq!(
            runtime_proxy_names(&paths),
            vec!["one".to_owned(), "two".to_owned()]
        );

        std::fs::write(paths.profiles.join(format!("{uid_a}.yaml")), "proxies: [\n")
            .expect("a broken profile body");
        let before_index = std::fs::read_to_string(paths.profiles_index()).expect("the index");
        let before_runtime =
            std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");

        let error = select_uid(&store, uid_a)
            .await
            .expect_err("the broken profile does not render");
        assert!(error.contains("rendering the profile"), "{error}");
        assert_eq!(
            store.profiles_snapshot().current.as_deref(),
            Some(uid_b.as_str()),
            "the previous selection stays in memory"
        );
        assert_eq!(
            std::fs::read_to_string(paths.profiles_index()).expect("the index"),
            before_index,
            "profiles.yaml is restored"
        );
        assert_eq!(
            std::fs::read_to_string(&paths.runtime_config).expect("the runtime config"),
            before_runtime,
            "clash-verge.yaml is restored"
        );
    }

    #[tokio::test]
    async fn deleting_profiles_removes_files_and_promotes_the_next_current() {
        let _guard = crate::env_lock();
        let (url_a, server_a) = serve(vec![(200, "", V1)]).await;
        let (url_b, server_b) = serve(vec![(200, "", V2)]).await;
        let (_tmp, paths, store) = store_home();
        let uid_a = imported_uid(&store, url_a).await;
        let summary_b = import_url(&store, url_b).await.expect("the second import");
        server_a.await.expect("server a");
        server_b.await.expect("server b");
        let uid_b = summary_b
            .items
            .iter()
            .find(|entry| entry.kind == "remote" && entry.uid != uid_a)
            .expect("the second entry")
            .uid
            .clone();

        delete_uid(&store, uid_b.clone())
            .await
            .expect("delete second");
        assert!(!paths.profiles.join(format!("{uid_b}.yaml")).exists());
        assert_eq!(
            store.profiles_snapshot().current.as_deref(),
            Some(uid_a.as_str()),
            "deleting a non-current entry keeps the selection"
        );

        delete_uid(&store, uid_a.clone())
            .await
            .expect("delete current");
        assert!(!paths.profiles.join(format!("{uid_a}.yaml")).exists());
        assert_eq!(store.profiles_snapshot().current, None);
        let runtime = std::fs::read_to_string(&paths.runtime_config).expect("the runtime config");
        assert!(
            !runtime.contains("name: one"),
            "the deleted profile is gone from the config"
        );
        assert!(delete_uid(&store, "Merge".into()).await.is_err());
    }

    #[tokio::test]
    async fn a_missing_system_trust_store_reports_a_readable_certificate_error() {
        let _guard = crate::env_lock();
        let empty_dir = tempfile::tempdir().expect("an empty directory");
        let empty_file = tempfile::NamedTempFile::new().expect("an empty file");
        let previous = (
            std::env::var_os("SSL_CERT_FILE"),
            std::env::var_os("SSL_CERT_DIR"),
        );
        unsafe {
            std::env::set_var("SSL_CERT_FILE", empty_file.path());
            std::env::set_var("SSL_CERT_DIR", empty_dir.path());
        }
        let result =
            crate::store::subscription::fetch("https://example.invalid/sub.yaml", None).await;
        unsafe {
            match previous.0 {
                Some(value) => std::env::set_var("SSL_CERT_FILE", value),
                None => std::env::remove_var("SSL_CERT_FILE"),
            }
            match previous.1 {
                Some(value) => std::env::set_var("SSL_CERT_DIR", value),
                None => std::env::remove_var("SSL_CERT_DIR"),
            }
        }
        let error = result.expect_err("no trust store means no HTTPS client");
        assert!(
            error.contains("certificate store"),
            "the message says why: {error}"
        );
    }

    /// A store's files, as the first launch leaves them.
    fn home(tmp: &std::path::Path) -> Paths {
        let paths = Paths::at(tmp);
        ensure_defaults(&paths).expect("the first launch creates its files");
        paths
    }

    #[tokio::test]
    async fn a_store_with_no_current_profile_renders_from_an_empty_body() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = home(tmp.path());
        let profiles = io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");

        let body = current_body(&paths, &profiles)
            .await
            .expect("an empty body");

        assert!(
            body.is_empty(),
            "no current profile means no keys: {body:?}"
        );
    }

    #[tokio::test]
    async fn the_current_profile_is_read_from_the_profiles_directory() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = home(tmp.path());
        std::fs::write(
            paths.profiles_index(),
            "current: sub\nitems:\n  - uid: sub\n    type: local\n    name: Sub\n    file: sub.yaml\n",
        )
        .expect("an index");
        std::fs::write(paths.profiles.join("sub.yaml"), "mixed-port: 7890\n").expect("a body");

        let profiles = io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        let body = current_body(&paths, &profiles)
            .await
            .expect("the body is read");

        assert_eq!(body.len(), 1, "the body's own keys come through: {body:?}");
    }

    #[tokio::test]
    async fn a_current_uid_with_no_entry_names_what_is_missing() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = home(tmp.path());
        std::fs::write(paths.profiles_index(), "current: gone\nitems: []\n").expect("an index");

        let profiles = io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        let error = current_body(&paths, &profiles)
            .await
            .expect_err("the entry is missing");

        assert!(error.contains("gone"), "the message names the uid: {error}");
    }

    #[test]
    fn a_profile_with_no_options_renders_through_the_fixed_chain() {
        let uids = ChainUids::of(None);

        assert_eq!(uids.merge, "Merge");
        assert_eq!(uids.script, "Script");
        assert_eq!(uids.rules, "Rules");
        assert_eq!(uids.proxies, "Proxies");
        assert_eq!(uids.groups, "Groups");
    }

    #[test]
    fn a_profile_with_options_overrides_only_what_it_names() {
        let item: clash_verge_profile::PrfItem =
            serde_yaml_ng::from_str("uid: sub\noption:\n  merge: MyMerge\n  groups: MyGroups\n")
                .expect("an item");

        let uids = ChainUids::of(Some(&item));

        assert_eq!(uids.merge, "MyMerge");
        assert_eq!(uids.groups, "MyGroups");
        assert_eq!(
            uids.script, "Script",
            "an unnamed companion keeps the fallback"
        );
    }

    #[tokio::test]
    async fn importing_a_local_file_copies_its_body_and_accepts_a_file_url() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let (_home, paths, store) = store_home();
        let source = tmp.path().join("Local Sample.yaml");
        std::fs::write(&source, V1).expect("a local profile");

        let summary = import_local(&store, source.to_string_lossy().into_owned())
            .await
            .expect("the local import");
        let uid = summary
            .current
            .clone()
            .expect("the first profile is current");
        assert!(uid.starts_with('L') && uid.len() == 11, "{uid}");
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join(format!("{uid}.yaml")))
                .expect("the stored body"),
            V1,
            "comments and text are kept"
        );
        let profiles: IProfiles =
            io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        let item = profiles.get_item(&uid).expect("the entry");
        assert_eq!(item.itype.as_deref(), Some("local"));
        assert_eq!(item.name.as_deref(), Some("Local Sample"));
        assert_eq!(item.file.as_deref(), Some(format!("{uid}.yaml").as_str()));
        assert!(item.updated.is_some_and(|updated| updated > 0));
        assert_eq!(runtime_proxy_names(&paths), vec!["one".to_owned()]);

        let second = tmp.path().join("Second.yaml");
        std::fs::write(&second, V2).expect("a second local profile");
        let file_url = url::Url::from_file_path(&second)
            .expect("a file URL")
            .to_string();
        let next = import_local(&store, file_url)
            .await
            .expect("a file URL imports too");
        assert_eq!(next.current.as_deref(), Some(uid.as_str()));
        let local: Vec<_> = next
            .items
            .iter()
            .filter(|entry| entry.kind == "local")
            .collect();
        assert_eq!(local.len(), 2);
        assert_eq!(local[1].name, "Second");
    }

    #[tokio::test]
    async fn an_unreadable_or_invalid_local_file_leaves_the_store_untouched() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let (_home, paths, store) = store_home();
        let before_index = std::fs::read_to_string(paths.profiles_index()).expect("the index");
        let before_files = profile_files(&paths);

        let error = import_local(
            &store,
            tmp.path().join("missing.yaml").display().to_string(),
        )
        .await
        .expect_err("a missing file is refused");
        assert!(error.contains("failed to read"), "{error}");

        let broken = tmp.path().join("Broken.yaml");
        std::fs::write(&broken, "proxies: [\n").expect("broken YAML");
        let error = import_local(&store, broken.display().to_string())
            .await
            .expect_err("broken YAML is refused");
        assert!(error.contains("not a valid profile"), "{error}");

        assert_eq!(
            std::fs::read_to_string(paths.profiles_index()).expect("the index"),
            before_index
        );
        assert_eq!(profile_files(&paths), before_files);
        assert!(
            !paths.runtime_config.exists(),
            "no render on a failed import"
        );
    }

    #[tokio::test]
    async fn updating_all_refreshes_each_remote_and_reports_the_failures() {
        let _guard = crate::env_lock();
        let (url_a, server_a) = serve(vec![(200, HEADERS_V1, V1), (200, HEADERS_V2, V2)]).await;
        let (url_b, server_b) = serve(vec![(200, HEADERS_V1, V1), (500, "", "boom")]).await;
        let (_tmp, paths, store) = store_home();
        let uid_a = imported_uid(&store, url_a).await;
        let summary_b = import_url(&store, url_b).await.expect("the second import");
        server_a.abort();
        server_b.abort();
        let uid_b = summary_b
            .items
            .iter()
            .find(|entry| entry.kind == "remote" && entry.uid != uid_a)
            .expect("the second entry")
            .uid
            .clone();

        let (url_a2, server_a2) = serve(vec![(200, HEADERS_V2, V2)]).await;
        let (url_b2, server_b2) = serve(vec![(500, "", "boom")]).await;
        // Point the same entries at the next pair of one-response servers.
        let mut profiles: IProfiles =
            io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        profiles.get_item_mut(&uid_a).expect("a").url = Some(url_a2.clone().into());
        profiles.get_item_mut(&uid_b).expect("b").url = Some(url_b2.clone().into());
        io::save_yaml(
            &paths.profiles_index(),
            &profiles,
            Some("# Profiles Config for Clash Verge"),
        )
        .expect("save index");
        let store = Config::at(paths.clone());

        let outcome = update_all(&store).await.expect("the batch runs");
        server_a2.await.expect("server a2");
        server_b2.await.expect("server b2");
        assert_eq!(outcome.summary.current.as_deref(), Some(uid_a.as_str()));
        assert_eq!(outcome.failures.len(), 1);
        assert_eq!(outcome.failures[0].uid, uid_b);
        assert_eq!(outcome.failures[0].name, "Demo Subscription");
        assert!(outcome.failures[0].message.contains("status 500"));
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join(format!("{uid_a}.yaml")))
                .expect("the refreshed body"),
            V2
        );
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join(format!("{uid_b}.yaml")))
                .expect("the failed body stays"),
            V1
        );
        assert_eq!(
            runtime_proxy_names(&paths),
            vec!["one".to_owned(), "two".to_owned()]
        );
    }

    #[tokio::test]
    async fn reordering_moves_a_profile_and_refuses_chain_items() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let (_home, paths, store) = store_home();
        let first = tmp.path().join("Alpha.yaml");
        let second = tmp.path().join("Beta.yaml");
        std::fs::write(&first, V1).expect("alpha");
        std::fs::write(&second, V2).expect("beta");
        let uid_a = import_local(&store, first.display().to_string())
            .await
            .expect("alpha import")
            .current
            .expect("alpha current");
        let summary = import_local(&store, second.display().to_string())
            .await
            .expect("beta import");
        let uid_b = summary
            .items
            .iter()
            .find(|entry| entry.uid != uid_a && entry.kind == "local")
            .expect("beta entry")
            .uid
            .clone();
        let order = |summary: &crate::render::ProfileSummary| -> Vec<String> {
            summary
                .items
                .iter()
                .filter(|entry| entry.kind == "local" || entry.kind == "remote")
                .map(|entry| entry.uid.clone())
                .collect()
        };
        assert_eq!(order(&summary), vec![uid_a.clone(), uid_b.clone()]);

        let reordered = reorder_uid(&store, uid_b.clone(), uid_a.clone())
            .await
            .expect("beta moves above alpha");
        assert_eq!(order(&reordered), vec![uid_b.clone(), uid_a.clone()]);
        assert_eq!(reordered.current.as_deref(), Some(uid_a.as_str()));
        let profiles: IProfiles =
            io::read_yaml(&paths.profiles_index()).expect("profiles.yaml parses");
        let uids: Vec<_> = profiles
            .items
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter_map(|item| item.uid.as_ref().map(|uid| uid.to_string()))
            .collect();
        assert_eq!(
            uids,
            vec!["Merge", "Script", uid_b.as_str(), uid_a.as_str()]
        );

        let error = reorder_uid(&store, "Merge".into(), uid_a.clone())
            .await
            .expect_err("chain items cannot be reordered");
        assert!(error.contains("cannot be reordered"), "{error}");
        let error = reorder_uid(&store, uid_a, "missing".into())
            .await
            .expect_err("a missing target is refused");
        assert!(error.contains("missing"), "{error}");
    }

    #[tokio::test]
    async fn saving_a_chain_file_validates_renders_and_rolls_back_a_broken_edit() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let (_home, paths, store) = store_home();
        let source = tmp.path().join("Alpha.yaml");
        std::fs::write(&source, V1).expect("alpha");
        import_local(&store, source.display().to_string())
            .await
            .expect("alpha import");

        assert_eq!(
            read_file(&store, "Merge".into()).await.expect("merge text"),
            super::ITEM_MERGE
        );
        assert_eq!(
            read_file(&store, "Script".into())
                .await
                .expect("script text"),
            clash_verge_config_render::ITEM_SCRIPT
        );
        assert!(read_file(&store, "Missing".into()).await.is_err());

        let merge = "tcp-concurrent: true\n";
        let saved = save_file(&store, "Merge".into(), merge.to_owned())
            .await
            .expect("the merge saves");
        assert!(saved.generated.is_some(), "the current chain renders");
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join("Merge.yaml")).expect("Merge.yaml"),
            merge
        );
        let runtime = std::fs::read_to_string(&paths.runtime_config).expect("runtime config");
        assert!(runtime.contains("tcp-concurrent: true"), "{runtime}");
        assert_eq!(
            read_file(&store, "Merge".into()).await.expect("merge text"),
            merge
        );

        let before_index = std::fs::read_to_string(paths.profiles_index()).expect("index");
        let before_runtime = std::fs::read_to_string(&paths.runtime_config).expect("runtime");
        let error = save_file(&store, "Merge".into(), "tcp-concurrent: [\n".into())
            .await
            .expect_err("broken YAML is refused");
        assert!(error.contains("merge file is not valid YAML"), "{error}");
        assert_eq!(
            std::fs::read_to_string(paths.profiles.join("Merge.yaml")).expect("Merge.yaml"),
            merge,
            "the old file is kept"
        );
        assert_eq!(
            std::fs::read_to_string(paths.profiles_index()).expect("index"),
            before_index
        );
        assert_eq!(
            std::fs::read_to_string(&paths.runtime_config).expect("runtime"),
            before_runtime
        );

        let error = save_file(&store, "Rules".into(), "prepend: [\n".into())
            .await
            .expect_err("a broken rules file is refused");
        assert!(error.contains("rules file is not valid"), "{error}");
    }

    #[tokio::test]
    async fn saving_a_default_chain_item_creates_its_entry_and_file() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("defaults");
        std::fs::write(
            paths.profiles_index(),
            "current: L1\nitems:\n  - uid: L1\n    type: local\n    name: Local\n    file: Local.yaml\n",
        )
        .expect("an index without chain entries");
        std::fs::write(paths.profiles.join("Local.yaml"), V1).expect("a local body");
        let store = Config::at(paths.clone());

        assert_eq!(
            read_file(&store, "Rules".into()).await.expect("template"),
            ITEM_RULES
        );
        assert_eq!(
            read_file(&store, "Groups".into()).await.expect("template"),
            ITEM_GROUPS
        );
        let saved = save_file(&store, "Rules".into(), ITEM_RULES.to_owned())
            .await
            .expect("the rules item is created");
        assert!(saved.generated.is_some());
        assert!(
            paths.profiles.join("Rules.yaml").is_file(),
            "Rules.yaml is written"
        );
        let item = saved
            .summary
            .items
            .iter()
            .find(|entry| entry.uid == "Rules")
            .expect("the new index entry");
        assert_eq!(item.kind, "rules");
        assert_eq!(item.name, "");
        assert_eq!(
            read_file(&store, "Rules".into()).await.expect("saved text"),
            ITEM_RULES
        );
    }
}
