//! The system proxy switch, PAC mode and bypass list (`docs/system.md`).
//!
//! Upstream's `sysopt.rs` owns a pair of targets (global proxy and PAC), a PAC
//! script, a guard and the lifecycle around the core. This module drives the
//! same `sysproxy` crate surfaces: `Sysproxy` for the manual proxy and
//! `Autoproxy` for the PAC URL. The PAC script comes from upstream's template,
//! is rendered into `<home>/pac.js` and served at a loopback HTTP endpoint,
//! matching upstream's `http://127.0.0.1:<port>/commands/pac` address. After
//! every write the state is read back through the same crate, because on Linux
//! `gsettings` failures are otherwise invisible (the crate only checks that the
//! command spawned, not that it exited successfully).

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex as StdMutex, OnceLock, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use sysproxy::{Autoproxy, Sysproxy};
use tokio::sync::{Mutex, Notify};

use crate::store::{
    Config, io,
    verge::{DEFAULT_PAC, IVerge},
};

const PROXY_HOST: &str = "127.0.0.1";
const PAC_FILE_NAME: &str = "pac.js";
const PAC_HTTP_PATH: &str = "/commands/pac";
const PAC_CONTENT_TYPE: &str = "application/x-ns-proxy-autoconfig";

#[cfg(target_os = "windows")]
const DEFAULT_BYPASS: &str = "localhost;127.*;192.168.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;*.local;<local>";
#[cfg(target_os = "windows")]
const BYPASS_SEPARATOR: &str = ";";

#[cfg(target_os = "macos")]
const DEFAULT_BYPASS: &str =
    "127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,localhost,*.local,*.crashlytics.com,<local>";
#[cfg(any(target_os = "macos", target_os = "linux"))]
const BYPASS_SEPARATOR: &str = ",";

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const DEFAULT_BYPASS: &str = "localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1";

/// Serializes OS proxy writes so a port-change sync cannot race a switch press.
static PROXY_LOCK: Mutex<()> = Mutex::const_new(());

/// The loopback PAC server's URL, started on first use for this process.
static PAC_SERVER_URL: OnceLock<StdMutex<Option<String>>> = OnceLock::new();
/// The most recently rendered PAC script served by the loopback endpoint.
static PAC_CONTENT: RwLock<String> = RwLock::new(String::new());

/// The platform's default bypass list, upstream's `DEFAULT_BYPASS`.
pub fn default_bypass() -> &'static str {
    DEFAULT_BYPASS
}

/// Upstream's `sysopt::format_bypass` (`src-tauri/src/core/sysopt.rs:276`).
pub fn format_bypass(use_default: bool, custom_bypass: &str) -> String {
    if custom_bypass.is_empty() {
        DEFAULT_BYPASS.into()
    } else if use_default {
        format!("{DEFAULT_BYPASS}{BYPASS_SEPARATOR}{custom_bypass}")
    } else {
        custom_bypass.into()
    }
}

/// The bypass list `verge.yaml` asks for.
pub fn bypass_for(verge: &IVerge) -> String {
    format_bypass(
        verge.use_default_bypass.unwrap_or(true),
        verge.system_proxy_bypass.as_deref().unwrap_or(""),
    )
}

/// Splits the textarea's comma, newline or semicolon separated entries and
/// joins them with the platform separator upstream expects.
pub fn normalize_bypass(input: &str) -> String {
    input
        .split(|c| matches!(c, ',' | '\n' | '\r' | ';'))
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>()
        .join(BYPASS_SEPARATOR)
}

/// The mixed port this app renders and runs (`config.yaml`, `IClashTemp`).
///
/// Upstream resolves `MixedPort::desired` from `verge_mixed_port` first, but in
/// this app the settings page edits `config.yaml`'s `mixed-port` and the
/// renderer follows it (`render/mod.rs`), so that is the port the proxy must
/// point at.
pub fn mixed_port(store: &Config) -> u16 {
    store.clash_snapshot().get_client_info().mixed_port
}

