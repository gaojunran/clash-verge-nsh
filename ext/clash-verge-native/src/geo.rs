//! GeoData update (`docs/profiles-geo.md`).
//!
//! Downloads mihomo's four fixed geo databases from MetaCubeX's meta-rules-dat
//! release into `<home>`, validates each body, swaps them in only after all four
//! pass, and asks a running core to reload. TLS uses the static `webpki-roots`
//! store instead of the system CA bundle so the button works in a minimal chroot
//! or a fresh machine.

use nsh_core::prelude::JsObject;

/// One file the update installed.
#[derive(Debug, Clone, Default, PartialEq, Eq, JsObject)]
pub struct GeoFileUpdated {
    pub name: String,
    pub bytes: u64,
}

/// What `Native.updateGeoData()` resolves with.
#[derive(Debug, Clone, Default, PartialEq, Eq, JsObject)]
pub struct GeoUpdateResult {
    pub files: Vec<GeoFileUpdated>,
    /// Whether a running core reloaded its configuration afterwards.
    pub reloaded: bool,
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::{
        io::Write as _,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    use super::{GeoFileUpdated, GeoUpdateResult};

    /// MetaCubeX's meta-rules-dat "latest" release, the upstream prebuild source.
    const GEODATA_BASE: &str =
        "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest";
    const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
    const TIMEOUT: Duration = Duration::from_secs(120);
    /// Every MaxMind DB (Country.mmdb, ASN.mmdb and mihomo's geoip.metadb) ends
    /// its metadata with this marker.
    const MMDB_MARKER: &[u8] = b"\xab\xcd\xefMaxMind.com";

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Mmdb,
        Geosite,
    }

    struct Source {
        name: &'static str,
        asset: &'static str,
        kind: Kind,
    }

    const SOURCES: [Source; 4] = [
        Source {
            name: "geoip.metadb",
            asset: "geoip.metadb",
            kind: Kind::Mmdb,
        },
        Source {
            name: "geosite.dat",
            asset: "geosite.dat",
            kind: Kind::Geosite,
        },
        Source {
            name: "Country.mmdb",
            asset: "country.mmdb",
            kind: Kind::Mmdb,
        },
        Source {
            name: "ASN.mmdb",
            asset: "GeoLite2-ASN.mmdb",
            kind: Kind::Mmdb,
        },
    ];

    fn client() -> Result<reqwest::Client, String> {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| format!("GeoData: TLS configuration: {error}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIMEOUT)
            .user_agent(concat!(
                "clash-verge-nsh/",
                env!("CARGO_PKG_VERSION"),
                " (GeoData-Update)"
            ))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|error| format!("GeoData: cannot build HTTP client: {error}"))
    }

