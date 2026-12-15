//! WebDAV backups (`src-tauri/src/core/backup.rs`, `feat/backup.rs`).
//!
//! Reqwest speaks the small WebDAV subset the app needs (PROPFIND depth 0/1,
//! MKCOL, PUT, GET) against the server described by `verge.yaml`'s three
//! encrypted WebDAV fields. TLS uses the static `webpki-roots` store, the same
//! recipe as the update check and the site test, so it works in chroots with no
//! system CA bundle. The archive itself is the local backup format from
//! `store/backup.rs`.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use percent_encoding::percent_decode_str;
use reqwest::Method;

use super::{Config, WebdavFile, backup};
use crate::store::Paths;

/// Upstream's backup directory on the WebDAV server (`utils/dirs.rs:14`).
const BACKUP_DIR: &str = "clash-verge-rev-backup";
const TIMEOUT_LIST: Duration = Duration::from_secs(30);
const TIMEOUT_UPLOAD: Duration = Duration::from_secs(300);
const TIMEOUT_DOWNLOAD: Duration = Duration::from_secs(300);
const MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;
static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

fn serial() -> u64 {
    TEMP_SERIAL.fetch_add(1, Ordering::Relaxed)
}

struct Credentials {
    url: String,
    username: String,
    password: String,
}

impl Credentials {
    fn new(url: &str, username: &str, password: &str) -> Result<Self, String> {
        let url = url.trim().trim_end_matches('/').to_owned();
        let username = username.trim().to_owned();
        if url.is_empty() || username.is_empty() || password.is_empty() {
            return Err("WebDAV URL, username and password are required".into());
        }
        let parsed = url::Url::parse(&url).map_err(|error| format!("invalid WebDAV URL: {error}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err("WebDAV URL must start with http:// or https://".into());
        }
        Ok(Self {
            url,
            username,
            password: password.to_owned(),
        })
    }

    fn from_store(store: &Config) -> Result<Self, String> {
        let verge = store.verge_snapshot();
        Self::new(
            verge.webdav_url.as_deref().unwrap_or_default(),
            verge.webdav_username.as_deref().unwrap_or_default(),
            verge.webdav_password.as_deref().unwrap_or_default(),
        )
    }

    fn url_for(&self, relative: &str) -> Result<url::Url, String> {
        let mut url =
            url::Url::parse(&self.url).map_err(|error| format!("invalid WebDAV URL: {error}"))?;
        let base = url.path().trim_end_matches('/').to_owned();
        url.set_path(&format!("{base}/{relative}"));
        url.set_query(None);
        url.set_fragment(None);
        Ok(url)
    }
}

/// Static-rooted reqwest client, matching `update.rs`'s TLS recipe.
fn client() -> Result<reqwest::Client, String> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| format!("WebDAV: TLS configuration: {error}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("clash-verge-nsh/", env!("CARGO_PKG_VERSION"), " (WebDAV-Client)"))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|error| format!("WebDAV: cannot build HTTP client: {error}"))
}

fn method(name: &'static str) -> Result<Method, String> {
    Method::from_bytes(name.as_bytes()).map_err(|error| format!("WebDAV method {name}: {error}"))
}

fn status_error(action: &str, status: reqwest::StatusCode) -> String {
    match status.as_u16() {
        401 => format!("WebDAV {action} failed: authentication required (HTTP 401)"),
        403 => format!("WebDAV {action} failed: access denied (HTTP 403)"),
        404 => format!("WebDAV {action} failed: not found (HTTP 404)"),
        409 => format!("WebDAV {action} failed: parent directory does not exist (HTTP 409)"),
        code => format!("WebDAV {action} failed: HTTP {code}"),
    }
}

fn request_error(action: &str, error: reqwest::Error) -> String {
    format!("WebDAV {action} failed: {error}")
}

fn authed(
    request: reqwest::RequestBuilder,
    credentials: &Credentials,
    timeout: Duration,
) -> reqwest::RequestBuilder {
    request
        .basic_auth(&credentials.username, Some(&credentials.password))
        .timeout(timeout)
}

/// Creates the remote backup directory, treating `405` as "already exists" as
/// upstream does.
async fn ensure_backup_dir(
    http: &reqwest::Client,
    credentials: &Credentials,
) -> Result<(), String> {
    let url = credentials.url_for(&format!("{BACKUP_DIR}/"))?;
    let response = authed(
        http.request(method("MKCOL")?, url),
        credentials,
        TIMEOUT_LIST,
    )
    .send()
    .await
    .map_err(|error| request_error("create backup directory", error))?;
    let status = response.status();
    if status.is_success() || status.as_u16() == 405 {
        return Ok(());
    }
    if status.as_u16() == 409 {
        return Err("WebDAV create backup directory failed: parent directory does not exist (HTTP 409)".into());
    }
    Err(status_error("create backup directory", status))
}

/// Tests that the server is reachable and accepts the credentials with a
/// depth-0 PROPFIND on the configured URL.
pub async fn test(url: &str, username: &str, password: &str) -> Result<(), String> {
    let credentials = Credentials::new(url, username, password)?;
    let http = client()?;
    let target = url::Url::parse(&credentials.url)
        .map_err(|error| format!("invalid WebDAV URL: {error}"))?;
    let response = authed(
        http.request(method("PROPFIND")?, target),
        &credentials,
        TIMEOUT_LIST,
    )
    .header("Depth", "0")
    .send()
    .await
    .map_err(|error| request_error("connection test", error))?;
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(status_error("connection test", status))
    }
}

