//! `profiles.yaml` and the profile bodies it indexes (`docs/p2-runtime.md` §1.3).
//!
//! P2-B reads the index — already loaded into the store's profiles layer — and
//! the body of the profile it names. Nothing here creates a profile: a
//! subscription arrives with P3's downloader, and the index operations it will
//! call are on `clash_verge_profile::IProfiles` already (`append_item`,
//! `reorder`, `plan_delete_item`), so a wrapper here would have no second caller
//! to earn its place.

use clash_verge_profile::{IProfiles, PrfItem};
use serde_yaml_ng::Mapping;

use super::{Paths, io};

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

#[cfg(test)]
mod tests {
    use super::{ChainUids, current_body};
    use crate::store::{Paths, ensure_defaults, io};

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
}
