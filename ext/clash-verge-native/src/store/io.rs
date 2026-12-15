//! Reading and replacing the store's YAML files (`docs/p2-runtime.md` §1.2).
//!
//! Writes are atomic, as upstream's `save_yaml_str` (`src-tauri/src/utils/help.rs:143`)
//! does it: the payload goes to a uniquely named temporary file beside the target,
//! which is flushed and renamed over it. A reader — the other app, a crash — sees
//! either the old file or the new one, never half of either.

use std::{
    fs,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Serialize, de::DeserializeOwned};
use serde_yaml_ng::{Mapping, Value};

use super::encrypt;

/// How many temporary names to try before giving up on the directory.
const TEMP_ATTEMPTS: usize = 16;

/// Makes each temporary file's name unique within this process, as upstream's
/// `nanoid` suffix does across processes.
static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

fn file_home(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Reads a YAML file into `T`. The encryption hooks are active with the file's
/// directory as the app home, as upstream's `help::read_yaml` wraps parsing.
pub fn read_yaml<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    encrypt::with_encryption(file_home(path), || {
        serde_yaml_ng::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    })
}

/// Reads a YAML file as a mapping, with `<<` merge keys applied (`apply_merge`),
/// which is what upstream's `read_mapping` hands to the renderer.
pub fn read_mapping(path: &Path) -> Result<Mapping, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut value: Value =
        serde_yaml_ng::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    value
        .apply_merge()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    match value {
        Value::Mapping(mapping) => Ok(mapping),
        _ => Err(format!("{}: not a YAML mapping", path.display())),
    }
}

/// Replaces a YAML file with `data`, under a first-line comment. Serialization
/// runs inside the encryption scope for `path`'s home, as upstream's
/// `help::save_yaml` does.
pub fn save_yaml<T: Serialize>(path: &Path, data: &T, header: Option<&str>) -> Result<(), String> {
    let yaml = encrypt::with_encryption(file_home(path), || {
        serde_yaml_ng::to_string(data).map_err(|error| format!("{}: {error}", path.display()))
    })?;
    save_yaml_str(path, &yaml, header)
}

/// Replaces a YAML file with text that is already serialized.
pub fn save_yaml_str(path: &Path, yaml: &str, header: Option<&str>) -> Result<(), String> {
    let mut payload = String::with_capacity(yaml.len() + header.map_or(0, |h| h.len() + 2));
    if let Some(header) = header {
        payload.push_str(header);
        payload.push_str("\n\n");
    }
    payload.push_str(yaml);
    save_bytes(path, payload.as_bytes())
}

/// Replaces a file with the exact bytes given, keeping its permissions.
pub fn save_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let (temporary, file) = create_temporary(path)?;
    match write_and_replace(&temporary, file, path, bytes) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

fn create_temporary(path: &Path) -> Result<(PathBuf, fs::File), String> {
    for _ in 0..TEMP_ATTEMPTS {
        let serial = TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("tmp-{}-{serial}", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{}: {error}", temporary.display())),
        }
    }
    Err(format!("{}: no free temporary name", path.display()))
}

fn write_and_replace(
    temporary: &Path,
    mut file: fs::File,
    path: &Path,
    payload: &[u8],
) -> Result<(), String> {
    file.write_all(payload)
        .and_then(|()| file.flush())
        .map_err(|error| format!("{}: {error}", temporary.display()))?;
    drop(file);

    // The replacement keeps the permissions of the file it replaces.
    if let Ok(metadata) = fs::symlink_metadata(path)
        && metadata.file_type().is_file()
    {
        fs::set_permissions(temporary, metadata.permissions())
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    fs::rename(temporary, path).map_err(|error| format!("{}: {error}", path.display()))
}
