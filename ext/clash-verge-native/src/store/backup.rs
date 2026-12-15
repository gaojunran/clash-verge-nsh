//! Local backup export/import (`docs/settings.md`).
//!
//! A backup is a zip holding `profiles/` plus `verge.yaml`, `config.yaml` and
//! `profiles.yaml`, the same layout upstream's `clash-verge-backup-archive`
//! writes. Import validates every entry before touching the live files, then
//! replaces them atomically, reloads the store and re-renders the runtime
//! config if a step fails.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read as _, Write as _},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use clash_verge_backup_archive::BackupWriter;
use clash_verge_profile::IProfiles;
use zip::ZipArchive;

use super::{Config, Paths, VERGE_HEADER, apply::Snapshot, encrypt, io, verge::IVerge};
use crate::render;

const CONFIG_FILES: [&str; 3] = ["verge.yaml", "config.yaml", "profiles.yaml"];
const MAX_ENTRIES: usize = 4096;
const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

fn serial() -> u64 {
    TEMP_SERIAL.fetch_add(1, Ordering::Relaxed)
}

/// `clash-verge-backup-<unix seconds>.zip` proposed by the save dialog.
pub fn default_file_name() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    format!("clash-verge-backup-{seconds}.zip")
}

fn collect_profile_files(
    base: &Path,
    relative: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let dir = if relative.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(relative)
    };
    if !dir.exists() {
        return match std::fs::metadata(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(format!("{}: cannot read profiles", dir.display())),
        };
    }
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map_err(|error| format!("{}: {error}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let path = relative.join(&name);
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", entry.path().display()))?;
        if file_type.is_dir() {
            collect_profile_files(base, &path, out)?;
        } else if file_type.is_file() {
            out.push(path);
        } else if file_type.is_symlink() {
            return Err(format!(
                "profiles/{}: backups include regular files only",
                path.display()
            ));
        }
    }
    Ok(())
}

fn has_webdav_keys(bytes: &[u8]) -> bool {
    const KEYS: [&[u8]; 3] = [b"webdav_url", b"webdav_username", b"webdav_password"];
    KEYS.iter()
        .any(|key| bytes.windows(key.len()).any(|window| window == *key))
}