fn push_error(response: &reqwest::Response, action: &str) -> String {
    status_error(action, response.status())
}

fn parse_webdav_list(xml: &str) -> Result<Vec<WebdavFile>, String> {
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| format!("WebDAV list returned invalid XML: {error}"))?;
    let mut files = Vec::new();
    for response in document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        let mut href: Option<String> = None;
        let mut is_collection = false;
        let mut content_length = 0u64;
        let mut last_modified = String::new();
        for child in response.descendants().filter(|node| node.is_element()) {
            match child.tag_name().name() {
                "href" if href.is_none() => {
                    href = child.text().map(|text| text.trim().to_owned());
                }
                "resourcetype" => {
                    if child
                        .descendants()
                        .any(|node| node.is_element() && node.tag_name().name() == "collection")
                    {
                        is_collection = true;
                    }
                }
                "getcontentlength" => {
                    if let Some(text) = child.text()
                        && let Ok(length) = text.trim().parse()
                    {
                        content_length = length;
                    }
                }
                "getlastmodified" if last_modified.is_empty() => {
                    last_modified = child.text().unwrap_or("").trim().to_owned();
                }
                _ => {}
            }
        }
        if is_collection {
            continue;
        }
        let Some(href) = href else { continue };
        let trimmed = href.trim_end_matches('/');
        let Some(segment) = trimmed.rsplit('/').next() else {
            continue;
        };
        if segment.is_empty() {
            continue;
        }
        let filename = percent_decode_str(segment).decode_utf8_lossy().into_owned();
        if !filename.ends_with(".zip") {
            continue;
        }
        files.push(WebdavFile {
            filename,
            last_modified,
            content_length,
        });
    }
    files.sort_by(|left, right| right.filename.cmp(&left.filename));
    Ok(files)
}

fn valid_remote_filename(filename: &str) -> Result<(), String> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains('\0')
        || !filename.ends_with(".zip")
    {
        return Err(format!("invalid WebDAV backup filename: {filename:?}"));
    }
    Ok(())
}

fn backup_filename() -> String {
    format!(
        "{}-backup-{}.zip",
        std::env::consts::OS,
        chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")
    )
}

fn temporary_archive(paths: &Paths, label: &str) -> std::path::PathBuf {
    paths.home.join(format!(
        ".webdav-{label}-{}-{}.zip",
        std::process::id(),
        serial()
    ))
}