/// The target passed to `sysproxy` for one side of the switch.
pub fn proxy_for(port: u16, bypass: &str, enable: bool) -> Sysproxy {
    Sysproxy {
        host: PROXY_HOST.into(),
        port,
        bypass: bypass.into(),
        enable,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProxyMode {
    Global,
    Pac,
}

fn mode_for(verge: &IVerge) -> ProxyMode {
    if verge.proxy_auto_config.unwrap_or(false) {
        ProxyMode::Pac
    } else {
        ProxyMode::Global
    }
}

fn parse_mode(mode: &str) -> Result<ProxyMode, String> {
    match mode {
        "global" => Ok(ProxyMode::Global),
        "pac" => Ok(ProxyMode::Pac),
        other => Err(format!(
            "unknown system proxy mode `{other}`: expected `global` or `pac`"
        )),
    }
}

/// One OS proxy write: the port, bypass list, mode and the loopback PAC URL
/// when PAC mode is enabled.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProxyRequest {
    port: u16,
    bypass: String,
    mode: ProxyMode,
    enable: bool,
    pac_url: Option<String>,
}

/// Upstream's PAC script default plus `IVerge.pac_file_content` overrides, with
/// the mixed port and proxy host filled in.
fn render_pac(verge: &IVerge, port: u16) -> String {
    let template = verge.pac_file_content.as_deref().unwrap_or(DEFAULT_PAC);
    let host = verge
        .proxy_host
        .as_deref()
        .filter(|host| !host.is_empty())
        .unwrap_or(PROXY_HOST);
    template
        .replace("%proxy_host%", host)
        .replace("%mixed-port%", &port.to_string())
}

fn serve_pac(mut stream: TcpStream) {
    let mut buffer = [0u8; 2048];
    let count = stream.read(&mut buffer).unwrap_or(0);
    let request = String::from_utf8_lossy(&buffer[..count]);
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("");
    let is_pac = target == PAC_HTTP_PATH || target.starts_with(&format!("{PAC_HTTP_PATH}?"));
    let (status, content_type, body) = if is_pac {
        let body = PAC_CONTENT
            .read()
            .map(|content| content.clone())
            .unwrap_or_default();
        ("200 OK", PAC_CONTENT_TYPE, body)
    } else {
        (
            "404 Not Found",
            "text/plain; charset=utf-8",
            "not found".into(),
        )
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

/// Updates the served PAC script and starts the loopback HTTP endpoint once.
fn ensure_pac_server(content: &str) -> Result<String, String> {
    *PAC_CONTENT
        .write()
        .map_err(|_| "the PAC content lock is poisoned".to_string())? = content.to_owned();
    let cell = PAC_SERVER_URL.get_or_init(|| StdMutex::new(None));
    let mut guard = cell
        .lock()
        .map_err(|_| "the PAC server lock is poisoned".to_string())?;
    if let Some(url) = guard.as_ref() {
        return Ok(url.clone());
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|error| format!("could not start the local PAC server: {error}"))?;
    let addr = listener
        .local_addr()
        .map_err(|error| format!("could not read the PAC server address: {error}"))?;
    std::thread::Builder::new()
        .name("pac-server".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                serve_pac(stream);
            }
        })
        .map_err(|error| format!("could not spawn the PAC server thread: {error}"))?;
    let url = format!("http://{addr}{PAC_HTTP_PATH}");
    *guard = Some(url.clone());
    Ok(url)
}

/// Writes the rendered PAC script into the data directory and returns the
/// loopback URL the system should fetch it from.
fn prepare_pac(store: &Config, verge: &IVerge, port: u16) -> Result<String, String> {
    let content = render_pac(verge, port);
    let path = store.paths().home.join(PAC_FILE_NAME);
    io::save_bytes(&path, content.as_bytes())
        .map_err(|error| format!("could not write the PAC script: {error}"))?;
    ensure_pac_server(&content)
}

fn request_for(
    store: &Config,
    verge: &IVerge,
    port: u16,
    mode: ProxyMode,
    enable: bool,
) -> Result<ProxyRequest, String> {
    let pac_url = if enable && mode == ProxyMode::Pac {
        Some(prepare_pac(store, verge, port)?)
    } else {
        None
    };
    Ok(ProxyRequest {
        port,
        bypass: bypass_for(verge),
        mode,
        enable,
        pac_url,
    })
}

fn bypass_entries(value: &str) -> Vec<&str> {
    let mut entries: Vec<&str> = value
        .split(|c| matches!(c, ',' | ';'))
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect();
    entries.sort_unstable();
    entries.dedup();
    entries
}

fn same_bypass(left: &str, right: &str) -> bool {
    bypass_entries(left) == bypass_entries(right)
}

/// Applies the target and proves the OS state changed by reading it back.
fn apply_os_native(request: ProxyRequest) -> Result<(), String> {
    if !request.enable {
        let global = proxy_for(request.port, &request.bypass, false).set_system_proxy();
        let pac = Autoproxy {
            url: String::new(),
            enable: false,
        }
        .set_auto_proxy();
        if let Err(error) = global {
            return Err(format!("could not clear the system proxy: {error}"));
        }
        if let Err(error) = pac {
            return Err(format!("could not clear the PAC proxy: {error}"));
        }
        return verify_os(&request);
    }

    match request.mode {
        ProxyMode::Global => {
            // Disabling PAC first matches upstream's step order and clears the
            // WinINET proxy flags on Windows before the manual proxy writes.
            Autoproxy {
                url: String::new(),
                enable: false,
            }
            .set_auto_proxy()
            .map_err(|error| format!("could not clear the PAC proxy: {error}"))?;
            proxy_for(request.port, &request.bypass, true)
                .set_system_proxy()
                .map_err(|error| format!("could not set the system proxy: {error}"))?;
        }
        ProxyMode::Pac => {
            proxy_for(request.port, &request.bypass, false)
                .set_system_proxy()
                .map_err(|error| format!("could not clear the global proxy: {error}"))?;
            let url = request.pac_url.clone().unwrap_or_default();
            Autoproxy { url, enable: true }
                .set_auto_proxy()
                .map_err(|error| format!("could not set the PAC proxy: {error}"))?;
        }
    }
    verify_os(&request)
}

fn verify_os(request: &ProxyRequest) -> Result<(), String> {
    let actual = Sysproxy::get_system_proxy().map_err(|error| {
        format!("the system proxy was written but could not be read back: {error}")
    })?;
    let auto = Autoproxy::get_auto_proxy().map_err(|error| {
        format!("the PAC proxy was written but could not be read back: {error}")
    })?;

    if !request.enable {
        if actual.enable || auto.enable {
            return Err(format!(
                "the system proxy did not clear: read back global={} pac={} url={}",
                actual.enable, auto.enable, auto.url
            ));
        }
        return Ok(());
    }

    match request.mode {
        ProxyMode::Pac => {
            let wanted = request.pac_url.as_deref().unwrap_or("");
            if !auto.enable || auto.url != wanted || actual.enable {
                return Err(format!(
                    "the PAC proxy did not change: wanted enable=true url={wanted}, read back pac={} url={} global={}",
                    auto.enable, auto.url, actual.enable
                ));
            }
        }
        ProxyMode::Global => {
            if !actual.enable
                || actual.host != PROXY_HOST
                || actual.port != request.port
                || !same_bypass(&actual.bypass, &request.bypass)
                || auto.enable
            {
                return Err(format!(
                    "the system proxy did not change: wanted enable=true host={PROXY_HOST} port={} bypass={}, read back enable={} host={} port={} bypass={} pac={}",
                    request.port,
                    request.bypass,
                    actual.enable,
                    actual.host,
                    actual.port,
                    actual.bypass,
                    auto.enable
                ));
            }
        }
    }
    Ok(())
}

async fn apply_os(request: ProxyRequest) -> Result<(), String> {
    let _guard = PROXY_LOCK.lock().await;
    tokio::task::spawn_blocking(move || apply_os_native(request))
        .await
        .map_err(|error| format!("the system proxy task did not finish: {error}"))?
}

/// Flips the switch: write the OS proxy first, then `verge.yaml`, and put the
/// OS back if the save fails.
async fn set_enabled_using<F, Fut>(store: &Config, enabled: bool, apply: F) -> Result<(), String>
where
    F: Fn(ProxyRequest) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    let previous = verge.enable_system_proxy.unwrap_or(false);
    let port = mixed_port(store);
    let mode = mode_for(&verge);
    let request = request_for(store, &verge, port, mode, enabled)?;

    apply(request).await?;

    let patch = IVerge {
        enable_system_proxy: Some(enabled),
        ..Default::default()
    };
    if let Err(error) = store.patch_verge(&patch).await {
        if let Ok(rollback) = request_for(store, &verge, port, mode, previous) {
            let _ = apply(rollback).await;
        }
        return Err(error);
    }
    Ok(())
}