    async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|error| format!("{url}: {error}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("{url} returned HTTP {status}"));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_FILE_BYTES)
        {
            return Err(format!("{url} is larger than a GeoData file allows"));
        }
        let mut body = Vec::new();
        let mut response = response;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| format!("{url}: {error}"))?
        {
            if body.len() as u64 + chunk.len() as u64 > MAX_FILE_BYTES {
                return Err(format!("{url} is larger than a GeoData file allows"));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    fn validate(name: &str, kind: Kind, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Err(format!("{name}: the file is empty"));
        }
        match kind {
            Kind::Mmdb => {
                if !bytes
                    .windows(MMDB_MARKER.len())
                    .any(|window| window == MMDB_MARKER)
                {
                    return Err(format!("{name}: not a valid MaxMind database"));
                }
            }
            Kind::Geosite => {
                // `GeoSiteList` is a protobuf message whose first field is the
                // length-delimited `entry` list, so a valid file starts with tag 0x0a.
                if bytes.len() < 16 || bytes[0] != 0x0a {
                    return Err(format!("{name}: not a valid geosite database"));
                }
            }
        }
        Ok(())
    }

    fn temp_path(dir: &Path, name: &str, tag: &str, seq: u64) -> PathBuf {
        dir.join(format!(".{name}.{}.{}.{tag}", std::process::id(), seq))
    }

    fn write_temp(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        file.write_all(bytes)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        file.sync_all()
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    fn cleanup(paths: &[PathBuf]) {
        for path in paths {
            let _ = std::fs::remove_file(path);
        }
    }

    fn rollback(
        staged: &[(PathBuf, PathBuf, GeoFileUpdated)],
        committed: &[PathBuf],
        backups: &[(PathBuf, PathBuf)],
    ) {
        for target in committed {
            let _ = std::fs::remove_file(target);
        }
        for (target, backup) in backups.iter().rev() {
            let _ = std::fs::rename(backup, target);
        }
        cleanup(
            &staged
                .iter()
                .map(|(temp, _, _)| temp.clone())
                .collect::<Vec<_>>(),
        );
    }

    /// Downloads and validates all four sources into temporary files, then swaps
    /// them into `dest`. Any download, validation or rename failure leaves the
    /// previous files exactly as they were.
    pub(super) async fn update_files(dest: &Path, base: &str) -> Result<Vec<GeoFileUpdated>, String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(dest)
            .map_err(|error| format!("{}: {error}", dest.display()))?;
        let base = base.trim_end_matches('/');
        let client = client()?;
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);

        let mut staged: Vec<(PathBuf, PathBuf, GeoFileUpdated)> = Vec::new();
        for source in &SOURCES {
            let url = format!("{base}/{}", source.asset);
            let bytes = match download(&client, &url).await {
                Ok(bytes) => bytes,
                Err(error) => {
                    cleanup(
                        &staged
                            .iter()
                            .map(|(temp, _, _)| temp.clone())
                            .collect::<Vec<_>>(),
                    );
                    return Err(error);
                }
            };
            if let Err(error) = validate(source.name, source.kind, &bytes) {
                cleanup(
                    &staged
                        .iter()
                        .map(|(temp, _, _)| temp.clone())
                        .collect::<Vec<_>>(),
                );
                return Err(error);
            }
            let temp = temp_path(dest, source.name, "tmp", seq);
            if let Err(error) = write_temp(&temp, &bytes) {
                cleanup(
                    &staged
                        .iter()
                        .map(|(temp, _, _)| temp.clone())
                        .collect::<Vec<_>>(),
                );
                let _ = std::fs::remove_file(&temp);
                return Err(error);
            }
            staged.push((
                temp,
                dest.join(source.name),
                GeoFileUpdated {
                    name: source.name.to_owned(),
                    bytes: bytes.len() as u64,
                },
            ));
        }

        let mut committed: Vec<PathBuf> = Vec::new();
        let mut backups: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (temp, target, _) in &staged {
            let backup = temp_path(
                dest,
                &target.file_name().unwrap().to_string_lossy(),
                "bak",
                seq,
            );
            let had_existing = target.exists();
            if had_existing {
                if let Err(error) = std::fs::rename(target, &backup) {
                    rollback(&staged, &committed, &backups);
                    return Err(format!("{}: {error}", target.display()));
                }
                backups.push((target.clone(), backup));
            }
            if let Err(error) = std::fs::rename(temp, target) {
                if had_existing && let Some((previous, backup_path)) = backups.pop() {
                    let _ = std::fs::rename(backup_path, previous);
                }
                rollback(&staged, &committed, &backups);
                return Err(format!("{}: {error}", target.display()));
            }
            committed.push(target.clone());
        }
        for (_, backup) in &backups {
            let _ = std::fs::remove_file(backup);
        }
        Ok(staged.into_iter().map(|(_, _, info)| info).collect())
    }

    pub async fn update() -> Result<GeoUpdateResult, String> {
        let paths = crate::store::paths();
        let files = update_files(&paths.home, GEODATA_BASE).await?;
        let reloaded = if crate::core::status().mode != "notRunning" {
            crate::core::reload().await.map_err(|error| {
                format!("GeoData files were saved, but the core did not reload them: {error}")
            })?;
            true
        } else {
            false
        };
        Ok(GeoUpdateResult { files, reloaded })
    }

