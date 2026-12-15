//! Checking for a newer release, downloading it and replacing the installed
//! app (`docs/p5-packaging.md` §3.3, §3.4).
//!
//! The manifest URL, release page template, app id and Ed25519 public key come
//! from `nsh.json` (`update.manifest`, `update.releasePage`, `id`,
//! `update.publicKey`, optionally `update.publicKeys` for key rotation), with
//! `NSH_UPDATE_URL` overriding the manifest at run time for local verification.
//! The manifest's detached signature (`<manifest>.sig`) is checked with the
//! static key before any version or asset is trusted, and downloads are checked
//! against the manifest's SHA-256. No private key is ever read or stored here.

use nsh_core::prelude::JsObject;

/// A newer release found by `checkUpdate()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, JsObject)]
pub struct UpdateInfo {
    /// The version this build runs (`nsh.json`'s `version`).
    pub current: String,
    /// The newer version the manifest offers.
    pub latest: String,
    /// Release notes from the manifest; empty when it has none.
    pub notes: String,
    /// The release page URL for `latest`.
    pub url: String,
    /// The signed manifest asset for this installation's format.
    pub download_url: String,
    /// The asset's SHA-256, lowercase hex.
    pub sha256: String,
    /// The detected installation format: `directory`, `appimage`, `deb`, or
    /// `unsupported` when this build is not an installed copy.
    pub kind: String,
    /// Whether the signed manifest offers an asset this build can install.
    pub can_install: bool,
}

/// Download progress posted to TSX as bytes arrive.
#[derive(Debug, Clone, Default, JsObject)]
pub struct DownloadProgress {
    /// Bytes received so far.
    pub received: f64,
    /// All of them, when the server reported a Content-Length.
    pub total: Option<f64>,
}

/// A verified update file in the temporary directory, waiting for `installUpdate`.
#[derive(Debug, Clone, Default, PartialEq, Eq, JsObject)]
pub struct DownloadedUpdate {
    /// Absolute path of the downloaded file.
    pub path: String,
    /// The verified SHA-256, lowercase hex.
    pub sha256: String,
    /// The file's size in bytes.
    pub size: u64,
}

/// The outcome of replacing the installed app.
#[derive(Debug, Clone, Default, PartialEq, Eq, JsObject)]
pub struct InstallResult {
    /// Which installation form was replaced.
    pub kind: String,
    /// Whether the app must be restarted to run the new version.
    pub restart_required: bool,
}