pub async fn enable(store: &Config, enabled: bool) -> Result<(), String> {
    set_enabled_using(store, enabled, apply_os).await
}

/// Switches between the manual global proxy and PAC, re-applying the enabled
/// system proxy and rolling the OS back if persisting the new mode fails.
async fn set_mode_using<F, Fut>(store: &Config, mode: ProxyMode, apply: F) -> Result<(), String>
where
    F: Fn(ProxyRequest) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    let previous = mode_for(&verge);
    let enabled = verge.enable_system_proxy.unwrap_or(false);
    let port = mixed_port(store);

    if enabled {
        let request = request_for(store, &verge, port, mode, true)?;
        apply(request).await?;
    }

    let patch = IVerge {
        proxy_auto_config: Some(mode == ProxyMode::Pac),
        ..Default::default()
    };
    if let Err(error) = store.patch_verge(&patch).await {
        if enabled && let Ok(rollback) = request_for(store, &verge, port, previous, true) {
            let _ = apply(rollback).await;
        }
        return Err(error);
    }
    Ok(())
}

pub async fn set_mode(store: &Config, mode: &str) -> Result<(), String> {
    let mode = parse_mode(mode)?;
    set_mode_using(store, mode, apply_os).await
}

/// Saves the bypass list and re-applies an enabled system proxy with it.
async fn set_bypass_using<F, Fut>(
    store: &Config,
    use_default: bool,
    bypass: &str,
    apply: F,
) -> Result<(), String>
where
    F: Fn(ProxyRequest) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    let normalized = normalize_bypass(bypass);
    let enabled = verge.enable_system_proxy.unwrap_or(false);
    let port = mixed_port(store);
    let mode = mode_for(&verge);

    if enabled {
        let mut updated = verge.clone();
        updated.use_default_bypass = Some(use_default);
        updated.system_proxy_bypass = Some(normalized.clone());
        let request = request_for(store, &updated, port, mode, true)?;
        apply(request).await?;
    }

    let patch = IVerge {
        use_default_bypass: Some(use_default),
        system_proxy_bypass: Some(normalized),
        ..Default::default()
    };
    if let Err(error) = store.patch_verge(&patch).await {
        if enabled && let Ok(rollback) = request_for(store, &verge, port, mode, true) {
            let _ = apply(rollback).await;
        }
        return Err(error);
    }
    Ok(())
}