/// Removes the WebDAV fields from `verge.yaml` before it enters an archive:
/// their ciphertext belongs to this machine's key (upstream strips them too).
fn stripped_verge(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if !has_webdav_keys(&bytes) {
        return Ok(bytes);
    }
    let mut value: serde_yaml_ng::Value = serde_yaml_ng::from_str(
        std::str::from_utf8(&bytes).map_err(|error| format!("{}: {error}", path.display()))?,
    )
    .map_err(|error| format!("{}: {error}", path.display()))?;
    let mapping = value
        .as_mapping_mut()
        .ok_or_else(|| format!("{}: not a YAML mapping", path.display()))?;
    for key in ["webdav_url", "webdav_username", "webdav_password"] {
        mapping.remove(serde_yaml_ng::Value::String(key.to_owned()));
    }
    serde_yaml_ng::to_string(&value)
        .map(String::into_bytes)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn temporary_beside(target: &Path, label: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup".into());
    target.with_file_name(format!(
        ".{name}.{label}-{}-{}",
        std::process::id(),
        serial()
    ))
}

/// Writes `profiles/`, `verge.yaml`, `config.yaml` and `profiles.yaml` to a zip
/// at `target`, replacing it atomically through a temporary file.
pub fn export_to(paths: &Paths, target: &Path) -> Result<(), String> {
    if let Some(parent) = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let temporary = temporary_beside(target, "tmp");
    let written = (|| -> Result<(), String> {
        let file = File::create(&temporary)
            .map_err(|error| format!("{}: {error}", temporary.display()))?;
        let mut writer = BackupWriter::new(file)
            .map_err(|error| format!("building the backup archive: {error}"))?;

        let mut profiles = Vec::new();
        collect_profile_files(&paths.profiles, Path::new(""), &mut profiles)?;
        for relative in profiles {
            let source = paths.profiles.join(&relative);
            let bytes =
                fs::read(&source).map_err(|error| format!("{}: {error}", source.display()))?;
            writer
                .start_profile(&slash_path(&relative))
                .map_err(|error| format!("adding profiles/{}: {error}", relative.display()))?
                .write_all(&bytes)
                .map_err(|error| format!("{}: {error}", source.display()))?;
        }
        for (name, source) in [
            ("verge.yaml", paths.verge()),
            ("config.yaml", paths.clash()),
            ("profiles.yaml", paths.profiles_index()),
        ] {
            let bytes = if name == "verge.yaml" {
                stripped_verge(&source)?
            } else {
                fs::read(&source).map_err(|error| format!("{}: {error}", source.display()))?
            };
            writer
                .start_file(name)
                .map_err(|error| format!("adding {name}: {error}"))?
                .write_all(&bytes)
                .map_err(|error| format!("{name}: {error}"))?;
        }
        let file = writer
            .finish()
            .map_err(|error| format!("finishing the backup archive: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("{}: {error}", temporary.display()))?;
        Ok(())
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    fs::rename(&temporary, target).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("{}: {error}", target.display())
    })
}

/// Checks one zip entry name and returns the path relative to the staging
/// directory. Only the documented layout is accepted.
fn validated_relative(name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.split('/').any(|part| part == "." || part == "..")
    {
        return Err(format!("backup contains an unsafe path: {name:?}"));
    }
    if name
        .split('/')
        .any(|part| part.is_empty() && !name.ends_with('/'))
    {
        return Err(format!("backup contains an unsafe path: {name:?}"));
    }
    let trimmed = name.trim_end_matches('/');
    let allowed = matches!(
        trimmed,
        "verge.yaml" | "config.yaml" | "profiles.yaml" | "profiles"
    ) || trimmed.starts_with("profiles/");
    if !allowed {
        return Err(format!("backup contains an unexpected entry: {name:?}"));
    }
    if matches!(trimmed, "verge.yaml" | "config.yaml" | "profiles.yaml") && name.ends_with('/') {
        return Err(format!("backup entry should be a file: {name:?}"));
    }
    Ok(PathBuf::from(trimmed))
}

fn extract_validated(archive_path: &Path, staging: &Path) -> Result<(), String> {
    let file =
        File::open(archive_path).map_err(|error| format!("{}: {error}", archive_path.display()))?;
    let mut archive =
        ZipArchive::new(file).map_err(|error| format!("not a valid zip backup: {error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err("backup contains too many entries".into());
    }
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut has_profiles = false;

    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("reading the backup entry: {error}"))?;
        let name = entry
            .name()
            .map_err(|error| format!("reading a backup entry name: {error}"))?
            .into_owned();
        let relative = validated_relative(&name)?;
        if !seen.insert(name.clone()) {
            return Err(format!("backup contains a duplicate entry: {name:?}"));
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(format!("backup entry is a symlink: {name:?}"));
        }
        let trimmed = name.trim_end_matches('/');
        if trimmed == "profiles" || trimmed.starts_with("profiles/") {
            has_profiles = true;
        }
        let destination = staging.join(&relative);
        if entry.is_dir() || name.ends_with('/') {
            if !matches!(trimmed, "profiles") && !trimmed.starts_with("profiles/") {
                return Err(format!("backup entry is not a directory: {name:?}"));
            }
            fs::create_dir_all(&destination)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
            continue;
        }
        if entry.size() > MAX_TOTAL_BYTES.saturating_sub(total) {
            return Err("backup is too large".into());
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        let remaining = MAX_TOTAL_BYTES.saturating_sub(total);
        let mut data = Vec::with_capacity(entry.size().min(1024 * 1024) as usize);
        let mut limited = entry.take(remaining + 1);
        limited
            .read_to_end(&mut data)
            .map_err(|error| format!("reading backup entry {name:?}: {error}"))?;
        if data.len() as u64 > remaining {
            return Err("backup is too large".into());
        }
        total += data.len() as u64;
        fs::write(&destination, &data)
            .map_err(|error| format!("{}: {error}", destination.display()))?;
    }

    if !has_profiles {
        return Err("backup is missing the profiles directory".into());
    }
    for name in CONFIG_FILES {
        if !staging.join(name).is_file() {
            return Err(format!("backup is missing {name}"));
        }
    }
    fs::create_dir_all(staging.join("profiles"))
        .map_err(|error| format!("{}: {error}", staging.join("profiles").display()))?;

    io::read_mapping(&staging.join("verge.yaml"))?;
    io::read_mapping(&staging.join("config.yaml"))?;
    let profiles: IProfiles = io::read_yaml(&staging.join("profiles.yaml"))?;
    let _ = profiles;
    Ok(())
}

fn restore_snapshots(snapshots: &[Snapshot]) {
    for snapshot in snapshots.iter().rev() {
        if let Err(error) = snapshot.restore() {
            eprintln!("backup: could not restore a file: {error}");
        }
    }
}

/// Imports a backup archive: validates and extracts it to a staging directory
/// first, then replaces the live files under the write lock.
pub async fn import_to(store: &Config, archive_path: &Path) -> Result<(), String> {
    let paths = store.paths();
    let staging = paths
        .home
        .join(format!(".backup-stage-{}-{}", std::process::id(), serial()));
    fs::create_dir_all(&staging).map_err(|error| format!("{}: {error}", staging.display()))?;
    let source = archive_path.to_path_buf();
    let staged = staging.clone();
    let extracted = nsh_core::element::blocking(move || extract_validated(&source, &staged)).await;
    let extracted = match extracted {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(error),
        Err(error) => Err(format!("backup extraction did not finish: {error}")),
    };
    if let Err(error) = extracted {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }

    let result = import_staged(store, &staging).await;
    let _ = fs::remove_dir_all(&staging);
    result
}

/// Puts the live WebDAV credentials back into a restored `verge.yaml` (and
/// removes any the archive carried from another machine), without rewriting a
/// file that needs neither.
fn sync_webdav_credentials(
    paths: &Paths,
    credentials: [(&str, Option<String>); 3],
) -> Result<(), String> {
    let path = paths.verge();
    let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let has_archive_keys = has_webdav_keys(&bytes);
    let has_live = credentials.iter().any(|(_, value)| value.is_some());
    if !has_archive_keys && !has_live {
        return Ok(());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let mut value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(text).map_err(|error| format!("{}: {error}", path.display()))?;
    let mapping = value
        .as_mapping_mut()
        .ok_or_else(|| format!("{}: not a YAML mapping", path.display()))?;
    for (key, _) in &credentials {
        mapping.remove(serde_yaml_ng::Value::String((*key).to_owned()));
    }
    for (key, secret) in &credentials {
        if let Some(secret) = secret {
            let encrypted = encrypt::encrypt_optional_string(&paths.home, secret)?;
            mapping.insert(
                serde_yaml_ng::Value::String((*key).to_owned()),
                serde_yaml_ng::Value::String(encrypted),
            );
        }
    }
    let yaml = serde_yaml_ng::to_string(&value)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    io::save_yaml_str(&path, &yaml, Some(VERGE_HEADER))
}

async fn import_staged(store: &Config, staging: &Path) -> Result<(), String> {
    let _write = super::lock_write().await;
    let paths = store.paths();
    let live_verge: IVerge = store.verge_snapshot();
    let webdav_credentials = [
        ("webdav_url", live_verge.webdav_url),
        ("webdav_username", live_verge.webdav_username),
        ("webdav_password", live_verge.webdav_password),
    ];
    let backup_dir = paths.home.join(format!(
        ".backup-profiles-{}-{}",
        std::process::id(),
        serial()
    ));

    let mut snapshots = Vec::new();
    for path in [
        paths.verge(),
        paths.clash(),
        paths.profiles_index(),
        paths.runtime_config.clone(),
    ] {
        snapshots.push(Snapshot::capture(path)?);
    }

    let mut moved_old = false;
    let replaced = (|| -> Result<(), String> {
        if paths.profiles.exists() {
            fs::rename(&paths.profiles, &backup_dir)
                .map_err(|error| format!("{}: {error}", backup_dir.display()))?;
            moved_old = true;
        }
        fs::rename(staging.join("profiles"), &paths.profiles)
            .map_err(|error| format!("replacing {}: {error}", paths.profiles.display()))?;
        for (name, destination) in [
            ("verge.yaml", paths.verge()),
            ("config.yaml", paths.clash()),
            ("profiles.yaml", paths.profiles_index()),
        ] {
            let bytes = fs::read(staging.join(name))
                .map_err(|error| format!("{}: {error}", staging.join(name).display()))?;
            io::save_bytes(&destination, &bytes)?;
        }
        sync_webdav_credentials(paths, webdav_credentials)?;
        Ok(())
    })();
    if let Err(error) = replaced {
        if moved_old {
            let _ = fs::remove_dir_all(&paths.profiles);
            let _ = fs::rename(&backup_dir, &paths.profiles);
        } else if paths.profiles.exists() {
            let _ = fs::remove_dir_all(&paths.profiles);
        }
        restore_snapshots(&snapshots);
        return Err(error);
    }

    let applied = async {
        store.reload()?;
        render::render_current(store).await?;
        Ok::<(), String>(())
    }
    .await;
    if let Err(error) = applied {
        if moved_old {
            let _ = fs::remove_dir_all(&paths.profiles);
            let _ = fs::rename(&backup_dir, &paths.profiles);
        } else if paths.profiles.exists() {
            let _ = fs::remove_dir_all(&paths.profiles);
        }
        restore_snapshots(&snapshots);
        let _ = store.reload();
        return Err(error);
    }

    if moved_old {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    if crate::core::status().mode != "notRunning"
        && let Err(error) = crate::core::reload().await
    {
        return Err(format!(
            "the backup was restored, but the core did not apply it: {error}"
        ));
    }
    Ok(())
}

/// Opens the desktop's file dialog for a backup zip.
pub async fn pick_file() -> Result<Option<String>, String> {
    let dialog = nsh_core::file_dialog::OpenDialog::files()
        .multiple(false)
        .filter(nsh_core::file_dialog::FileFilter::new(
            "Zip archive",
            ["zip"],
        ));
    let picked = nsh_core::prelude::pick_paths(dialog).await?;
    Ok(picked
        .and_then(|paths| paths.into_iter().next())
        .map(|path| path.to_string_lossy().into_owned()))
}

/// Opens the desktop's save dialog for a backup zip.
pub async fn pick_save_path() -> Result<Option<String>, String> {
    let dialog = nsh_core::file_dialog::SaveDialog::new()
        .file_name(default_file_name())
        .filter(nsh_core::file_dialog::FileFilter::new(
            "Zip archive",
            ["zip"],
        ));
    let picked = nsh_core::prelude::pick_save_path(dialog).await?;
    Ok(picked.map(|path| path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    use super::{export_to, import_to};
    use crate::store::{Config, Paths, ensure_defaults};

    fn home(profile_body: &str, theme: &str) -> (tempfile::TempDir, Paths, Config) {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("the first launch creates its files");
        std::fs::write(paths.profiles.join("sub.yaml"), profile_body).expect("a profile body");
        std::fs::write(
            paths.profiles_index(),
            "current: sub\nitems:\n  - uid: sub\n    type: local\n    name: Sub\n    file: sub.yaml\n  \
             - uid: Merge\n    type: merge\n    name: Merge\n    file: Merge.yaml\n  \
             - uid: Script\n    type: script\n    name: Script\n    file: Script.js\n",
        )
        .expect("an index");
        std::fs::write(
            paths.verge(),
            format!("# Clash Verge Config\n\ntheme_mode: \"{theme}\"\n"),
        )
        .expect("a verge file");
        let store = Config::at(paths.clone());
        (tmp, paths, store)
    }

    const SUB: &str = "proxies:\n  - name: one\n    type: ss\n    server: 127.0.0.1\n    port: 8388\n    cipher: aes-128-gcm\n    password: one\nrules:\n  - MATCH,DIRECT\n";

    #[tokio::test]
    async fn export_writes_the_four_required_parts_and_import_replaces_and_renders() {
        let (_one, one_paths, one_store) = home(SUB, "dark");
        std::fs::write(one_paths.profiles.join("extra.txt"), "extra profile").expect("extra file");
        let target = one_paths.home.join("backup.zip");
        export_to(&one_paths, &target).expect("export succeeds");
        assert!(target.is_file());

        let mut zip =
            ZipArchive::new(std::fs::File::open(&target).expect("zip opens")).expect("zip parses");
        let mut names = Vec::new();
        for index in 0..zip.len() {
            names.push(
                zip.by_index(index)
                    .expect("entry")
                    .name()
                    .expect("entry name")
                    .into_owned(),
            );
        }
        assert!(names.contains(&"profiles/".to_string()), "{names:?}");
        assert!(
            names.contains(&"profiles/sub.yaml".to_string()),
            "{names:?}"
        );
        assert!(
            names.contains(&"profiles/extra.txt".to_string()),
            "{names:?}"
        );
        for required in ["verge.yaml", "config.yaml", "profiles.yaml"] {
            assert!(
                names.contains(&required.to_string()),
                "{required}: {names:?}"
            );
        }
        let mut profile_body = String::new();
        zip.by_name("profiles/sub.yaml")
            .expect("profile entry")
            .read_to_string(&mut profile_body)
            .expect("read profile");
        assert_eq!(profile_body, SUB);
        drop(zip);
        drop(one_store);

        let (_two, two_paths, two_store) = home(SUB, "light");
        std::fs::write(two_paths.profiles.join("old.txt"), "old profile").expect("old file");
        import_to(&two_store, &target)
            .await
            .expect("import succeeds");

        assert_eq!(
            std::fs::read_to_string(two_paths.verge()).expect("verge"),
            std::fs::read_to_string(one_paths.verge()).expect("source verge")
        );
        assert_eq!(
            std::fs::read_to_string(two_paths.profiles.join("extra.txt")).expect("imported file"),
            "extra profile"
        );
        assert!(
            !two_paths.profiles.join("old.txt").exists(),
            "old profiles are replaced"
        );
        // The store reloaded the imported files and re-rendered the runtime config.
        assert_eq!(
            two_store.verge_snapshot().theme_mode.as_deref(),
            Some("dark")
        );
        assert!(
            two_paths.runtime_config.is_file(),
            "clash-verge.yaml is rendered"
        );
        let rendered = std::fs::read_to_string(&two_paths.runtime_config).expect("rendered");
        assert!(rendered.contains("MATCH,DIRECT"), "{rendered}");
    }

    fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).expect("zip file");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("start file");
            writer.write_all(bytes).expect("write entry");
        }
        writer.finish().expect("finish zip");
    }

    #[tokio::test]
    async fn import_rejects_invalid_archives_without_touching_the_live_config() {
        let (_tmp, paths, store) = home(SUB, "light");
        let before = (
            std::fs::read_to_string(paths.verge()).expect("verge"),
            std::fs::read_to_string(paths.clash()).expect("clash"),
            std::fs::read_to_string(paths.profiles_index()).expect("profiles"),
            std::fs::read_to_string(paths.profiles.join("sub.yaml")).expect("profile"),
        );
        let valid_cfg: &[u8] = b"mixed-port: 7897\n";
        let valid_verge: &[u8] = b"theme_mode: \"dark\"\n";
        let valid_profiles: &[u8] = b"items: []\n";
        let cases: Vec<(&str, Vec<(&str, &[u8])>, &str)> = vec![
            (
                "missing profiles.yaml",
                vec![
                    ("profiles/", b""),
                    ("verge.yaml", valid_verge),
                    ("config.yaml", valid_cfg),
                ],
                "missing profiles.yaml",
            ),
            (
                "missing profiles dir",
                vec![
                    ("verge.yaml", valid_verge),
                    ("config.yaml", valid_cfg),
                    ("profiles.yaml", valid_profiles),
                ],
                "profiles directory",
            ),
            (
                "path traversal",
                vec![
                    ("profiles/", b""),
                    ("../evil.yaml", valid_cfg),
                    ("verge.yaml", valid_verge),
                    ("config.yaml", valid_cfg),
                    ("profiles.yaml", valid_profiles),
                ],
                "unsafe path",
            ),
            (
                "unexpected entry",
                vec![
                    ("profiles/", b""),
                    ("evil.sh", b"echo"),
                    ("verge.yaml", valid_verge),
                    ("config.yaml", valid_cfg),
                    ("profiles.yaml", valid_profiles),
                ],
                "unexpected entry",
            ),
            (
                "broken YAML",
                vec![
                    ("profiles/", b""),
                    ("verge.yaml", b"{{{"),
                    ("config.yaml", valid_cfg),
                    ("profiles.yaml", valid_profiles),
                ],
                "verge.yaml",
            ),
        ];
        for (label, entries, expected) in cases {
            let zip_path = paths
                .home
                .join(format!("bad-{}.zip", label.replace(' ', "-")));
            write_zip(&zip_path, &entries);
            let error = import_to(&store, &zip_path)
                .await
                .expect_err("invalid archive is refused");
            assert!(error.contains(expected), "{label}: {error}");
            assert_eq!(
                (
                    std::fs::read_to_string(paths.verge()).expect("verge"),
                    std::fs::read_to_string(paths.clash()).expect("clash"),
                    std::fs::read_to_string(paths.profiles_index()).expect("profiles"),
                    std::fs::read_to_string(paths.profiles.join("sub.yaml")).expect("profile"),
                ),
                before,
                "{label}: live files are unchanged"
            );
        }
    }
}
