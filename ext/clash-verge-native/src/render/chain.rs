//! Reading the chain items a profile renders through
//! (`src-tauri/src/enhance/chain.rs`).
//!
//! One cache for the process, keyed by the item's path and invalidated by its
//! mtime and length: generating again after the user edits a profile parses only
//! the items that changed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::SystemTime,
};

use clash_verge_config_render::{ChainItem, ChainType, SeqMap};
use clash_verge_profile::PrfItem;

use crate::store::io;

struct Cached {
    mtime: SystemTime,
    len: u64,
    item: Arc<ChainItem>,
}

static CACHE: LazyLock<Mutex<HashMap<PathBuf, Cached>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The chain item `item` describes, or `None` when it has no type or file, or the
/// file cannot be read: the caller renders without that enhancement, as upstream
/// does.
pub async fn load_chain_item(profiles: &Path, item: &PrfItem) -> Option<Arc<ChainItem>> {
    let itype = item.itype.as_deref()?;
    let path = profiles.join(item.file.as_deref()?);

    let (mtime, len) = metadata(&path).await?;
    if let Some(cached) = CACHE.lock().ok()?.get(&path)
        && cached.mtime == mtime
        && cached.len == len
    {
        return Some(Arc::clone(&cached.item));
    }

    let data = match itype {
        "script" => ChainType::Script(read(&path).await?.into()),
        "merge" => ChainType::Merge(parse(&path, io::read_mapping).await?),
        "rules" | "proxies" | "groups" => {
            let sequence = parse(&path, io::read_yaml::<SeqMap>).await?;
            match itype {
                "rules" => ChainType::Rules(sequence),
                "proxies" => ChainType::Proxies(sequence),
                _ => ChainType::Groups(sequence),
            }
        }
        _ => return None,
    };
    let loaded = Arc::new(ChainItem {
        uid: item.uid.clone().unwrap_or_default(),
        data,
    });

    CACHE.lock().ok()?.insert(
        path,
        Cached {
            mtime,
            len,
            item: Arc::clone(&loaded),
        },
    );
    Some(loaded)
}

/// The file's mtime and length, off the engine thread.
async fn metadata(path: &Path) -> Option<(SystemTime, u64)> {
    let path = path.to_owned();
    nsh_core::element::blocking(move || {
        let meta = std::fs::metadata(&path).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
    .await
    .ok()?
}

async fn read(path: &Path) -> Option<String> {
    let path = path.to_owned();
    nsh_core::element::blocking(move || std::fs::read_to_string(&path).ok())
        .await
        .ok()?
}

/// Runs a file's own reader on the blocking pool: a rule or proxy set can be
/// megabytes of YAML (`docs/p2-runtime.md` R7).
async fn parse<T: Send + 'static>(
    path: &Path,
    reader: impl FnOnce(&Path) -> Result<T, String> + Send + 'static,
) -> Option<T> {
    let path = path.to_owned();
    nsh_core::element::blocking(move || reader(&path).ok())
        .await
        .ok()?
}

#[cfg(test)]
mod tests {
    use super::load_chain_item;
    use clash_verge_config_render::ChainType;
    use clash_verge_profile::PrfItem;

    fn item(itype: &str, file: &str) -> PrfItem {
        let yaml = format!("uid: {file}\ntype: {itype}\nfile: {file}\n");
        serde_yaml_ng::from_str(&yaml).expect("an item")
    }

    #[tokio::test]
    async fn an_unchanged_file_comes_from_the_cache() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let merge = item("merge", "Merge.yaml");
        std::fs::write(tmp.path().join("Merge.yaml"), "tcp-concurrent: true\n").expect("a merge");

        let first = load_chain_item(tmp.path(), &merge)
            .await
            .expect("the merge loads");
        let same = load_chain_item(tmp.path(), &merge)
            .await
            .expect("the merge loads");

        assert!(
            std::sync::Arc::ptr_eq(&first, &same),
            "a file nothing touched is the same value, not a second parse"
        );

        let ChainType::Merge(map) = &first.data else {
            panic!("a merge item is a mapping");
        };
        assert_eq!(
            map.get("tcp-concurrent").and_then(|value| value.as_bool()),
            Some(true),
            "the file's keys come through"
        );
    }

    #[tokio::test]
    async fn a_changed_file_is_parsed_again() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let merge = item("merge", "Merge.yaml");
        std::fs::write(tmp.path().join("Merge.yaml"), "a: 1\n").expect("a merge");
        let first = load_chain_item(tmp.path(), &merge)
            .await
            .expect("the merge loads");

        std::fs::write(tmp.path().join("Merge.yaml"), "bbbb: 2\n").expect("a longer merge");
        let second = load_chain_item(tmp.path(), &merge)
            .await
            .expect("the merge loads");

        assert!(
            !std::sync::Arc::ptr_eq(&first, &second),
            "a file whose length changed is parsed again"
        );
        let ChainType::Merge(map) = &second.data else {
            panic!("a merge item is a mapping");
        };
        assert!(map.get("bbbb").is_some(), "the new keys are there: {map:?}");
    }

    #[tokio::test]
    async fn a_missing_file_leaves_the_default() {
        let tmp = tempfile::tempdir().expect("a temporary directory");

        assert!(
            load_chain_item(tmp.path(), &item("merge", "gone.yaml"))
                .await
                .is_none(),
            "no file, no chain item"
        );
        assert!(
            load_chain_item(tmp.path(), &item("unknown", "Merge.yaml"))
                .await
                .is_none(),
            "an unknown type is not a chain item"
        );
    }

    #[tokio::test]
    async fn a_proxy_set_is_read_as_prepend_and_append() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        // Upstream's own template (`src-tauri/src/utils/tmpl.rs` `ITEM_PROXIES`) writes
        // all three keys: `SeqMap` takes no defaults, so a file without `delete`
        // does not parse and the item falls back to empty, as upstream's does.
        std::fs::write(
            tmp.path().join("Proxies.yaml"),
            "prepend:\n  - name: one\nappend:\n  - name: two\ndelete: []\n",
        )
        .expect("a proxy set");

        let proxies = load_chain_item(tmp.path(), &item("proxies", "Proxies.yaml"))
            .await
            .expect("the set loads");

        let ChainType::Proxies(set) = &proxies.data else {
            panic!("a proxy set is a sequence set");
        };
        assert_eq!(set.prepend.len(), 1, "the prepended entry: {set:?}");
        assert_eq!(set.append.len(), 1, "the appended entry: {set:?}");
    }
}
