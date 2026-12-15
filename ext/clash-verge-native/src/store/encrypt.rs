//! AES-GCM field encryption for `verge.yaml` (`src-tauri/src/config/encrypt.rs`).
//!
//! Upstream serializes the three WebDAV fields through these hooks while
//! `with_encryption` is active and keeps the rest of the file readable. The key
//! is upstream's local `<home>/.encryption_key` file (32 random bytes), not a
//! keyring: the Tauri implementation reads `utils/dirs.rs::get_encryption_key`,
//! which is exactly that file.
//!
//! Our YAML I/O is synchronous (`store/io.rs`), so the encryption scope is a
//! thread-local home path rather than upstream's tokio task-local flag: both
//! cover one synchronous read or write, and the scope follows the file's home
//! so tests never touch the real data directory.

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
};

use aes_gcm::{
    Aes256Gcm,
    aead::{Aead as _, KeyInit as _},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const NONCE_LENGTH: usize = 12;
const KEY_LENGTH: usize = 32;
const KEY_FILE: &str = ".encryption_key";

thread_local! {
    static ENCRYPTION_HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Runs `f` with the encryption hooks active for the app home `home`.
pub fn with_encryption<R>(home: &Path, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            ENCRYPTION_HOME.with(|slot| *slot.borrow_mut() = previous);
        }
    }

    let previous = ENCRYPTION_HOME.with(|slot| slot.replace(Some(home.to_path_buf())));
    let _restore = Restore(previous);
    f()
}

fn is_encryption_active() -> bool {
    ENCRYPTION_HOME.with(|slot| slot.borrow().is_some())
}

fn encryption_home() -> Result<PathBuf, String> {
    ENCRYPTION_HOME
        .with(|slot| slot.borrow().clone())
        .ok_or_else(|| "encryption is only available while reading or writing a config file".into())
}

/// Upstream's `get_encryption_key`: reads `<home>/.encryption_key`, creating it
/// with 32 random bytes on first use.
fn get_encryption_key() -> Result<Vec<u8>, String> {
    let key_path = encryption_home()?.join(KEY_FILE);
    if key_path.exists() {
        return fs::read(&key_path)
            .map_err(|error| format!("failed to read encryption key: {error}"));
    }

    let mut key = vec![0u8; KEY_LENGTH];
    fill_random(&mut key)?;
    if let Some(parent) = key_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create encryption key directory: {error}"))?;
    }
    fs::write(&key_path, &key)
        .map_err(|error| format!("failed to save encryption key: {error}"))?;
    Ok(key)
}

#[cfg(not(target_arch = "wasm32"))]
fn fill_random(bytes: &mut [u8]) -> Result<(), String> {
    getrandom::fill(bytes).map_err(|error| format!("failed to generate random bytes: {error}"))
}

#[cfg(target_arch = "wasm32")]
fn fill_random(_bytes: &mut [u8]) -> Result<(), String> {
    Err("encryption is not available on the web target".into())
}

/// Encrypts UTF-8 text as base64(nonce || ciphertext || tag), upstream's format.
pub fn encrypt_data(data: &str) -> Result<String, String> {
    let encryption_key = get_encryption_key()?;
    let cipher = Aes256Gcm::new_from_slice(&encryption_key)
        .map_err(|error| format!("encryption key: {error}"))?;

    let mut nonce = [0u8; NONCE_LENGTH];
    fill_random(&mut nonce)?;

    let ciphertext = cipher
        .encrypt((&nonce).into(), data.as_bytes())
        .map_err(|error| format!("encryption failed: {error}"))?;

    let mut combined = nonce.to_vec();
    combined.extend(ciphertext);
    Ok(STANDARD.encode(combined))
}

/// Decrypts a value written by [`encrypt_data`].
pub fn decrypt_data(encrypted: &str) -> Result<String, String> {
    let encryption_key = get_encryption_key()?;
    let cipher = Aes256Gcm::new_from_slice(&encryption_key)
        .map_err(|error| format!("encryption key: {error}"))?;
    let data = STANDARD
        .decode(encrypted)
        .map_err(|error| format!("invalid encrypted data: {error}"))?;
    if data.len() < NONCE_LENGTH {
        return Err("invalid encrypted data".into());
    }

    let (nonce, ciphertext) = data.split_at(NONCE_LENGTH);
    let nonce: &[u8; NONCE_LENGTH] = nonce
        .try_into()
        .map_err(|_| "invalid encrypted data".to_owned())?;

    let plaintext = cipher
        .decrypt(nonce.into(), ciphertext)
        .map_err(|error| format!("decryption failed: {error}"))?;

    String::from_utf8(plaintext).map_err(|error| error.to_string())
}

