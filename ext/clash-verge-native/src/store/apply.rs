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

use super::{Config, PROFILES_HEADER, io};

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
        && crate::core::status().mode == "sidecar"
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