pub async fn set_bypass(store: &Config, use_default: bool, bypass: &str) -> Result<(), String> {
    set_bypass_using(store, use_default, bypass, apply_os).await
}

/// Re-points an enabled system proxy after the core's mixed port or the PAC
/// script changed.
async fn sync_using<F, Fut>(store: &Config, apply: F) -> Result<(), String>
where
    F: Fn(ProxyRequest) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    if !verge.enable_system_proxy.unwrap_or(false) {
        return Ok(());
    }
    let mode = mode_for(&verge);
    let request = request_for(store, &verge, mixed_port(store), mode, true)?;
    apply(request).await
}

/// Called after `config.yaml` changes its `mixed-port`: keeps the OS proxy
/// pointing at the port the core will bind. A disabled switch is left alone.
pub async fn sync_system_proxy(store: &Config) -> Result<(), String> {
    sync_using(store, apply_os).await
}

/// Upstream's guard interval (`proxy_guard_duration`), at least one second.
pub fn guard_interval(store: &Config) -> Duration {
    let seconds = store
        .verge_snapshot()
        .proxy_guard_duration
        .unwrap_or(30)
        .max(1);
    Duration::from_secs(seconds)
}

/// The guard only rewrites the OS proxy while both switches are on.
fn guard_enabled(store: &Config) -> bool {
    let verge = store.verge_snapshot();
    verge.enable_system_proxy.unwrap_or(false) && verge.enable_proxy_guard.unwrap_or(false)
}

/// Re-applies the system proxy once, if the guard is active. Returns whether
/// the OS was touched. The applier is a parameter so tests can record calls.
async fn reapply_guard_with<F, Fut>(store: &Config, apply: F) -> Result<bool, String>
where
    F: Fn(ProxyRequest) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let verge = store.verge_snapshot();
    if !verge.enable_system_proxy.unwrap_or(false) || !verge.enable_proxy_guard.unwrap_or(false) {
        return Ok(false);
    }
    let mode = mode_for(&verge);
    let request = request_for(store, &verge, mixed_port(store), mode, true)?;
    apply(request).await?;
    Ok(true)
}

/// The timer loop: applies at once when both switches are on, then every
/// `proxy_guard_duration` seconds, waking early when the settings change.
async fn guard_loop_with<F, Fut>(store: &'static Config, wake: Arc<Notify>, apply: F)
where
    F: Fn(ProxyRequest) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    loop {
        if guard_enabled(store) {
            if let Err(error) = reapply_guard_with(store, &apply).await {
                eprintln!("proxy guard: {error}");
            }
            tokio::select! {
                _ = tokio::time::sleep(guard_interval(store)) => {}
                _ = wake.notified() => {}
            }
        } else {
            wake.notified().await;
        }
    }
}

static GUARD_STARTED: AtomicBool = AtomicBool::new(false);
static GUARD_WAKE: OnceLock<Arc<Notify>> = OnceLock::new();

/// Starts the background guard once per process on its own runtime thread.
/// Called when the shell mounts; it does not need the UI reactive runtime.
pub fn start_proxy_guard() {
    if GUARD_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let wake = GUARD_WAKE.get_or_init(|| Arc::new(Notify::new())).clone();
    let store = crate::store::config();
    let spawned = std::thread::Builder::new()
        .name("proxy-guard".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                eprintln!("proxy guard: could not build its runtime");
                return;
            };
            runtime.block_on(guard_loop_with(store, wake, apply_os));
        });
    if let Err(error) = spawned {
        GUARD_STARTED.store(false, Ordering::SeqCst);
        eprintln!("proxy guard: could not start its thread: {error}");
    }
}

/// Wakes the guard task after `verge.yaml` changed so a new interval or a
/// switched-off guard takes effect at once.
pub fn wake_proxy_guard() {
    if let Some(wake) = GUARD_WAKE.get() {
        wake.notify_one();
    }
}

pub async fn enable_system_proxy(enabled: bool) -> Result<(), String> {
    let result = enable(crate::store::config(), enabled).await;
    if result.is_ok() {
        wake_proxy_guard();
    }
    result
}

pub async fn set_system_proxy_mode(mode: String) -> Result<(), String> {
    let result = set_mode(crate::store::config(), &mode).await;
    if result.is_ok() {
        wake_proxy_guard();
    }
    result
}