#[cfg(not(target_arch = "wasm32"))]
mod installer;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::{
        collections::BTreeMap,
        io::Write as _,
        path::{Path, PathBuf},
        sync::{
            Arc, Mutex,
            atomic::{AtomicU64, Ordering},
        },
        time::Duration,
    };

    use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
    use ed25519_dalek::{Signature, VerifyingKey};
    use nsh_core::prelude::Callback;
    use serde::Deserialize;
    use sha2::{Digest as _, Sha256};
    use url::Url;

    use super::installer::{self, InstallKind, RestartPlan};
    use super::{DownloadProgress, DownloadedUpdate, InstallResult, UpdateInfo};

    const NSH_JSON: &str = include_str!("../../../nsh.json");
    const DEFAULT_MANIFEST: &str =
        "https://github.com/gaojunran/clash-verge-nsh/releases/latest/download/latest.json";
    const DEFAULT_RELEASE_PAGE: &str =
        "https://github.com/gaojunran/clash-verge-nsh/releases/tag/v{version}";
    const DEFAULT_APP_ID: &str = "io.github.clash-verge-rev.clash-verge-nsh";
    /// The same framing `nsh update-manifest` signs (`nsh-updater`'s `CONTEXT`).
    const SIGNATURE_CONTEXT: &[u8] = b"nsh-updater-manifest\0";
    const TIMEOUT: Duration = Duration::from_secs(15);
    const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
    const MAX_MANIFEST_BYTES: usize = 256 * 1024;
    const MAX_SIGNATURE_BYTES: usize = 8 * 1024;
    const TEMP_PREFIX: &str = "clash-verge-nsh-update-";

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    static RESTART_PLAN: Mutex<Option<RestartPlan>> = Mutex::new(None);

    #[derive(Debug, Deserialize)]
    struct ManifestAsset {
        url: String,
        sha256: String,
    }

    #[derive(Debug, Deserialize)]
    struct Manifest {
        #[serde(default)]
        id: Option<String>,
        version: String,
        #[serde(default)]
        notes: Option<String>,
        /// `nsh update-manifest`'s per-platform assets (`linux-x86_64` is the
        /// tar.gz directory install).
        #[serde(default)]
        platforms: BTreeMap<String, ManifestAsset>,
        /// Extra signed assets for the other Linux formats (`appimage`, `deb`).
        #[serde(default)]
        assets: BTreeMap<String, ManifestAsset>,
    }

    struct Settings {
        current: String,
        id: String,
        manifest: String,
        release_page: String,
        public_keys: Vec<String>,
    }

    fn settings() -> Settings {
        let parsed: serde_json::Value = serde_json::from_str(NSH_JSON).unwrap_or_default();
        let update = parsed.get("update");
        let from_json = |key: &str| {
            update
                .and_then(|value| value.get(key))
                .and_then(|value| value.as_str())
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
        };
        let manifest = std::env::var("NSH_UPDATE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| from_json("manifest"))
            .unwrap_or_else(|| DEFAULT_MANIFEST.to_owned());
        let release_page =
            from_json("releasePage").unwrap_or_else(|| DEFAULT_RELEASE_PAGE.to_owned());
        let current = parsed
            .get("version")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
        let id = parsed
            .get("id")
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| DEFAULT_APP_ID.to_owned());
        let mut public_keys: Vec<String> = from_json("publicKey").into_iter().collect();
        if let Some(extra) = update
            .and_then(|value| value.get("publicKeys"))
            .and_then(|value| value.as_array())
        {
            public_keys.extend(
                extra
                    .iter()
                    .filter_map(|value| value.as_str())
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned),
            );
        }
        Settings {
            current,
            id,
            manifest,
            release_page,
            public_keys,
        }
    }

    pub async fn check() -> Result<Option<UpdateInfo>, String> {
        let settings = settings();
        if settings.public_keys.is_empty() {
            return Err("update configuration: nsh.json update.publicKey is not set".into());
        }
        let kind = installer::detect_target(&settings.id)
            .ok()
            .map(|target| target.kind);
        check_at(
            &settings.current,
            &settings.manifest,
            &settings.release_page,
            &settings.public_keys,
            &settings.id,
            kind,
        )
        .await
    }

    async fn check_at(
        current: &str,
        manifest_url: &str,
        release_page_template: &str,
        public_keys: &[String],
        expected_id: &str,
        kind: Option<InstallKind>,
    ) -> Result<Option<UpdateInfo>, String> {
        validate_url(manifest_url)?;
        let client = nsh_core::element::blocking(client)
            .await
            .map_err(|error| format!("update: client task failed: {error}"))??;
        let body = fetch_limited(
            &client,
            manifest_url,
            MAX_MANIFEST_BYTES,
            TIMEOUT,
            "update manifest",
        )
        .await?;
        let signature_url = signature_url(manifest_url)?;
        let signature = fetch_limited(
            &client,
            &signature_url,
            MAX_SIGNATURE_BYTES,
            TIMEOUT,
            "manifest signature",
        )
        .await?;
        verify_signature(public_keys, &body, &signature)?;
        let manifest: Manifest = serde_json::from_slice(&body)
            .map_err(|error| format!("{manifest_url}: invalid update manifest: {error}"))?;
        match manifest.id.as_deref() {
            Some(id) if id == expected_id => {}
            Some(id) => {
                return Err(format!(
                    "{manifest_url}: update manifest is for {id}, expected {expected_id}"
                ));
            }
            None => {
                return Err(format!("{manifest_url}: update manifest has no app id"));
            }
        }
        let latest = manifest
            .version
            .trim()
            .strip_prefix('v')
            .unwrap_or(manifest.version.trim());
        let latest_version = semver::Version::parse(latest)
            .map_err(|error| format!("{manifest_url}: invalid version {latest:?}: {error}"))?;
        let current_version =
            semver::Version::parse(current.trim().strip_prefix('v').unwrap_or(current.trim()))
                .map_err(|error| format!("invalid current version {current:?}: {error}"))?;
        if latest_version <= current_version {
            return Ok(None);
        }
        let selected = match kind {
            Some(kind) => select_asset(&manifest, manifest_url, kind)?,
            None => None,
        };
        let (download_url, sha256) = selected.unwrap_or_default();
        Ok(Some(UpdateInfo {
            current: current.to_owned(),
            latest: latest.to_owned(),
            notes: manifest.notes.unwrap_or_default(),
            url: release_page_template.replace("{version}", latest),
            can_install: !download_url.is_empty(),
            download_url,
            sha256,
            kind: kind
                .map(InstallKind::as_str)
                .unwrap_or("unsupported")
                .to_owned(),
        }))
    }

    fn select_asset(
        manifest: &Manifest,
        manifest_url: &str,
        kind: InstallKind,
    ) -> Result<Option<(String, String)>, String> {
        let keys = platform_keys_for(std::env::consts::OS, std::env::consts::ARCH);
        select_asset_for_keys(manifest, manifest_url, kind, &keys)
    }

    fn select_asset_for_keys(
        manifest: &Manifest,
        manifest_url: &str,
        kind: InstallKind,
        platform_keys: &[String],
    ) -> Result<Option<(String, String)>, String> {
        let all = || manifest.platforms.values().chain(manifest.assets.values());
        let chosen = match kind {
            InstallKind::Directory => platform_keys
                .iter()
                .find_map(|key| manifest.platforms.get(key)),
            InstallKind::AppImage => find_by_extension(all(), ".appimage"),
            InstallKind::Deb => find_by_extension(all(), ".deb"),
        };
        let Some(asset) = chosen else {
            return Ok(None);
        };
        let url = resolve_url(manifest_url, &asset.url)?;
        let sha256 = normalize_sha256(&asset.sha256)
            .map_err(|error| format!("{manifest_url}: invalid asset sha256: {error}"))?;
        Ok(Some((url, sha256)))
    }

    fn find_by_extension<'a>(
        assets: impl Iterator<Item = &'a ManifestAsset>,
        extension: &str,
    ) -> Option<&'a ManifestAsset> {
        assets
            .into_iter()
            .find(|asset| asset_url_path(&asset.url).ends_with(extension))
    }

    fn asset_url_path(value: &str) -> String {
        value
            .split(['?', '#'])
            .next()
            .unwrap_or(value)
            .to_ascii_lowercase()
    }

    fn resolve_url(manifest_url: &str, asset_url: &str) -> Result<String, String> {
        let base = Url::parse(manifest_url)
            .map_err(|error| format!("invalid update URL {manifest_url:?}: {error}"))?;
        let joined = base
            .join(asset_url.trim())
            .map_err(|error| format!("invalid update asset URL {asset_url:?}: {error}"))?;
        let text = joined.to_string();
        validate_url(&text)?;
        Ok(text)
    }

    /// The manifest `platforms` key for a target: macOS uses `darwin-<arch>`
    /// (`darwin-arm64`, `darwin-x86_64`) and Windows uses `windows-x86_64`,
    /// matching `scripts/update-manifest.mjs`.
    fn platform_key_for(os: &str, arch: &str) -> String {
        match (os, arch) {
            ("macos", "aarch64") => "darwin-arm64".to_owned(),
            ("macos", "x86_64") => "darwin-x86_64".to_owned(),
            _ => format!("{os}-{arch}"),
        }
    }

    /// Canonical key first, then the old `macos-aarch64` spelling NSH's
    /// `updater::platform()` uses, for manifests generated by older tools.
    fn platform_keys_for(os: &str, arch: &str) -> Vec<String> {
        let canonical = platform_key_for(os, arch);
        let legacy = format!("{os}-{arch}");
        if canonical == legacy {
            vec![canonical]
        } else {
            vec![canonical, legacy]
        }
    }

    fn signature_url(manifest_url: &str) -> Result<String, String> {
        let mut url = Url::parse(manifest_url)
            .map_err(|error| format!("invalid update URL {manifest_url:?}: {error}"))?;
        let path = format!("{}.sig", url.path());
        url.set_path(&path);
        Ok(url.to_string())
    }

    fn verify_signature(
        public_keys: &[String],
        manifest: &[u8],
        signature: &[u8],
    ) -> Result<(), String> {
        let bad =
            || "update manifest: the signature does not match the app's public key".to_owned();
        let text = std::str::from_utf8(signature).map_err(|_| bad())?;
        let bytes = B64.decode(text.trim()).map_err(|_| bad())?;
        let signature = Signature::from_slice(&bytes).map_err(|_| bad())?;
        let mut framed = Vec::with_capacity(SIGNATURE_CONTEXT.len() + manifest.len());
        framed.extend_from_slice(SIGNATURE_CONTEXT);
        framed.extend_from_slice(manifest);
        for key in public_keys {
            let bytes = B64
                .decode(key.trim())
                .ok()
                .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
                .ok_or_else(|| {
                    "update configuration: publicKey must be 32 base64 bytes".to_owned()
                })?;
            let key = VerifyingKey::from_bytes(&bytes)
                .map_err(|error| format!("update configuration: publicKey: {error}"))?;
            if key.verify_strict(&framed, &signature).is_ok() {
                log::info!("update: manifest signature verified");
                return Ok(());
            }
        }
        Err(bad())
    }

    async fn fetch_limited(
        client: &reqwest::Client,
        url: &str,
        limit: usize,
        timeout: Duration,
        what: &str,
    ) -> Result<Vec<u8>, String> {
        let response = client
            .get(url)
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| format!("{url}: {error}"))?;
        if !response.status().is_success() {
            return Err(format!("{url}: HTTP {}", response.status().as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > limit as u64)
        {
            return Err(format!("{url}: {what} is too large"));
        }
        let body = response
            .bytes()
            .await
            .map_err(|error| format!("{url}: {error}"))?;
        if body.len() > limit {
            return Err(format!("{url}: {what} is too large"));
        }
        Ok(body.to_vec())
    }

    pub async fn download(
        url: &str,
        sha256: &str,
        on_progress: Option<Callback<DownloadProgress>>,
    ) -> Result<DownloadedUpdate, String> {
        validate_url(url)?;
        let expected = normalize_sha256(sha256)
            .map_err(|error| format!("update download: invalid sha256: {error}"))?;
        let directory = create_temp_dir()?;
        let destination = directory.join(artifact_name(url)?);
        let mut report = |received: u64, total: Option<u64>| {
            if let Some(callback) = &on_progress {
                callback.post(DownloadProgress {
                    received: received as f64,
                    total: total.map(|total| total as f64),
                });
            }
        };
        match download_to(url, &expected, &destination, &mut report).await {
            Ok(size) => Ok(DownloadedUpdate {
                path: destination.to_string_lossy().into_owned(),
                sha256: expected,
                size,
            }),
            Err(error) => {
                let _ = std::fs::remove_dir_all(&directory);
                Err(error)
            }
        }
    }

    async fn download_to<F: FnMut(u64, Option<u64>)>(
        url: &str,
        expected: &str,
        destination: &Path,
        on_progress: &mut F,
    ) -> Result<u64, String> {
        let response = client()?
            .get(url)
            .timeout(DOWNLOAD_TIMEOUT)
            .send()
            .await
            .map_err(|error| format!("{url}: {error}"))?;
        if !response.status().is_success() {
            return Err(format!("{url}: HTTP {}", response.status().as_u16()));
        }
        let total = response.content_length();
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)
            .map_err(|error| format!("{}: {error}", destination.display()))?;
        let result = async {
            let mut hasher = Sha256::new();
            let mut received = 0u64;
            let mut response = response;
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| format!("{url}: {error}"))?
            {
                file.write_all(&chunk)
                    .map_err(|error| format!("{}: {error}", destination.display()))?;
                hasher.update(&chunk);
                received += chunk.len() as u64;
                on_progress(received, total);
            }
            file.flush()
                .map_err(|error| format!("{}: {error}", destination.display()))?;
            file.sync_all()
                .map_err(|error| format!("{}: {error}", destination.display()))?;
            let actual = hex(&hasher.finalize());
            if actual != expected {
                return Err(format!(
                    "update download: SHA-256 mismatch for {url}: expected {expected}, got {actual}"
                ));
            }
            log::info!("update: downloaded {url} ({received} bytes), sha256 verified {expected}");
            Ok(received)
        }
        .await;
        drop(file);
        if result.is_err() {
            let _ = std::fs::remove_file(destination);
        }
        result
    }

    pub async fn install(path: &str) -> Result<InstallResult, String> {
        let settings = settings();
        let target = installer::detect_target(&settings.id)?;
        let downloaded = PathBuf::from(path);
        if !downloaded.is_file() {
            return Err(format!(
                "update install: downloaded file {} is missing",
                downloaded.display()
            ));
        }
        let plan = {
            let target = target.clone();
            let downloaded = downloaded.clone();
            nsh_core::element::blocking(move || installer::install_downloaded(&target, &downloaded))
                .await
                .map_err(|error| format!("update install task failed: {error}"))?
        };
        cleanup_download(&downloaded);
        let plan = plan?;
        log::info!(
            "update: installed {} update from {}",
            target.kind.as_str(),
            downloaded.display()
        );
        *RESTART_PLAN.lock().unwrap_or_else(|e| e.into_inner()) = Some(plan);
        Ok(InstallResult {
            kind: target.kind.as_str().to_owned(),
            restart_required: true,
        })
    }

    pub fn restart() -> Result<(), String> {
        let plan = RESTART_PLAN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| "update: no update has been installed".to_owned())?;
        match plan {
            RestartPlan::Standard => {
                nsh_core::element::desktop::restart();
                Ok(())
            }
            RestartPlan::AppImage(path) => {
                // The running process's executable is inside the old AppImage
                // mount, which disappears when it exits; start the replaced
                // AppImage itself once this process is gone.
                installer::spawn_relaunch(&path)?;
                nsh_core::element::desktop::quit();
                Ok(())
            }
        }
    }

    fn cleanup_download(path: &Path) {
        let _ = std::fs::remove_file(path);
        if let Some(parent) = path.parent()
            && parent
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(TEMP_PREFIX))
        {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    fn create_temp_dir() -> Result<PathBuf, String> {
        let base = std::env::temp_dir();
        for _ in 0..16 {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let directory = base.join(format!("{TEMP_PREFIX}{}-{seq}", std::process::id()));
            match std::fs::create_dir(&directory) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt as _;
                        let _ = std::fs::set_permissions(
                            &directory,
                            std::fs::Permissions::from_mode(0o700),
                        );
                    }
                    return Ok(directory);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("update download: {}: {error}", directory.display()));
                }
            }
        }
        Err("update download: no free temporary directory".into())
    }

    fn artifact_name(url: &str) -> Result<String, String> {
        let parsed =
            Url::parse(url).map_err(|error| format!("invalid update URL {url:?}: {error}"))?;
        let name = parsed
            .path_segments()
            .and_then(|segments| segments.filter(|part| !part.is_empty()).next_back())
            .filter(|name| *name != "." && *name != "..")
            .unwrap_or("update");
        Ok(name.to_owned())
    }

    fn normalize_sha256(value: &str) -> Result<String, String> {
        let text = value.trim().to_ascii_lowercase();
        if text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(text)
        } else {
            Err(format!("expected 64 hex characters, got {value:?}"))
        }
    }

    fn hex(bytes: &[u8]) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            out.push(DIGITS[(byte >> 4) as usize] as char);
            out.push(DIGITS[(byte & 0x0f) as usize] as char);
        }
        out
    }

    fn validate_url(url: &str) -> Result<(), String> {
        let parsed =
            Url::parse(url).map_err(|error| format!("invalid update URL {url:?}: {error}"))?;
        match parsed.scheme() {
            "https" => Ok(()),
            "http" if is_loopback(&parsed) => Ok(()),
            "http" => Err(format!(
                "update URL {url:?} must use HTTPS (plain HTTP is only allowed on loopback)"
            )),
            scheme => Err(format!(
                "update URL {url:?} has unsupported scheme {scheme}"
            )),
        }
    }

    fn is_loopback(url: &Url) -> bool {
        match url.host_str() {
            Some("localhost") | Some("127.0.0.1") | Some("[::1]") | Some("::1") => true,
            _ => false,
        }
    }

    /// The static `webpki-roots` trust store, never the system CA bundle, so
    /// update checks and downloads work in minimal chroots and on machines
    /// without `ca-certificates`.
    fn client() -> Result<reqwest::Client, String> {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| format!("update: TLS configuration: {error}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .no_proxy()
            .connect_timeout(Duration::from_secs(8))
            .timeout(TIMEOUT)
            .user_agent(concat!("clash-verge-nsh/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| format!("update: cannot build HTTPS client: {error}"))
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Arc;

        use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
        use ed25519_dalek::{Signer as _, SigningKey};
        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::TcpListener,
        };

        use super::{
            Manifest, SIGNATURE_CONTEXT, check_at, download_to, normalize_sha256, platform_key_for,
            platform_keys_for, select_asset, select_asset_for_keys, validate_url,
            verify_signature,
        };
        use crate::update::installer::{InstallKind, InstallTarget, install_downloaded};

        const SEED: [u8; 32] = [7u8; 32];

        fn signing_key() -> SigningKey {
            SigningKey::from_bytes(&SEED)
        }

        fn public_key() -> String {
            B64.encode(signing_key().verifying_key().to_bytes())
        }

        fn sign(manifest: &[u8]) -> String {
            let mut framed = SIGNATURE_CONTEXT.to_vec();
            framed.extend_from_slice(manifest);
            B64.encode(signing_key().sign(&framed).to_bytes())
        }

        enum Route {
            Full(Vec<u8>),
            /// Announces the full length but sends only this prefix, then closes.
            Truncated(Vec<u8>, usize),
        }

        struct Server {
            base: String,
            task: tokio::task::JoinHandle<()>,
        }

        impl Server {
            async fn start(routes: Vec<(String, Route)>) -> Server {
                let listener = TcpListener::bind("127.0.0.1:0").await.expect("a listener");
                let address = listener.local_addr().expect("an address");
                let routes = Arc::new(routes);
                let task = tokio::spawn(async move {
                    loop {
                        let Ok((mut stream, _)) = listener.accept().await else {
                            break;
                        };
                        let routes = routes.clone();
                        tokio::spawn(async move {
                            let mut buffer = [0u8; 8192];
                            let read = stream.read(&mut buffer).await.unwrap_or(0);
                            let request = String::from_utf8_lossy(&buffer[..read]);
                            let path = request
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("/")
                                .to_owned();
                            let response = routes
                                .iter()
                                .find(|(route, _)| *route == path)
                                .map(|(_, route)| route);
                            match response {
                                Some(Route::Full(body)) => {
                                    let head = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                        body.len()
                                    );
                                    let _ = stream.write_all(head.as_bytes()).await;
                                    let _ = stream.write_all(body).await;
                                }
                                Some(Route::Truncated(body, declared)) => {
                                    let head = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
                                    );
                                    let _ = stream.write_all(head.as_bytes()).await;
                                    let _ = stream.write_all(body).await;
                                }
                                None => {
                                    let _ = stream
                                        .write_all(
                                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                        )
                                        .await;
                                }
                            }
                            let _ = stream.shutdown().await;
                        });
                    }
                });
                Server {
                    base: format!("http://{address}"),
                    task,
                }
            }

            fn url(&self, path: &str) -> String {
                format!("{}{path}", self.base)
            }
        }

        impl Drop for Server {
            fn drop(&mut self) {
                self.task.abort();
            }
        }

        fn sha256_hex(bytes: &[u8]) -> String {
            use sha2::{Digest as _, Sha256};
            let digest = Sha256::digest(bytes);
            digest.iter().map(|byte| format!("{byte:02x}")).collect()
        }

        fn manifest_with_assets(base: &str, version: &str) -> String {
            format!(
                r#"{{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"{version}","notes":"Faster startup","platforms":{{"linux-x86_64":{{"url":"{base}/Clash-Verge-{version}-linux-x86_64.tar.gz","sha256":"{}"}}}},"assets":{{"appimage":{{"url":"{base}/Clash-Verge-{version}-x86_64.AppImage","sha256":"{}"}},"deb":{{"url":"{base}/clash-verge_{version}_amd64.deb","sha256":"{}"}}}}}}"#,
                "1".repeat(64),
                "2".repeat(64),
                "3".repeat(64),
            )
        }

        #[tokio::test]
        async fn a_signed_manifest_returns_the_asset_for_the_install_kind() {
            let base = "http://127.0.0.1:9";
            let manifest = manifest_with_assets(base, "0.2.0");
            let server = Server::start(vec![
                (
                    "/latest.json".into(),
                    Route::Full(manifest.clone().into_bytes()),
                ),
                (
                    "/latest.json.sig".into(),
                    Route::Full(sign(manifest.as_bytes()).into_bytes()),
                ),
            ])
            .await;
            for (kind, expected_sha, expected_suffix) in [
                (InstallKind::Directory, "1".repeat(64), ".tar.gz"),
                (InstallKind::AppImage, "2".repeat(64), ".AppImage"),
                (InstallKind::Deb, "3".repeat(64), ".deb"),
            ] {
                let found = check_at(
                    "0.1.0",
                    &server.url("/latest.json"),
                    "https://example.com/releases/tag/v{version}",
                    &[public_key()],
                    "io.github.clash-verge-rev.clash-verge-nsh",
                    Some(kind),
                )
                .await
                .expect("the check succeeds")
                .expect("an update");
                assert_eq!(found.current, "0.1.0");
                assert_eq!(found.latest, "0.2.0");
                assert_eq!(found.notes, "Faster startup");
                assert_eq!(found.url, "https://example.com/releases/tag/v0.2.0");
                assert!(found.can_install);
                assert_eq!(found.kind, kind.as_str());
                assert_eq!(found.sha256, expected_sha);
                assert!(
                    found.download_url.ends_with(expected_suffix),
                    "{}",
                    found.download_url
                );
            }
        }

        // Exact output of `node scripts/update-manifest.mjs` signed with the
        // test-only seed [7u8; 32]; `check_at` must accept its bytes and framing.
        const SCRIPT_MANIFEST: &str = r#"{
  "id": "io.github.clash-verge-rev.clash-verge-nsh",
  "version": "0.2.0",
  "notes": "Faster startup\n",
  "platforms": {
    "linux-x86_64": {
      "url": "http://127.0.0.1:9/Clash-Verge-0.2.0-linux-x86_64.tar.gz",
      "sha256": "9fe1f6c4339f7cbf166e9983983f7c2b5648aa0d5978eb0dab537578c5b15f30",
      "size": 20
    }
  },
  "assets": {
    "appimage": {
      "url": "http://127.0.0.1:9/Clash-Verge-0.2.0-x86_64.AppImage",
      "sha256": "cb399094b57ce6d6768d9d9d2a1aee8acb2995b5d34800432653efac6c4f6f18",
      "size": 22
    },
    "deb": {
      "url": "http://127.0.0.1:9/clash-verge_0.2.0_amd64.deb",
      "sha256": "68b1d4509d851a5af3c618684e2b0b56db5753ff360f9733381e755db6dd4822",
      "size": 17
    }
  }
}
"#;
        const SCRIPT_SIGNATURE: &str =
            "9kGow3sDmPbewUmCX3gXUk+E2gasZrBK0EeUKKTq39ReeDjf0EqqJF4dL+pVb7dzqfSseo2m3xR9sIw31OJ2AA==";

        #[tokio::test]
        async fn the_manifest_generated_by_update_manifest_script_is_accepted() {
            assert_eq!(
                public_key(),
                "6kpsY+KcUgq+9VB7Ey7F+ZVHdq6+vnuSQh7qaRRG0iw="
            );
            let server = Server::start(vec![
                (
                    "/latest.json".into(),
                    Route::Full(SCRIPT_MANIFEST.as_bytes().to_vec()),
                ),
                (
                    "/latest.json.sig".into(),
                    Route::Full(SCRIPT_SIGNATURE.as_bytes().to_vec()),
                ),
            ])
            .await;
            for (kind, suffix, sha) in [
                (
                    InstallKind::Directory,
                    ".tar.gz",
                    "9fe1f6c4339f7cbf166e9983983f7c2b5648aa0d5978eb0dab537578c5b15f30",
                ),
                (
                    InstallKind::AppImage,
                    ".AppImage",
                    "cb399094b57ce6d6768d9d9d2a1aee8acb2995b5d34800432653efac6c4f6f18",
                ),
                (
                    InstallKind::Deb,
                    ".deb",
                    "68b1d4509d851a5af3c618684e2b0b56db5753ff360f9733381e755db6dd4822",
                ),
            ] {
                let found = check_at(
                    "0.1.0",
                    &server.url("/latest.json"),
                    "https://example.com/releases/tag/v{version}",
                    &[public_key()],
                    "io.github.clash-verge-rev.clash-verge-nsh",
                    Some(kind),
                )
                .await
                .expect("the script manifest is accepted")
                .expect("an update");
                assert_eq!(found.latest, "0.2.0");
                assert_eq!(found.notes, "Faster startup\n");
                assert!(found.can_install);
                assert_eq!(found.kind, kind.as_str());
                assert_eq!(found.sha256, sha);
                assert!(found.download_url.ends_with(suffix), "{}", found.download_url);
            }
        }

        #[tokio::test]
        async fn a_bad_signature_or_missing_signature_is_rejected() {
            let manifest = manifest_with_assets("http://127.0.0.1:9", "0.2.0");
            let server = Server::start(vec![
                (
                    "/latest.json".into(),
                    Route::Full(manifest.clone().into_bytes()),
                ),
                ("/latest.json.sig".into(), Route::Full(b"AAAA".to_vec())),
            ])
            .await;
            let error = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect_err("a bad signature is an error");
            assert!(error.contains("signature does not match"), "{error}");

            let wrong_key = B64.encode([9u8; 32]);
            let server = Server::start(vec![
                (
                    "/latest.json".into(),
                    Route::Full(manifest.clone().into_bytes()),
                ),
                (
                    "/latest.json.sig".into(),
                    Route::Full(sign(manifest.as_bytes()).into_bytes()),
                ),
            ])
            .await;
            let error = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/v{version}",
                &[wrong_key],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect_err("a signature from another key is an error");
            assert!(error.contains("signature does not match"), "{error}");

            let server = Server::start(vec![(
                "/latest.json".into(),
                Route::Full(manifest.into_bytes()),
            )])
            .await;
            let error = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect_err("a missing signature is an error");
            assert!(error.contains("HTTP 404"), "{error}");
        }

        #[test]
        fn nsh_json_carries_a_valid_update_public_key() {
            let settings = super::settings();
            assert_eq!(settings.id, "io.github.clash-verge-rev.clash-verge-nsh");
            assert!(!settings.public_keys.is_empty(), "update.publicKey is set");
            let bytes = B64
                .decode(settings.public_keys[0].trim())
                .expect("publicKey is base64");
            assert_eq!(bytes.len(), 32, "publicKey is a 32-byte Ed25519 key");
        }

        #[test]
        fn verify_accepts_any_configured_rotation_key() {
            let manifest = b"{\"version\":\"0.2.0\"}";
            let signature = sign(manifest);
            assert!(verify_signature(&[public_key()], manifest, signature.as_bytes()).is_ok());
            assert!(
                verify_signature(
                    &[
                        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
                        public_key()
                    ],
                    manifest,
                    signature.as_bytes()
                )
                .is_ok()
            );
        }

        #[tokio::test]
        async fn an_unsigned_or_tampered_manifest_is_rejected() {
            let manifest = manifest_with_assets("http://127.0.0.1:9", "0.2.0");
            let signature = sign(manifest.as_bytes());
            let mut tampered = manifest.into_bytes();
            let position = tampered.len() / 2;
            tampered[position] = b'x';
            let error = verify_signature(&[public_key()], &tampered, signature.as_bytes())
                .expect_err("tampering breaks the signature");
            assert!(error.contains("signature does not match"), "{error}");
        }

        #[tokio::test]
        async fn the_same_or_older_version_is_up_to_date() {
            for version in ["0.1.0", "0.0.9"] {
                let manifest = format!(
                    r#"{{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"{version}","platforms":{{}}}}"#
                );
                let server = Server::start(vec![
                    (
                        "/latest.json".into(),
                        Route::Full(manifest.clone().into_bytes()),
                    ),
                    (
                        "/latest.json.sig".into(),
                        Route::Full(sign(manifest.as_bytes()).into_bytes()),
                    ),
                ])
                .await;
                assert!(
                    check_at(
                        "0.1.0",
                        &server.url("/latest.json"),
                        "https://example.com/v{version}",
                        &[public_key()],
                        "io.github.clash-verge-rev.clash-verge-nsh",
                        Some(InstallKind::Directory),
                    )
                    .await
                    .expect("the check succeeds")
                    .is_none(),
                    "version {version} was offered"
                );
            }
        }

        #[tokio::test]
        async fn a_server_error_and_bad_manifest_are_reported_as_errors() {
            let server = Server::start(vec![(
                "/latest.json".into(),
                Route::Truncated(b"oops".to_vec(), 100),
            )])
            .await;
            let error = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect_err("a truncated manifest is an error");
            assert!(!error.is_empty(), "{error}");

            let server = Server::start(vec![
                ("/latest.json".into(), Route::Full(b"not json".to_vec())),
                (
                    "/latest.json.sig".into(),
                    Route::Full(sign(b"not json").into_bytes()),
                ),
            ])
            .await;
            let error = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect_err("invalid JSON is an error");
            assert!(error.contains("invalid update manifest"), "{error}");
        }

        #[tokio::test]
        async fn a_refused_connection_is_an_error() {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
            let address = listener.local_addr().expect("an address");
            drop(listener);
            let url = format!("http://{address}/latest.json");
            let error = check_at(
                "0.1.0",
                &url,
                "https://example.com/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect_err("a refused connection is an error");
            assert!(!error.is_empty());
        }

        #[test]
        fn plain_http_is_only_allowed_on_loopback() {
            assert!(
                validate_url("https://github.com/owner/repo/releases/latest/download/latest.json")
                    .is_ok()
            );
            assert!(validate_url("http://127.0.0.1:8080/latest.json").is_ok());
            assert!(validate_url("http://localhost/latest.json").is_ok());
            assert!(validate_url("http://example.com/latest.json").is_err());
            assert!(validate_url("file:///tmp/latest.json").is_err());
        }

        #[test]
        fn platform_keys_cover_all_release_targets() {
            assert_eq!(platform_key_for("linux", "x86_64"), "linux-x86_64");
            assert_eq!(platform_key_for("macos", "aarch64"), "darwin-arm64");
            assert_eq!(platform_key_for("macos", "x86_64"), "darwin-x86_64");
            assert_eq!(platform_key_for("windows", "x86_64"), "windows-x86_64");
            assert_eq!(
                platform_keys_for("macos", "aarch64"),
                vec!["darwin-arm64".to_owned(), "macos-aarch64".to_owned()]
            );
            assert_eq!(
                platform_keys_for("windows", "x86_64"),
                vec!["windows-x86_64".to_owned()]
            );
        }

        #[test]
        fn platform_archives_are_selected_by_current_platform() {
            let manifest: Manifest = serde_json::from_str(
                r#"{"version":"0.2.0","platforms":{
                    "linux-x86_64":{"url":"https://example.com/Clash-Verge-0.2.0-linux-x86_64.tar.gz","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                    "darwin-arm64":{"url":"https://example.com/Clash-Verge-0.2.0-darwin-arm64.tar.gz","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},
                    "darwin-x86_64":{"url":"https://example.com/Clash-Verge-0.2.0-darwin-x86_64.tar.gz","sha256":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"},
                    "windows-x86_64":{"url":"https://example.com/Clash-Verge-0.2.0-windows-x86_64.zip","sha256":"dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"}
                }}"#,
            )
            .expect("manifest");
            for (os, arch, suffix, sha) in [
                ("linux", "x86_64", "-linux-x86_64.tar.gz", "a".repeat(64)),
                ("macos", "aarch64", "-darwin-arm64.tar.gz", "b".repeat(64)),
                ("macos", "x86_64", "-darwin-x86_64.tar.gz", "c".repeat(64)),
                ("windows", "x86_64", "-windows-x86_64.zip", "d".repeat(64)),
            ] {
                let keys = platform_keys_for(os, arch);
                let (url, sha256) = select_asset_for_keys(
                    &manifest,
                    "https://example.com/latest.json",
                    InstallKind::Directory,
                    &keys,
                )
                .expect("selection")
                .expect("an archive");
                assert!(url.ends_with(suffix), "{os}-{arch}: {url}");
                assert_eq!(sha256, sha);
            }
        }

        #[test]
        fn assets_are_selected_by_extension_from_platforms_or_assets() {
            let manifest: Manifest = serde_json::from_str(
                r#"{"version":"0.2.0","platforms":{"linux-x86_64":{"url":"https://example.com/app.tar.gz","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"linux-x86_64-appimage":{"url":"https://example.com/app.AppImage","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}}"#,
            )
            .expect("manifest");
            let (url, sha) = select_asset(
                &manifest,
                "https://example.com/latest.json",
                InstallKind::AppImage,
            )
            .expect("selection")
            .expect("an appimage");
            assert_eq!(url, "https://example.com/app.AppImage");
            assert_eq!(sha, "b".repeat(64));
            let (url, _) = select_asset(
                &manifest,
                "https://example.com/latest.json",
                InstallKind::Directory,
            )
            .expect("selection")
            .expect("a tarball");
            assert_eq!(url, "https://example.com/app.tar.gz");
            assert!(
                select_asset(
                    &manifest,
                    "https://example.com/latest.json",
                    InstallKind::Deb
                )
                .expect("selection")
                .is_none()
            );
        }

        #[tokio::test]
        async fn download_verifies_sha_and_reports_progress() {
            let body = b"the update artifact".to_vec();
            let sha = sha256_hex(&body);
            let server =
                Server::start(vec![("/artifact.tar.gz".into(), Route::Full(body.clone()))]).await;
            let temp = tempfile::tempdir().expect("tempdir");
            let destination = temp.path().join("artifact.tar.gz");
            let mut progress = Vec::new();
            let size = download_to(
                &server.url("/artifact.tar.gz"),
                &sha,
                &destination,
                &mut |received, total| {
                    progress.push((received, total));
                },
            )
            .await
            .expect("download succeeds");
            assert_eq!(size, body.len() as u64);
            assert_eq!(std::fs::read(&destination).expect("saved"), body);
            assert_eq!(
                progress.last().copied(),
                Some((body.len() as u64, Some(body.len() as u64)))
            );
            assert!(progress.len() >= 1);
            assert_eq!(
                normalize_sha256(&sha.to_ascii_uppercase()).expect("normalize"),
                sha
            );
            assert!(normalize_sha256("not-a-hash").is_err());
        }

        #[tokio::test]
        async fn download_rejects_a_sha_mismatch_and_removes_the_partial_file() {
            let body = b"tampered".to_vec();
            let server = Server::start(vec![("/artifact.tar.gz".into(), Route::Full(body))]).await;
            let temp = tempfile::tempdir().expect("tempdir");
            let destination = temp.path().join("artifact.tar.gz");
            let error = download_to(
                &server.url("/artifact.tar.gz"),
                &"0".repeat(64),
                &destination,
                &mut |_, _| {},
            )
            .await
            .expect_err("a mismatch is rejected");
            assert!(error.contains("SHA-256 mismatch"), "{error}");
            assert!(!destination.exists());
        }

        #[tokio::test]
        async fn an_interrupted_download_is_an_error_without_a_partial_file() {
            let body = b"partial".to_vec();
            let server = Server::start(vec![(
                "/artifact.tar.gz".into(),
                Route::Truncated(body, 1024),
            )])
            .await;
            let temp = tempfile::tempdir().expect("tempdir");
            let destination = temp.path().join("artifact.tar.gz");
            let error = download_to(
                &server.url("/artifact.tar.gz"),
                &"0".repeat(64),
                &destination,
                &mut |_, _| {},
            )
            .await
            .expect_err("an interrupted transfer is an error");
            assert!(!error.is_empty(), "{error}");
            assert!(!destination.exists());
        }

        fn make_archive(
            parent: &std::path::Path,
            file: &str,
            root: &str,
            version: &str,
        ) -> std::path::PathBuf {
            use flate2::{Compression, write::GzEncoder};
            let path = parent.join(file);
            let encoder = GzEncoder::new(
                std::fs::File::create(&path).expect("archive"),
                Compression::default(),
            );
            let mut builder = tar::Builder::new(encoder);
            let base = parent.join(format!("archive-src-{version}"));
            let app = base.join(root);
            std::fs::create_dir_all(app.join("nsh")).expect("app dir");
            std::fs::write(
                app.join("ClashVerge"),
                format!("#!/bin/sh\necho {version}\n"),
            )
            .expect("exe");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(
                    app.join("ClashVerge"),
                    std::fs::Permissions::from_mode(0o755),
                )
                .expect("mode");
            }
            std::fs::write(
                app.join("nsh/app.json"),
                format!(
                    r#"{{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"{version}"}}"#
                ),
            )
            .expect("app.json");
            std::fs::write(app.join("new.txt"), version).expect("new file");
            builder.append_dir_all(root, &app).expect("append");
            builder
                .into_inner()
                .expect("finish")
                .finish()
                .expect("gzip finish");
            path
        }

        #[tokio::test]
        async fn end_to_end_signed_manifest_download_and_tar_gz_replacement() {
            let temp = tempfile::tempdir().expect("tempdir");
            let root = temp.path().join("Clash Verge");
            std::fs::create_dir_all(root.join("nsh")).expect("app dir");
            std::fs::write(root.join("ClashVerge"), "#!/bin/sh\necho 0.1.0\n").expect("old exe");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(
                    root.join("ClashVerge"),
                    std::fs::Permissions::from_mode(0o755),
                )
                .expect("mode");
            }
            std::fs::write(
                root.join("nsh/app.json"),
                r#"{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"0.1.0"}"#,
            )
            .expect("app.json");
            std::fs::write(root.join("old.txt"), "old").expect("old file");

            let archive = make_archive(
                temp.path(),
                "Clash-Verge-0.2.0-linux-x86_64.tar.gz",
                "Clash Verge",
                "0.2.0",
            );
            let artifact = std::fs::read(&archive).expect("archive bytes");
            let sha = sha256_hex(&artifact);
            let manifest = format!(
                r#"{{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"0.2.0","notes":"New release","platforms":{{"linux-x86_64":{{"url":"/Clash-Verge-0.2.0-linux-x86_64.tar.gz","sha256":"{sha}","size":{}}}}}}}"#,
                artifact.len()
            );
            let server = Server::start(vec![
                (
                    "/latest.json".into(),
                    Route::Full(manifest.clone().into_bytes()),
                ),
                (
                    "/latest.json.sig".into(),
                    Route::Full(sign(manifest.as_bytes()).into_bytes()),
                ),
                (
                    "/Clash-Verge-0.2.0-linux-x86_64.tar.gz".into(),
                    Route::Full(artifact),
                ),
            ])
            .await;

            let found = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/releases/tag/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::Directory),
            )
            .await
            .expect("check succeeds")
            .expect("an update");
            assert!(found.can_install);
            assert!(found.download_url.starts_with(&server.base));
            println!(
                "[e2e] manifest signature verified: v{} -> v{} (notes={:?}, asset={})",
                found.current, found.latest, found.notes, found.download_url
            );

            let download_dir = tempfile::tempdir().expect("download dir");
            let destination = download_dir
                .path()
                .join("Clash-Verge-0.2.0-linux-x86_64.tar.gz");
            let mut progress = Vec::new();
            download_to(
                &found.download_url,
                &found.sha256,
                &destination,
                &mut |received, total| {
                    progress.push((received, total));
                },
            )
            .await
            .expect("download verified");
            assert!(!progress.is_empty());
            println!(
                "[e2e] download verified: {} bytes, sha256={} ({} progress events, last={:?})",
                std::fs::metadata(&destination).expect("meta").len(),
                found.sha256,
                progress.len(),
                progress.last()
            );

            let target = InstallTarget {
                kind: InstallKind::Directory,
                app_id: "io.github.clash-verge-rev.clash-verge-nsh".into(),
                executable: root.join("ClashVerge"),
                root: root.clone(),
                appimage: None,
            };
            install_downloaded(&target, &destination).expect("replacement succeeds");
            let new_exe = std::fs::read_to_string(root.join("ClashVerge")).expect("new exe");
            assert!(new_exe.contains("echo 0.2.0"), "{new_exe}");
            assert_eq!(
                std::fs::read_to_string(root.join("new.txt")).expect("new file"),
                "0.2.0"
            );
            assert!(!root.join("old.txt").exists());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = std::fs::metadata(root.join("ClashVerge"))
                    .expect("meta")
                    .permissions()
                    .mode();
                assert_ne!(mode & 0o111, 0, "new executable keeps its mode");
            }
            let leftovers: Vec<_> = std::fs::read_dir(temp.path())
                .expect("parent")
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".nsh-update-")
                })
                .collect();
            assert!(leftovers.is_empty(), "staging directories are cleaned up");
            println!(
                "[e2e] tar.gz replacement verified: {} now runs {:?}, new.txt={}, old.txt removed, staging leftovers={}",
                root.display(),
                new_exe.lines().last().unwrap_or_default(),
                std::fs::read_to_string(root.join("new.txt")).expect("new.txt"),
                leftovers.len()
            );
        }

        #[tokio::test]
        async fn a_signed_manifest_without_a_matching_asset_is_not_installable() {
            let manifest = r#"{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"0.2.0","platforms":{}}"#.to_owned();
            let server = Server::start(vec![
                (
                    "/latest.json".into(),
                    Route::Full(manifest.clone().into_bytes()),
                ),
                (
                    "/latest.json.sig".into(),
                    Route::Full(sign(manifest.as_bytes()).into_bytes()),
                ),
            ])
            .await;
            let found = check_at(
                "0.1.0",
                &server.url("/latest.json"),
                "https://example.com/v{version}",
                &[public_key()],
                "io.github.clash-verge-rev.clash-verge-nsh",
                Some(InstallKind::AppImage),
            )
            .await
            .expect("check succeeds")
            .expect("an update");
            assert!(!found.can_install);
            assert!(found.download_url.is_empty());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{check, download, install, restart};

#[cfg(target_arch = "wasm32")]
pub async fn check() -> Result<Option<UpdateInfo>, String> {
    Err("the update check needs a native target: the web build has no network".into())
}

#[cfg(target_arch = "wasm32")]
pub async fn download(
    _url: &str,
    _sha256: &str,
    _on_progress: Option<nsh_core::prelude::Callback<DownloadProgress>>,
) -> Result<DownloadedUpdate, String> {
    Err("downloading an update needs a native target: the web build has no file system".into())
}

#[cfg(target_arch = "wasm32")]
pub async fn install(_path: &str) -> Result<InstallResult, String> {
    Err("installing an update needs a native target: the web build has no app directory".into())
}

#[cfg(target_arch = "wasm32")]
pub fn restart() -> Result<(), String> {
    Err("restarting after an update needs a native target".into())
}