/// Exports the current profile/config files to a timestamped zip and uploads
/// it under `<server>/clash-verge-rev-backup/`; returns the remote filename.
pub async fn backup(store: &Config) -> Result<String, String> {
    let credentials = Credentials::from_store(store)?;
    let http = client()?;
    ensure_backup_dir(&http, &credentials).await?;

    let paths = store.paths().clone();
    let archive = temporary_archive(&paths, "upload");
    let export_path = archive.clone();
    let exported = nsh_core::element::blocking(move || backup::export_to(&paths, &export_path))
        .await
        .map_err(|error| format!("backup export did not finish: {error}"))?;
    if let Err(error) = exported {
        let _ = std::fs::remove_file(&archive);
        return Err(error);
    }

    let filename = backup_filename();
    let uploaded = async {
        let bytes = std::fs::read(&archive)
            .map_err(|error| format!("{}: {error}", archive.display()))?;
        let url = credentials.url_for(&format!("{BACKUP_DIR}/{filename}"))?;
        let response = authed(http.put(url), &credentials, TIMEOUT_UPLOAD)
            .header(reqwest::header::CONTENT_TYPE, "application/zip")
            .body(bytes)
            .send()
            .await
            .map_err(|error| request_error("upload", error))?;
        if !response.status().is_success() {
            return Err(push_error(&response, "upload"));
        }
        Ok::<(), String>(())
    }
    .await;
    let _ = std::fs::remove_file(&archive);
    uploaded.map(|()| filename)
}

/// Lists the `.zip` files under the remote backup directory, newest first.
pub async fn list(store: &Config) -> Result<Vec<WebdavFile>, String> {
    let credentials = Credentials::from_store(store)?;
    let http = client()?;
    ensure_backup_dir(&http, &credentials).await?;
    let url = credentials.url_for(&format!("{BACKUP_DIR}/"))?;
    let response = authed(
        http.request(method("PROPFIND")?, url),
        &credentials,
        TIMEOUT_LIST,
    )
    .header("Depth", "1")
    .send()
    .await
    .map_err(|error| request_error("list", error))?;
    let status = response.status();
    if !status.is_success() {
        return Err(status_error("list", status));
    }
    let xml = response
        .text()
        .await
        .map_err(|error| request_error("list", error))?;
    parse_webdav_list(&xml)
}