/// Encrypts one optional string field the way `serialize_encrypted` does, for
/// callers that edit `verge.yaml` as a YAML mapping instead of an `IVerge`.
pub fn encrypt_optional_string(home: &Path, value: &str) -> Result<String, String> {
    let json = serde_json::to_string(&Some(value))
        .map_err(|error| format!("encryption: {error}"))?;
    with_encryption(home, || encrypt_data(&json))
}

pub fn serialize_encrypted<T, S>(value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    T: Serialize,
    S: Serializer,
{
    if is_encryption_active() {
        let json = serde_json::to_string(value).map_err(serde::ser::Error::custom)?;
        let encrypted = encrypt_data(&json).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(&encrypted)
    } else {
        value.serialize(serializer)
    }
}

pub fn deserialize_encrypted<'a, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: for<'de> Deserialize<'de> + Default,
    D: Deserializer<'a>,
{
    if is_encryption_active() {
        let encrypted_opt: Option<String> = Option::deserialize(deserializer)?;
        match encrypted_opt {
            Some(encrypted) if !encrypted.is_empty() => {
                let decrypted_string = decrypt_data(&encrypted).map_err(serde::de::Error::custom)?;
                serde_json::from_str(&decrypted_string).map_err(serde::de::Error::custom)
            }
            _ => Ok(T::default()),
        }
    } else {
        T::deserialize(deserializer)
    }
}

#[cfg(test)]
mod tests {
    use super::{decrypt_data, encrypt_data, encrypt_optional_string, with_encryption};
    use crate::store::{Paths, io, verge::IVerge};

    #[test]
    fn encryption_round_trips_and_uses_a_fresh_nonce_and_key_file() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let home = tmp.path();

        let first = with_encryption(home, || encrypt_data("hello webdav")).expect("encrypt");
        let second = with_encryption(home, || encrypt_data("hello webdav")).expect("encrypt");
        assert_ne!(first, second, "each value gets its own nonce");
        assert_eq!(
            with_encryption(home, || decrypt_data(&first)).expect("decrypt"),
            "hello webdav"
        );
        assert_eq!(
            with_encryption(home, || decrypt_data(&second)).expect("decrypt"),
            "hello webdav"
        );

        let key = std::fs::read(home.join(".encryption_key")).expect("key file");
        assert_eq!(key.len(), 32);

        // A second home has its own key, so the ciphertext does not decrypt there.
        let other = tempfile::tempdir().expect("another temporary directory");
        assert!(
            with_encryption(other.path(), || decrypt_data(&first)).is_err(),
            "a different home's key cannot decrypt this value"
        );
    }

    #[test]
    fn verge_webdav_fields_are_encrypted_on_disk_and_plain_to_the_shell() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        let mut verge = IVerge::template();
        verge.webdav_url = Some("https://dav.example.com/root".into());
        verge.webdav_username = Some("alice".into());
        verge.webdav_password = Some("s3cret".into());

        io::save_yaml(&paths.verge(), &verge, Some("# Clash Verge Config"))
            .expect("save encrypted verge");
        let raw = std::fs::read_to_string(paths.verge()).expect("verge.yaml");
        assert!(!raw.contains("dav.example.com"), "{raw}");
        assert!(!raw.contains("alice"), "{raw}");
        assert!(!raw.contains("s3cret"), "{raw}");
        assert!(raw.contains("webdav_url:"), "{raw}");

        let loaded: IVerge = io::read_yaml(&paths.verge()).expect("read encrypted verge");
        assert_eq!(
            loaded.webdav_url.as_deref(),
            Some("https://dav.example.com/root")
        );
        assert_eq!(loaded.webdav_username.as_deref(), Some("alice"));
        assert_eq!(loaded.webdav_password.as_deref(), Some("s3cret"));

        // The shell receives plaintext through JSON, as Native.verge() returns it.
        let shown: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&loaded).expect("json"))
                .expect("json object");
        assert_eq!(shown["webdav_url"], "https://dav.example.com/root");

        let encrypted = encrypt_optional_string(tmp.path(), "alice").expect("helper");
        let decrypted: Option<String> =
            with_encryption(tmp.path(), || {
                serde_json::from_str(&decrypt_data(&encrypted).expect("decrypt"))
            })
            .expect("json");
        assert_eq!(decrypted.as_deref(), Some("alice"));
    }
}