pub async fn set_system_proxy_bypass(use_default: bool, bypass: String) -> Result<(), String> {
    let result = set_bypass(crate::store::config(), use_default, &bypass).await;
    if result.is_ok() {
        wake_proxy_guard();
    }
    result
}

pub fn system_proxy_default_bypass() -> String {
    default_bypass().to_owned()
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::path::Path;
    use std::sync::{Arc, Mutex as StdMutex};

    use super::{
        DEFAULT_BYPASS, ProxyMode, ProxyRequest, bypass_for, format_bypass, guard_interval,
        mixed_port, normalize_bypass, reapply_guard_with, sync_using,
    };
    use crate::store::{Config, Paths, ensure_defaults, io, verge::IVerge};
    use sysproxy::{Autoproxy, Sysproxy};

    fn store_at(tmp: &Path) -> Config {
        let paths = Paths::at(tmp);
        ensure_defaults(&paths).expect("the first launch creates its files");
        Config::at(paths)
    }

    fn read_verge(store: &Config) -> IVerge {
        io::read_yaml(&store.paths().verge()).expect("verge.yaml parses")
    }

    fn recorded(request: &ProxyRequest) -> (u16, String, bool, ProxyMode) {
        (
            request.port,
            request.bypass.clone(),
            request.enable,
            request.mode,
        )
    }

    #[test]
    fn the_bypass_list_follows_the_verge_settings_like_upstream() {
        assert_eq!(format_bypass(true, ""), DEFAULT_BYPASS);
        assert_eq!(format_bypass(false, ""), DEFAULT_BYPASS);
        assert_eq!(
            format_bypass(true, "corp.local"),
            format!("{DEFAULT_BYPASS}{}", super::BYPASS_SEPARATOR) + "corp.local"
        );
        assert_eq!(format_bypass(false, "corp.local"), "corp.local");
        assert_eq!(
            normalize_bypass(" corp.local,\n example.org ;;  "),
            format!("corp.local{}example.org", super::BYPASS_SEPARATOR)
        );

        let mut verge = IVerge::default();
        verge.use_default_bypass = Some(true);
        verge.system_proxy_bypass = Some("corp.local".into());
        assert_eq!(
            bypass_for(&verge),
            format!("{DEFAULT_BYPASS}{}", super::BYPASS_SEPARATOR) + "corp.local"
        );
    }

    #[tokio::test]
    async fn toggling_applies_the_configured_port_bypass_and_writes_verge() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        let _ = store
            .patch_verge(&IVerge {
                use_default_bypass: Some(false),
                system_proxy_bypass: Some("corp.local".into()),
                ..Default::default()
            })
            .await
            .expect("the bypass patch is saved");

        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = {
            let calls = Arc::clone(&calls);
            move |request: ProxyRequest| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push(recorded(&request));
                    Ok::<(), String>(())
                }
            }
        };

        super::set_enabled_using(&store, true, &record)
            .await
            .expect("the proxy switch turns on");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            &[(7897, "corp.local".to_string(), true, ProxyMode::Global)]
        );
        assert_eq!(read_verge(&store).enable_system_proxy, Some(true));

        super::set_enabled_using(&store, false, &record)
            .await
            .expect("the proxy switch turns off");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            &[
                (7897, "corp.local".to_string(), true, ProxyMode::Global),
                (7897, "corp.local".to_string(), false, ProxyMode::Global),
            ]
        );
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));
    }

    #[tokio::test]
    async fn a_failed_os_write_leaves_verge_unchanged() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());

        let error = super::set_enabled_using(&store, true, |_request| async {
            Err("no session bus".to_string())
        })
        .await
        .expect_err("the failure is reported");
        assert!(error.contains("session bus"), "{error}");
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));
    }

    #[tokio::test]
    async fn a_port_change_repoints_an_enabled_proxy_and_skips_a_disabled_one() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                ..Default::default()
            })
            .await
            .expect("the switch is saved on");

        let mut clash = io::read_mapping(&paths.clash()).expect("config.yaml parses");
        clash.insert("mixed-port".into(), 7891u64.into());
        io::save_yaml(&paths.clash(), &clash, Some("# Generated by Clash Verge"))
            .expect("the port is saved");
        store.reload().expect("the store reloads");
        assert_eq!(mixed_port(&store), 7891);

        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = {
            let calls = Arc::clone(&calls);
            move |request: ProxyRequest| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push(recorded(&request));
                    Ok::<(), String>(())
                }
            }
        };
        sync_using(&store, &record).await.expect("the proxy syncs");
        assert_eq!(
            calls.lock().unwrap().last(),
            Some(&(7891, DEFAULT_BYPASS.to_string(), true, ProxyMode::Global))
        );

        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(false),
                ..Default::default()
            })
            .await
            .expect("the switch is saved off");
        let before = calls.lock().unwrap().len();
        sync_using(&store, &record)
            .await
            .expect("a disabled switch is left alone");
        assert_eq!(calls.lock().unwrap().len(), before);
    }

    #[tokio::test]
    async fn guard_interval_uses_upstream_default_and_clamps_to_one_second() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        assert_eq!(guard_interval(&store), std::time::Duration::from_secs(30));
        for (value, expected) in [(0u64, 1u64), (1, 1), (15, 15)] {
            store
                .patch_verge(&IVerge {
                    proxy_guard_duration: Some(value),
                    ..Default::default()
                })
                .await
                .expect("the duration is saved");
            assert_eq!(
                guard_interval(&store),
                std::time::Duration::from_secs(expected)
            );
        }
    }

    #[tokio::test]
    async fn guard_reapplies_only_when_both_switches_are_on() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = {
            let calls = Arc::clone(&calls);
            move |request: ProxyRequest| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push(recorded(&request));
                    Ok::<(), String>(())
                }
            }
        };

        for (system, guard, applies) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            store
                .patch_verge(&IVerge {
                    enable_system_proxy: Some(system),
                    enable_proxy_guard: Some(guard),
                    ..Default::default()
                })
                .await
                .expect("switches saved");
            let before = calls.lock().unwrap().len();
            let changed = reapply_guard_with(&store, &record)
                .await
                .expect("guard tick");
            assert_eq!(changed, applies);
            assert_eq!(calls.lock().unwrap().len(), before + usize::from(applies));
        }
        assert_eq!(
            calls.lock().unwrap().last(),
            Some(&(7897, DEFAULT_BYPASS.to_string(), true, ProxyMode::Global))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn guard_loop_reapplies_each_interval_and_stops_when_switched_off() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                enable_proxy_guard: Some(true),
                proxy_guard_duration: Some(2),
                ..Default::default()
            })
            .await
            .expect("guard on");
        let store: &'static Config = Box::leak(Box::new(store));
        let wake = Arc::new(tokio::sync::Notify::new());
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let handle = tokio::spawn(super::guard_loop_with(store, wake.clone(), {
            let calls = Arc::clone(&calls);
            move |request: ProxyRequest| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push(recorded(&request));
                    Ok::<(), String>(())
                }
            }
        }));
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(calls.lock().unwrap().len(), 1, "starts with one apply");

        tokio::time::advance(std::time::Duration::from_secs(2)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(calls.lock().unwrap().len(), 2, "ticks after the interval");

        store
            .patch_verge(&IVerge {
                enable_proxy_guard: Some(false),
                ..Default::default()
            })
            .await
            .expect("guard off");
        wake.notify_one();
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let after_off = calls.lock().unwrap().len();
        tokio::time::advance(std::time::Duration::from_secs(20)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert_eq!(calls.lock().unwrap().len(), after_off, "off stops rewrites");
        handle.abort();
    }

    #[tokio::test]
    async fn pac_mode_writes_the_script_and_serves_it_at_the_local_entry() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                proxy_auto_config: Some(false),
                pac_file_content: Some(
                    "function FindProxyForURL(url, host) { return \"PROXY %proxy_host%:%mixed-port%\"; }"
                        .into(),
                ),
                ..Default::default()
            })
            .await
            .expect("verge is saved");

        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = {
            let calls = Arc::clone(&calls);
            move |request: ProxyRequest| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push(request.clone());
                    Ok::<(), String>(())
                }
            }
        };
        super::set_mode_using(&store, ProxyMode::Pac, &record)
            .await
            .expect("the mode switches to PAC");

        let requests = calls.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].mode, ProxyMode::Pac);
        assert!(requests[0].enable);
        let url = requests[0].pac_url.clone().expect("a PAC URL");
        assert!(url.starts_with("http://127.0.0.1:"), "{url}");
        assert!(url.ends_with("/commands/pac"), "{url}");

        let script = std::fs::read_to_string(tmp.path().join("pac.js")).expect("pac.js written");
        assert_eq!(
            script,
            "function FindProxyForURL(url, host) { return \"PROXY 127.0.0.1:7897\"; }"
        );
        let body = fetch_pac(&url);
        assert!(body.contains("PROXY 127.0.0.1:7897"), "{body}");
        assert_eq!(read_verge(&store).proxy_auto_config, Some(true));
    }

    #[tokio::test]
    async fn switching_pac_mode_reapplies_the_enabled_proxy_and_keeps_verge_on_failure() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                proxy_auto_config: Some(false),
                ..Default::default()
            })
            .await
            .expect("verge is saved");
        let error = super::set_mode_using(&store, ProxyMode::Pac, |_request| async {
            Err("PAC write failed".to_string())
        })
        .await
        .expect_err("the failure is reported");
        assert!(error.contains("PAC write failed"), "{error}");
        assert_eq!(read_verge(&store).proxy_auto_config, Some(false));

        // With the system proxy off, switching only persists the mode.
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(false),
                ..Default::default()
            })
            .await
            .expect("verge is saved off");
        let called = Arc::new(StdMutex::new(false));
        let marker = Arc::clone(&called);
        super::set_mode_using(&store, ProxyMode::Pac, move |_request| {
            let marker = Arc::clone(&marker);
            async move {
                *marker.lock().unwrap() = true;
                Ok::<(), String>(())
            }
        })
        .await
        .expect("the mode is saved");
        assert!(!*called.lock().unwrap());
        assert_eq!(read_verge(&store).proxy_auto_config, Some(true));
    }

    #[tokio::test]
    async fn saving_bypass_reapplies_the_enabled_proxy_with_the_new_entries() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let store = store_at(tmp.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                use_default_bypass: Some(true),
                ..Default::default()
            })
            .await
            .expect("verge is saved");
        let calls = Arc::new(StdMutex::new(Vec::new()));
        let record = {
            let calls = Arc::clone(&calls);
            move |request: ProxyRequest| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.lock().unwrap().push(request.bypass);
                    Ok::<(), String>(())
                }
            }
        };
        super::set_bypass_using(&store, false, " corp.local,\n example.org ", &record)
            .await
            .expect("the bypass is saved");
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            &["corp.local,example.org".to_string()]
        );
        let verge = read_verge(&store);
        assert_eq!(verge.use_default_bypass, Some(false));
        assert_eq!(
            verge.system_proxy_bypass.as_deref(),
            Some("corp.local,example.org")
        );

        super::set_bypass_using(&store, true, "extra.local", &record)
            .await
            .expect("the default bypass is restored with an extra entry");
        assert_eq!(
            calls.lock().unwrap().last(),
            Some(&format!("{DEFAULT_BYPASS},extra.local"))
        );
    }

    struct EnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl EnvGuard {
        fn set(values: &[(&'static str, &str)]) -> Self {
            let names: Vec<&'static str> = values.iter().map(|(name, _)| *name).collect();
            let saved = names
                .into_iter()
                .map(|name| (name, std::env::var_os(name)))
                .collect();
            for (name, value) in values {
                unsafe { std::env::set_var(name, value) };
            }
            Self { saved }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (name, value) in &self.saved {
                unsafe {
                    match value {
                        Some(value) => std::env::set_var(name, value),
                        None => std::env::remove_var(name),
                    }
                }
            }
        }
    }

    fn gsettings_available() -> bool {
        std::process::Command::new("gsettings")
            .arg("--version")
            .output()
            .is_ok()
    }

    fn fetch_pac(url: &str) -> String {
        let address = url
            .trim_start_matches("http://")
            .split('/')
            .next()
            .expect("an authority");
        let mut stream =
            std::net::TcpStream::connect(address).expect("the local PAC server accepts");
        stream
            .write_all(
                b"GET /commands/pac HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            )
            .expect("the request is written");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .expect("the response is read");
        response
            .split_once("\r\n\r\n")
            .map(|(_, body)| body.to_owned())
            .unwrap_or(response)
    }

    #[tokio::test]
    async fn the_real_sysproxy_set_and_get_round_trip_in_an_isolated_gsettings_store() {
        if !gsettings_available() {
            eprintln!("gsettings is not installed; skipping the isolated system proxy round trip");
            return;
        }
        let _env_lock = crate::env_lock();
        let settings = tempfile::tempdir().expect("a temporary gsettings directory");
        let settings_home = settings.path().to_string_lossy().into_owned();
        let _env = EnvGuard::set(&[
            ("GSETTINGS_BACKEND", "keyfile"),
            ("XDG_CONFIG_HOME", settings_home.as_str()),
            ("XDG_CURRENT_DESKTOP", ""),
        ]);

        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        super::set_enabled_using(&store, true, super::apply_os)
            .await
            .expect("the system proxy is written");

        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the same gsettings store");
        assert!(read.enable, "the proxy switch reads back on: {read:?}");
        assert_eq!(read.host, "127.0.0.1");
        assert_eq!(read.port, 7897);
        assert_eq!(read.bypass, DEFAULT_BYPASS);
        assert_eq!(read_verge(&store).enable_system_proxy, Some(true));

        super::set_enabled_using(&store, false, super::apply_os)
            .await
            .expect("the system proxy is cleared");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the same gsettings store");
        assert!(!read.enable, "the proxy switch reads back off: {read:?}");
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));

        // The isolated store is a real gsettings keyfile, not a test double.
        let keyfile = settings.path().join("glib-2.0/settings/keyfile");
        let text = std::fs::read_to_string(&keyfile).expect("gsettings wrote its keyfile");
        assert!(
            text.contains("'manual'") || text.contains("'none'"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn the_real_pac_and_bypass_round_trip_in_an_isolated_gsettings_store() {
        if !gsettings_available() {
            eprintln!("gsettings is not installed; skipping the isolated PAC round trip");
            return;
        }
        let _env_lock = crate::env_lock();
        let settings = tempfile::tempdir().expect("a temporary gsettings directory");
        let settings_home = settings.path().to_string_lossy().into_owned();
        let _env = EnvGuard::set(&[
            ("GSETTINGS_BACKEND", "keyfile"),
            ("XDG_CONFIG_HOME", settings_home.as_str()),
            ("XDG_CURRENT_DESKTOP", ""),
        ]);

        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        store
            .patch_verge(&IVerge {
                enable_system_proxy: Some(true),
                proxy_auto_config: Some(true),
                ..Default::default()
            })
            .await
            .expect("verge is saved");
        super::set_mode(&store, "pac")
            .await
            .expect("PAC mode applies to the isolated store");

        let auto = Autoproxy::get_auto_proxy().expect("autoproxy reads back");
        assert!(auto.enable, "PAC reads back on: {auto:?}");
        assert!(auto.url.starts_with("http://127.0.0.1:"), "{auto:?}");
        assert!(auto.url.ends_with("/commands/pac"), "{auto:?}");
        assert_eq!(fetch_pac(&auto.url).lines().count(), 3);
        assert!(
            !Sysproxy::get_system_proxy()
                .expect("sysproxy reads back")
                .enable,
            "the global proxy is off in PAC mode"
        );

        super::set_mode(&store, "global")
            .await
            .expect("global mode applies");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads back");
        assert!(read.enable, "global proxy reads back on: {read:?}");
        assert_eq!(read.host, "127.0.0.1");
        assert_eq!(read.port, 7897);
        assert!(
            !Autoproxy::get_auto_proxy()
                .expect("autoproxy reads back")
                .enable
        );

        super::set_bypass(&store, false, "corp.local\nexample.org")
            .await
            .expect("the bypass list applies");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads back");
        assert_eq!(read.bypass, "corp.local,example.org");
        assert_eq!(
            read_verge(&store).system_proxy_bypass.as_deref(),
            Some("corp.local,example.org")
        );

        super::set_enabled_using(&store, false, super::apply_os)
            .await
            .expect("the proxy is cleared");
        assert!(
            !Sysproxy::get_system_proxy()
                .expect("sysproxy reads back")
                .enable
        );
        assert!(
            !Autoproxy::get_auto_proxy()
                .expect("autoproxy reads back")
                .enable
        );
    }

    /// Run explicitly under an isolated D-Bus session and `HOME`:
    /// `dbus-run-session -- env HOME=$tmp XDG_CONFIG_HOME=$tmp/config PATH=/usr/bin:... cargo test ... -- --ignored`
    #[cfg(target_os = "linux")]
    #[tokio::test]
    #[ignore = "writes the live gsettings/dconf session; run only inside dbus-run-session with a private HOME"]
    async fn the_live_dconf_session_round_trip_reads_back_through_sysproxy() {
        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        super::set_enabled_using(&store, true, super::apply_os)
            .await
            .expect("the system proxy is written to the live session");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the live session back");
        eprintln!("live sysproxy readback after enable: {read:?}");
        assert!(read.enable, "the live session reads the proxy on: {read:?}");
        assert_eq!(read.host, "127.0.0.1");
        assert_eq!(read.port, 7897);
        assert_eq!(read.bypass, DEFAULT_BYPASS);
        assert_eq!(read_verge(&store).enable_system_proxy, Some(true));

        store
            .patch_verge(&IVerge {
                proxy_auto_config: Some(true),
                ..Default::default()
            })
            .await
            .expect("PAC mode is saved");
        super::set_mode(&store, "pac")
            .await
            .expect("PAC mode is written to the live session");
        let auto = Autoproxy::get_auto_proxy().expect("autoproxy reads the live session back");
        eprintln!("live autoproxy readback after PAC mode: {auto:?}");
        assert!(auto.enable, "the live session reads PAC on: {auto:?}");
        assert!(auto.url.starts_with("http://127.0.0.1:"), "{auto:?}");
        assert!(
            !Sysproxy::get_system_proxy()
                .expect("sysproxy reads back")
                .enable
        );

        super::set_bypass(&store, false, "corp.local\nexample.org")
            .await
            .expect("the bypass list is written to the live session");
        super::set_mode(&store, "global")
            .await
            .expect("global mode is written to the live session");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the live session back");
        eprintln!("live sysproxy readback with custom bypass: {read:?}");
        assert!(read.enable);
        assert_eq!(read.bypass, "corp.local,example.org");

        super::set_enabled_using(&store, false, super::apply_os)
            .await
            .expect("the system proxy is cleared from the live session");
        let read = Sysproxy::get_system_proxy().expect("sysproxy reads the live session back");
        let auto = Autoproxy::get_auto_proxy().expect("autoproxy reads the live session back");
        eprintln!("live sysproxy readback after disable: global={read:?} pac={auto:?}");
        assert!(
            !read.enable,
            "the live session reads the proxy off: {read:?}"
        );
        assert!(!auto.enable);
        assert_eq!(read_verge(&store).enable_system_proxy, Some(false));
    }
}