/// Downloads `filename` from the remote backup directory and imports it with
/// the local backup pipeline; the live WebDAV credentials are kept.
pub async fn restore(store: &Config, filename: String) -> Result<(), String> {
    valid_remote_filename(&filename)?;
    let credentials = Credentials::from_store(store)?;
    let http = client()?;
    let url = credentials.url_for(&format!("{BACKUP_DIR}/{filename}"))?;
    let response = authed(http.get(url), &credentials, TIMEOUT_DOWNLOAD)
        .send()
        .await
        .map_err(|error| request_error("download", error))?;
    let status = response.status();
    if !status.is_success() {
        return Err(status_error("download", status));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_DOWNLOAD_BYTES)
    {
        return Err("WebDAV backup is too large".into());
    }
    let mut body = Vec::new();
    let mut response = response;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| request_error("download", error))?
    {
        if body.len() as u64 + chunk.len() as u64 > MAX_DOWNLOAD_BYTES {
            return Err("WebDAV backup is too large".into());
        }
        body.extend_from_slice(&chunk);
    }

    let archive = temporary_archive(store.paths(), "restore");
    std::fs::write(&archive, &body).map_err(|error| format!("{}: {error}", archive.display()))?;
    let result = backup::import_to(store, &archive).await;
    let _ = std::fs::remove_file(&archive);
    result
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, HashMap},
        sync::{Arc, Mutex},
    };

    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::{TcpListener, TcpStream},
    };

    use super::{list, parse_webdav_list, restore, test, valid_remote_filename};
    use crate::store::{
        Config, Paths, WebdavFile, ensure_defaults,
        verge::IVerge,
    };

    const USER: &str = "verge";
    const PASSWORD: &str = "webdav-secret";

    #[derive(Default)]
    struct Store {
        created: bool,
        files: BTreeMap<String, (Vec<u8>, String)>,
        requests: Vec<String>,
    }

    async fn read_request(stream: &mut TcpStream) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
        let mut buffer = Vec::new();
        let header_end = loop {
            if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                break position + 4;
            }
            let mut chunk = [0u8; 4096];
            let read = stream.read(&mut chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            buffer.extend_from_slice(&chunk[..read]);
        };
        let head = String::from_utf8_lossy(&buffer[..header_end - 4]).into_owned();
        let mut lines = head.split("\r\n");
        let request_line = lines.next()?;
        let mut parts = request_line.split_whitespace();
        let method = parts.next()?.to_owned();
        let target = parts.next()?.to_owned();
        let mut headers = HashMap::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
            }
        }
        let length: usize = headers
            .get("content-length")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let mut body = buffer[header_end..].to_vec();
        while body.len() < length {
            let mut chunk = vec![0u8; length - body.len()];
            let read = stream.read(&mut chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            body.extend_from_slice(&chunk[..read]);
        }
        body.truncate(length);
        Some((method, target, headers, body))
    }

    async fn respond(
        stream: &mut TcpStream,
        status: &str,
        content_type: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
    ) {
        let mut head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in extra_headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body).await;
        let _ = stream.flush().await;
    }

    fn xml_escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    async fn handle(mut stream: TcpStream, state: Arc<Mutex<Store>>) {
        let Some((method, target, headers, body)) = read_request(&mut stream).await else {
            return;
        };
        let path = target.split('?').next().unwrap_or(&target).to_owned();
        let expected_auth = format!(
            "Basic {}",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, format!("{USER}:{PASSWORD}"))
        );
        if headers.get("authorization").map(String::as_str) != Some(expected_auth.as_str()) {
            respond(
                &mut stream,
                "401 Unauthorized",
                "text/plain",
                &[("WWW-Authenticate", "Basic realm=\"webdav\"")],
                b"unauthorized",
            )
            .await;
            return;
        }
        let base = "/dav".to_owned();
        let directory = "/dav/clash-verge-rev-backup".to_owned();
        let file_prefix = format!("{directory}/");
        {
            let mut state = state.lock().expect("server state");
            state.requests.push(format!("{method} {path}"));
        }
        match method.as_str() {
            "MKCOL" if path == directory || path == format!("{directory}/") => {
                let existed = {
                    let mut state = state.lock().expect("server state");
                    if state.created {
                        true
                    } else {
                        state.created = true;
                        false
                    }
                };
                if existed {
                    respond(&mut stream, "405 Method Not Allowed", "text/plain", &[], b"").await;
                } else {
                    respond(&mut stream, "201 Created", "text/plain", &[], b"").await;
                }
            }
            "PROPFIND" if path == base || path == format!("{base}/") => {
                let xml = format!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:multistatus xmlns:d=\"DAV:\">\
                     <d:response><d:href>{path}/</d:href><d:propstat><d:prop>\
                     <d:resourcetype><d:collection/></d:resourcetype>\
                     </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>\
                     </d:multistatus>"
                );
                respond(&mut stream, "207 Multi-Status", "application/xml; charset=utf-8", &[], xml.as_bytes()).await;
            }
            "PROPFIND" if path == directory || path == format!("{directory}/") => {
                let files = {
                    let state = state.lock().expect("server state");
                    state
                        .files
                        .iter()
                        .map(|(name, (bytes, modified))| (name.clone(), bytes.len(), modified.clone()))
                        .collect::<Vec<_>>()
                };
                let mut xml = String::from(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:multistatus xmlns:d=\"DAV:\">",
                );
                xml.push_str(&format!(
                    "<d:response><d:href>{directory}/</d:href><d:propstat><d:prop>\
                     <d:resourcetype><d:collection/></d:resourcetype>\
                     </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                ));
                for (name, size, modified) in files {
                    xml.push_str(&format!(
                        "<d:response><d:href>{directory}/{}</d:href><d:propstat><d:prop>\
                         <d:resourcetype/><d:getcontentlength>{size}</d:getcontentlength>\
                         <d:getlastmodified>{}</d:getlastmodified>\
                         </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
                        xml_escape(&name),
                        xml_escape(&modified)
                    ));
                }
                xml.push_str("</d:multistatus>");
                respond(&mut stream, "207 Multi-Status", "application/xml; charset=utf-8", &[], xml.as_bytes()).await;
            }
            "PUT" if path.starts_with(&file_prefix) => {
                let name = path[file_prefix.len()..].to_owned();
                let created = state.lock().expect("server state").created;
                if !created {
                    respond(&mut stream, "409 Conflict", "text/plain", &[], b"").await;
                    return;
                }
                state
                    .lock()
                    .expect("server state")
                    .files
                    .insert(name, (body, "Tue, 15 Dec 2026 12:00:00 GMT".into()));
                respond(&mut stream, "201 Created", "text/plain", &[], b"").await;
            }
            "GET" if path.starts_with(&file_prefix) => {
                let name = &path[file_prefix.len()..];
                let file = state
                    .lock()
                    .expect("server state")
                    .files
                    .get(name)
                    .cloned();
                match file {
                    Some((bytes, _)) => {
                        respond(&mut stream, "200 OK", "application/zip", &[], &bytes).await;
                    }
                    None => respond(&mut stream, "404 Not Found", "text/plain", &[], b"").await,
                }
            }
            _ => respond(&mut stream, "404 Not Found", "text/plain", &[], b"").await,
        }
    }

    async fn serve() -> (String, Arc<Mutex<Store>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a listener");
        let address = listener.local_addr().expect("an address");
        let state = Arc::new(Mutex::new(Store::default()));
        let shared = state.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(handle(stream, shared.clone()));
            }
        });
        (format!("http://{address}/dav"), state)
    }

    const SUB: &str = "proxies:\n  - name: one\n    type: ss\n    server: 127.0.0.1\n    port: 8388\n    cipher: aes-128-gcm\n    password: one\nrules:\n  - MATCH,DIRECT\n";

    fn home(theme: &str) -> (tempfile::TempDir, Config) {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        ensure_defaults(&paths).expect("the first launch creates its files");
        std::fs::write(paths.profiles.join("sub.yaml"), SUB).expect("a profile body");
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
        let store = Config::at(paths);
        (tmp, store)
    }

    #[test]
    fn the_static_tls_client_builds_without_a_system_certificate_store() {
        super::client().expect("the static webpki roots build with no system CA bundle");
    }

    #[test]
    fn list_xml_parsing_handles_namespaces_and_encodings() {
        let xml = r#"<?xml version="1.0"?>
            <D:multistatus xmlns:D="DAV:">
              <D:response>
                <D:href>/dav/clash-verge-rev-backup/</D:href>
                <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
              </D:response>
              <D:response>
                <D:href>http://host/dav/clash-verge-rev-backup/linux-backup-2026-12-15_10-00-00.zip</D:href>
                <D:propstat><D:prop>
                  <D:resourcetype/>
                  <D:getcontentlength>4096</D:getcontentlength>
                  <D:getlastmodified>Tue, 15 Dec 2026 10:00:00 GMT</D:getlastmodified>
                </D:prop></D:propstat>
              </D:response>
              <D:response>
                <D:href>/dav/clash-verge-rev-backup/notes.txt</D:href>
                <D:propstat><D:prop><D:resourcetype/></D:prop></D:propstat>
              </D:response>
              <D:response>
                <D:href>/dav/clash-verge-rev-backup/windows-backup-2026-12-15_11-00-00.zip</D:href>
                <D:propstat><D:prop>
                  <D:resourcetype/>
                  <D:getcontentlength>2048</D:getcontentlength>
                  <D:getlastmodified>Tue, 15 Dec 2026 11:00:00 GMT</D:getlastmodified>
                </D:prop></D:propstat>
              </D:response>
            </D:multistatus>"#;
        let files = parse_webdav_list(xml).expect("parses");
        assert_eq!(
            files,
            vec![
                WebdavFile {
                    filename: "windows-backup-2026-12-15_11-00-00.zip".into(),
                    last_modified: "Tue, 15 Dec 2026 11:00:00 GMT".into(),
                    content_length: 2048,
                },
                WebdavFile {
                    filename: "linux-backup-2026-12-15_10-00-00.zip".into(),
                    last_modified: "Tue, 15 Dec 2026 10:00:00 GMT".into(),
                    content_length: 4096,
                },
            ]
        );
    }

    #[test]
    fn invalid_remote_filenames_are_rejected() {
        for name in ["", "../escape.zip", "a/b.zip", "a\\b.zip", "notes.txt", "a..zip"] {
            assert!(valid_remote_filename(name).is_err(), "{name:?}");
        }
        assert!(valid_remote_filename("linux-backup-2026-12-15_10-00-00.zip").is_ok());
    }

    #[tokio::test]
    async fn webdav_backup_list_test_and_restore_round_trip_against_a_local_server() {
        let (url, server) = serve().await;
        let (tmp, store) = home("dark");
        let mut patch = IVerge::default();
        patch.webdav_url = Some(url.clone());
        patch.webdav_username = Some(USER.into());
        patch.webdav_password = Some(PASSWORD.into());
        store.patch_verge(&patch).await.expect("saves webdav config");

        // The credentials on disk are encrypted, not plaintext.
        let raw = std::fs::read_to_string(store.paths().verge()).expect("verge.yaml");
        assert!(!raw.contains("webdav-secret"), "{raw}");
        assert!(raw.contains("webdav_password:"), "{raw}");

        test(&url, USER, PASSWORD).await.expect("test succeeds");
        let failure = test(&url, USER, "wrong")
            .await
            .expect_err("wrong password is refused");
        assert!(failure.contains("401"), "{failure}");

        let filename = super::backup(&store).await.expect("backup uploads");
        assert!(
            filename.starts_with(&format!("{}-backup-", std::env::consts::OS)),
            "{filename}"
        );
        assert!(filename.ends_with(".zip"), "{filename}");
        {
            let state = server.lock().expect("server state");
            assert!(state.created, "backup creates the directory");
            let (bytes, _) = state.files.get(&filename).expect("uploaded file");
            assert!(bytes.starts_with(b"PK"), "uploaded bytes are a zip");
            // The uploaded archive strips the encrypted WebDAV credentials.
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone()))
                .expect("a zip archive");
            let mut verge = String::new();
            std::io::Read::read_to_string(
                &mut archive.by_name("verge.yaml").expect("verge.yaml in archive"),
                &mut verge,
            )
            .expect("read verge");
            assert!(!verge.contains("webdav_"), "{verge}");
            assert!(!verge.contains("dav.example"), "{verge}");
        }

        let files = list(&store).await.expect("list succeeds");
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(files[0].filename, filename);
        assert_eq!(
            files[0].content_length,
            server.lock().expect("server state").files[&filename].0.len() as u64
        );
        assert_eq!(files[0].last_modified, "Tue, 15 Dec 2026 12:00:00 GMT");

        // Change the live config, then restore the backup: theme returns to dark
        // and the live WebDAV credentials survive the restore.
        let mut light = IVerge::default();
        light.theme_mode = Some("light".into());
        store.patch_verge(&light).await.expect("theme changes");
        assert_eq!(
            store.verge_snapshot().theme_mode.as_deref(),
            Some("light")
        );
        restore(&store, filename.clone()).await.expect("restore succeeds");
        let restored = store.verge_snapshot();
        assert_eq!(restored.theme_mode.as_deref(), Some("dark"));
        assert_eq!(restored.webdav_url.as_deref(), Some(url.as_str()));
        assert_eq!(restored.webdav_username.as_deref(), Some(USER));
        assert_eq!(restored.webdav_password.as_deref(), Some(PASSWORD));
        let raw_after = std::fs::read_to_string(store.paths().verge()).expect("verge.yaml");
        assert!(!raw_after.contains("webdav-secret"), "{raw_after}");
        assert!(
            server
                .lock()
                .expect("server state")
                .requests
                .contains(&format!("GET /dav/{}/{}", "clash-verge-rev-backup", filename)),
            "restore downloaded the selected file"
        );

        // A missing remote file is reported.
        let error = restore(&store, "linux-backup-1999-01-01_00-00-00.zip".into())
            .await
            .expect_err("missing file is an error");
        assert!(error.contains("404"), "{error}");
        drop(tmp);
    }
}