    #[cfg(test)]
    mod tests {
        use std::{
            collections::HashMap,
            sync::{Arc, Mutex as StdMutex},
        };

        use tokio::{
            io::{AsyncReadExt as _, AsyncWriteExt as _},
            net::TcpListener,
        };

        use super::{Kind, SOURCES, client, validate};

        fn valid_mmdb(fill: u8) -> Vec<u8> {
            let mut body = vec![fill; 96];
            body.extend_from_slice(b"\xab\xcd\xefMaxMind.com");
            body.extend_from_slice(&[0u8; 32]);
            body
        }

        fn valid_geosite(fill: u8) -> Vec<u8> {
            let mut body = vec![0x0a, 0x10];
            body.extend(std::iter::repeat_n(fill, 64));
            body
        }

        async fn serve_replies(
            routes: HashMap<String, (u16, Vec<u8>)>,
        ) -> (String, tokio::task::JoinHandle<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
            let addr = listener.local_addr().expect("addr");
            let routes = Arc::new(StdMutex::new(routes));
            let handle = tokio::spawn(async move {
                loop {
                    let Ok((mut socket, _)) = listener.accept().await else {
                        break;
                    };
                    let routes = Arc::clone(&routes);
                    tokio::spawn(async move {
                        let mut seen = Vec::new();
                        let mut chunk = [0u8; 1024];
                        loop {
                            let Ok(read) = socket.read(&mut chunk).await else {
                                return;
                            };
                            if read == 0 {
                                break;
                            }
                            seen.extend_from_slice(&chunk[..read]);
                            if seen.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                        let text = String::from_utf8_lossy(&seen);
                        let path = text
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/");
                        let (status, body) = routes
                            .lock()
                            .unwrap()
                            .get(path)
                            .cloned()
                            .unwrap_or_else(|| (404, b"not found".to_vec()));
                        let reason = match status {
                            200 => "OK",
                            404 => "Not Found",
                            500 => "Internal Server Error",
                            _ => "Status",
                        };
                        let head = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = socket.write_all(head.as_bytes()).await;
                        let _ = socket.write_all(&body).await;
                        let _ = socket.shutdown().await;
                    });
                }
            });
            (format!("http://{addr}"), handle)
        }

        fn routes_with(overrides: HashMap<String, (u16, Vec<u8>)>) -> HashMap<String, (u16, Vec<u8>)> {
            let mut routes = HashMap::new();
            for source in &SOURCES {
                let body = match source.kind {
                    Kind::Mmdb => valid_mmdb(7),
                    Kind::Geosite => valid_geosite(9),
                };
                routes.insert(format!("/{}", source.asset), (200, body));
            }
            routes.extend(overrides);
            routes
        }

        fn names(dir: &std::path::Path) -> Vec<String> {
            let mut names: Vec<_> = std::fs::read_dir(dir)
                .expect("dir")
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        #[test]
        fn corrupt_bodies_are_rejected_before_touching_the_directory() {
            assert!(validate("geoip.metadb", Kind::Mmdb, b"<html>error</html>").is_err());
            assert!(validate("geosite.dat", Kind::Geosite, b"not a database").is_err());
            assert!(validate("Country.mmdb", Kind::Mmdb, b"").is_err());
            assert!(validate("geoip.metadb", Kind::Mmdb, &valid_mmdb(1)).is_ok());
            assert!(validate("geosite.dat", Kind::Geosite, &valid_geosite(2)).is_ok());
        }

        #[test]
        fn the_client_builds_without_a_system_certificate_store() {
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
            let built = client();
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
            built.expect("static webpki roots build with no system trust store");
        }

        #[tokio::test]
        async fn a_successful_update_writes_all_four_files_and_removes_staging_files() {
            let tmp = tempfile::tempdir().expect("a temporary directory");
            let routes = routes_with(HashMap::new());
            let (base, server) = serve_replies(routes).await;
            let files = super::update_files(tmp.path(), &base)
                .await
                .expect("the update succeeds");
            server.abort();

            assert_eq!(files.len(), 4);
            assert_eq!(
                files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(),
                ["geoip.metadb", "geosite.dat", "Country.mmdb", "ASN.mmdb"]
            );
            assert!(files.iter().all(|file| file.bytes > 0));
            assert_eq!(
                names(tmp.path()),
                ["ASN.mmdb", "Country.mmdb", "geoip.metadb", "geosite.dat"]
            );
            let country = std::fs::read(tmp.path().join("Country.mmdb")).expect("Country.mmdb");
            assert!(country.windows(14).any(|window| window == b"\xab\xcd\xefMaxMind.com"));
        }

        #[tokio::test]
        async fn a_404_keeps_the_existing_files_and_leaves_no_staging_files() {
            let tmp = tempfile::tempdir().expect("a temporary directory");
            for name in ["geoip.metadb", "geosite.dat", "Country.mmdb", "ASN.mmdb"] {
                std::fs::write(tmp.path().join(name), format!("old-{name}")).expect("old file");
            }
            let before = names(tmp.path());
            let routes = routes_with(HashMap::from([(
                "/geosite.dat".to_owned(),
                (404, b"not found".to_vec()),
            )]));
            let (base, server) = serve_replies(routes).await;
            let error = super::update_files(tmp.path(), &base)
                .await
                .expect_err("a 404 rejects the update");
            server.abort();

            assert!(error.contains("status 404") || error.contains("404 Not Found"), "{error}");
            assert_eq!(names(tmp.path()), before, "no temp or backup files remain");
            for name in ["geoip.metadb", "geosite.dat", "Country.mmdb", "ASN.mmdb"] {
                assert_eq!(
                    std::fs::read_to_string(tmp.path().join(name)).expect("old file"),
                    format!("old-{name}"),
                    "{name} is unchanged"
                );
            }
        }

        #[tokio::test]
        async fn a_corrupt_download_rolls_back_and_keeps_the_previous_files() {
            let tmp = tempfile::tempdir().expect("a temporary directory");
            for name in ["geoip.metadb", "geosite.dat", "Country.mmdb", "ASN.mmdb"] {
                std::fs::write(tmp.path().join(name), format!("old-{name}")).expect("old file");
            }
            let routes = routes_with(HashMap::from([(
                "/country.mmdb".to_owned(),
                (200, b"<html>an error page, not a database</html>".to_vec()),
            )]));
            let (base, server) = serve_replies(routes).await;
            let error = super::update_files(tmp.path(), &base)
                .await
                .expect_err("a corrupt database rejects the update");
            server.abort();

            assert!(error.contains("not a valid MaxMind database"), "{error}");
            assert_eq!(
                names(tmp.path()),
                ["ASN.mmdb", "Country.mmdb", "geoip.metadb", "geosite.dat"]
            );
            for name in ["geoip.metadb", "geosite.dat", "Country.mmdb", "ASN.mmdb"] {
                assert_eq!(
                    std::fs::read_to_string(tmp.path().join(name)).expect("old file"),
                    format!("old-{name}"),
                    "{name} is unchanged"
                );
            }
        }

        #[tokio::test]
        async fn a_corrupt_geosite_rolls_back_the_staged_mmdb_files() {
            let tmp = tempfile::tempdir().expect("a temporary directory");
            let routes = routes_with(HashMap::from([(
                "/geosite.dat".to_owned(),
                (200, b"garbage".to_vec()),
            )]));
            let (base, server) = serve_replies(routes).await;
            let error = super::update_files(tmp.path(), &base)
                .await
                .expect_err("a corrupt geosite rejects the update");
            server.abort();
            assert!(error.contains("not a valid geosite database"), "{error}");
            assert!(names(tmp.path()).is_empty(), "nothing is left behind: {:?}", names(tmp.path()));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::update;

#[cfg(target_arch = "wasm32")]
pub async fn update() -> Result<GeoUpdateResult, String> {
    Err("GeoData update needs a native target: the web build has no data directory".into())
}
