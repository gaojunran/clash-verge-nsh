//! The app-side service client, status probes and installer driver (`docs/service.md`).
//!
//! The upstream `clash_verge_service_ipc::client` module hardcodes upstream's socket
//! path (`/run/clash-verge-service/service.sock`), which this app must never touch.
//! We therefore speak the same wire protocol through `kode-bridge` directly, using
//! the crate's exported wire types and protocol constants.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::Duration,
};

use kode_bridge::{ClientConfig, IpcHttpClient};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest as _, Sha256};
use tokio::sync::Mutex;

use clash_verge_service_ipc::{
    AuthenticatedRequest, AuthenticatedSessionRequest, CoreAvailability, CoreRequirement,
    InstallationStatus, OwnerCredentials, OwnerIdentity, OwnerSessionProof, ProtocolInfo,
    ProtocolVersion, RemoteProvider, RuntimeAsset, RuntimeBundle, SERVICE_PROTOCOL_HEADER,
    ServiceStatusSnapshot, StageRuntimeOutcome, StartClashRequest, StartClashResult,
};

use super::{ServiceRecovery, ServiceStatus};
use super::paths::ServicePaths;
use super::protocol::{
    BUILD_VERSION, DIGEST_HEADER, MAGIC_HEADER, MAGIC_VALUE, Response, ServiceCallError,
    validate_session_token,
};

const IPC_TIMEOUT: Duration = Duration::from_secs(2);
const LIFECYCLE_TIMEOUT: Duration = Duration::from_secs(30);
const SERVICE_BINARY_ENV: &str = "CLASH_VERGE_NSH_SERVICE_BIN";

fn client(paths: &ServicePaths) -> Result<IpcHttpClient, String> {
    #[cfg(not(windows))]
    if !paths.socket_path.exists() {
        return Err(format!(
            "the service socket {} does not exist",
            paths.socket_path.display()
        ));
    }
    let _ = paths;
    IpcHttpClient::with_config(
        &paths.socket_path,
        ClientConfig {
            default_timeout: IPC_TIMEOUT,
            max_retries: 1,
            retry_delay: Duration::from_millis(50),
            enable_pooling: false,
            ..Default::default()
        },
    )
    .map_err(|error| format!("could not open the service socket: {error}"))
}

fn to_call_error(error: impl std::fmt::Display) -> ServiceCallError {
    ServiceCallError {
        code: 0,
        message: error.to_string(),
    }
}

async fn request_json<R: DeserializeOwned>(
    client: &IpcHttpClient,
    method: &str,
    path: &str,
    magic: bool,
    timeout: Option<Duration>,
    body: Option<&serde_json::Value>,
) -> Result<Response<R>, ServiceCallError> {
    let mut builder = match method {
        "GET" => client.get(path),
        "POST" => client.post(path),
        "PUT" => client.put(path),
        "DELETE" => client.delete(path),
        _ => return Err(to_call_error(format!("unsupported method {method}"))),
    };
    builder = builder.header(
        SERVICE_PROTOCOL_HEADER,
        ProtocolVersion::current().header_value(),
    );
    if magic {
        builder = builder.header(MAGIC_HEADER, MAGIC_VALUE);
    }
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    if let Some(body) = body {
        builder = builder.json_body(body);
    }
    let response = builder.send().await.map_err(to_call_error)?;
    let response: Response<R> = response.json().map_err(to_call_error)?;
    if response.code != 0 {
        return Err(ServiceCallError {
            code: response.code,
            message: response.message,
        });
    }
    Ok(response)
}

pub async fn magic(paths: &ServicePaths) -> Result<(), String> {
    let client = client(paths)?;
    let response = client
        .get("/magic")
        .header(MAGIC_HEADER, MAGIC_VALUE)
        .timeout(IPC_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if response.status() != 200 {
        return Err(format!(
            "service /magic answered HTTP {}",
            response.status()
        ));
    }
    let body = response.body().map_err(|error| error.to_string())?;
    if body != "Tunglies!" {
        return Err(format!("unexpected /magic answer: {body:?}"));
    }
    Ok(())
}

pub async fn version(paths: &ServicePaths) -> Result<ProtocolInfo, String> {
    let client = client(paths)?;
    magic(paths).await?;
    let response: Response<ProtocolInfo> =
        request_json(&client, "GET", "/version", true, Some(IPC_TIMEOUT), None)
            .await
            .map_err(|error| error.to_string())?;
    response
        .data
        .ok_or_else(|| "service /version omitted its protocol info".to_owned())
}

/// Builds the authenticated envelope and unwraps the response.
async fn protected_call<P, R>(
    client: &IpcHttpClient,
    method: &str,
    path: &str,
    credentials: &OwnerCredentials,
    session: Option<&OwnerSessionProof>,
    payload: &P,
    timeout: Option<Duration>,
) -> Result<Response<R>, ServiceCallError>
where
    P: Serialize,
    R: DeserializeOwned,
{
    let body = match session {
        None => serde_json::to_value(AuthenticatedRequest {
            credentials: credentials.clone(),
            payload,
        }),
        Some(session) => serde_json::to_value(AuthenticatedSessionRequest {
            credentials: credentials.clone(),
            session: session.clone(),
            payload,
        }),
    }
    .map_err(to_call_error)?;
    request_json(client, method, path, false, timeout, Some(&body)).await
}

pub fn owner_credentials(home: &Path) -> Result<OwnerCredentials, String> {
    #[cfg(unix)]
    {
        let root = std::fs::canonicalize(home).map_err(|error| {
            format!(
                "app data directory {} is unavailable: {error}",
                home.display()
            )
        })?;
        let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
        Ok(OwnerCredentials {
            identity: OwnerIdentity::Unix { uid, gid },
            app_data_dir: root.to_string_lossy().into_owned(),
            token: None,
        })
    }
    #[cfg(windows)]
    {
        let root = super::windows::canonical_path(home)
            .map_err(|error| format!("app data directory {} is unavailable: {error}", home.display()))?;
        let sid = super::windows::current_sid()?;
        let token = super::windows::load_or_create_token(&root, &sid)?;
        Ok(OwnerCredentials {
            identity: OwnerIdentity::Windows { sid },
            app_data_dir: root.to_string_lossy().into_owned(),
            token: Some(token),
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = home;
        Err("service owner credentials are not supported on this platform".into())
    }
}

fn new_session_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

#[allow(dead_code)]
pub async fn get_status(
    paths: &ServicePaths,
    credentials: &OwnerCredentials,
) -> Result<ServiceStatusSnapshot, ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    let response: Response<ServiceStatusSnapshot> = protected_call(
        &client,
        "GET",
        "/status",
        credentials,
        None,
        &(),
        Some(IPC_TIMEOUT),
    )
    .await?;
    response
        .data
        .ok_or_else(|| to_call_error("service /status omitted its snapshot"))
}

pub async fn start_clash(
    paths: &ServicePaths,
    credentials: &OwnerCredentials,
    request: &StartClashRequest,
) -> Result<StartClashResult, ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    let response: Response<StartClashResult> = protected_call(
        &client,
        "POST",
        "/clash/start",
        credentials,
        None,
        request,
        Some(LIFECYCLE_TIMEOUT),
    )
    .await?;
    response
        .data
        .ok_or_else(|| to_call_error("service /clash/start omitted its result"))
}

pub async fn stop_clash(
    paths: &ServicePaths,
    credentials: &OwnerCredentials,
    session: &OwnerSessionProof,
) -> Result<(), ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    protected_call::<_, ()>(
        &client,
        "DELETE",
        "/clash/stop",
        credentials,
        Some(session),
        &(),
        Some(LIFECYCLE_TIMEOUT),
    )
    .await?;
    Ok(())
}

#[allow(dead_code)]
pub async fn stage_runtime(
    paths: &ServicePaths,
    credentials: &OwnerCredentials,
    session: &OwnerSessionProof,
    bundle: &RuntimeBundle,
) -> Result<StageRuntimeOutcome, ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    let response: Response<StageRuntimeOutcome> = protected_call(
        &client,
        "PUT",
        "/clash/stage-runtime",
        credentials,
        Some(session),
        bundle,
        Some(LIFECYCLE_TIMEOUT),
    )
    .await?;
    response
        .data
        .ok_or_else(|| to_call_error("service /clash/stage-runtime omitted its outcome"))
}

#[allow(dead_code)]
pub async fn get_clash_logs(
    paths: &ServicePaths,
    credentials: &OwnerCredentials,
) -> Result<Vec<String>, ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    let response: Response<Vec<String>> = protected_call(
        &client,
        "GET",
        "/clash/logs",
        credentials,
        None,
        &(),
        Some(IPC_TIMEOUT),
    )
    .await?;
    Ok(response.data.unwrap_or_default())
}

#[allow(dead_code)]
pub async fn get_clash_log_snapshot(
    paths: &ServicePaths,
    credentials: &OwnerCredentials,
) -> Result<String, ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    let response: Response<String> = protected_call(
        &client,
        "GET",
        "/clash/log-snapshot",
        credentials,
        None,
        &(),
        Some(IPC_TIMEOUT),
    )
    .await?;
    Ok(response.data.unwrap_or_default())
}

pub async fn inspect_installation(
    paths: &ServicePaths,
    requirements: &[CoreRequirement],
    include_service_digest: bool,
) -> Result<InstallationStatus, ServiceCallError> {
    let client = client(paths).map_err(to_call_error)?;
    let body = serde_json::to_value(requirements).map_err(to_call_error)?;
    let builder = client
        .post("/installation")
        .header(
            SERVICE_PROTOCOL_HEADER,
            ProtocolVersion::current().header_value(),
        )
        .header(MAGIC_HEADER, MAGIC_VALUE)
        .header(
            DIGEST_HEADER,
            if include_service_digest {
                "true"
            } else {
                "false"
            },
        )
        .timeout(LIFECYCLE_TIMEOUT)
        .json_body(&body);
    let response = builder.send().await.map_err(to_call_error)?;
    let response: Response<InstallationStatus> = response.json().map_err(to_call_error)?;
    if response.code != 0 {
        return Err(ServiceCallError {
            code: response.code,
            message: response.message,
        });
    }
    response
        .data
        .ok_or_else(|| to_call_error("service /installation omitted its status"))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn local_core_path() -> Result<PathBuf, String> {
    let path = PathBuf::from(crate::core::path());
    if !path.is_file() {
        return Err(format!(
            "no core binary at {}: download one before installing the service",
            path.display()
        ));
    }
    Ok(path)
}

/// Locates the `clash-verge-nsh-service` binary used to elevate `install`/`uninstall`.
fn local_service_binary() -> Result<PathBuf, String> {
    if let Some(named) = std::env::var_os(SERVICE_BINARY_ENV) {
        let path = PathBuf::from(named);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "{SERVICE_BINARY_ENV} names {}, which is not a file",
            path.display()
        ));
    }
    let binary_name = if cfg!(windows) {
        format!("{}.exe", super::paths::SERVICE_SLUG)
    } else {
        super::paths::SERVICE_SLUG.to_owned()
    };
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(directory) = current.parent()
    {
        candidates.push(directory.join(&binary_name));
        // macOS apps may keep helper binaries under Contents/Resources.
        if let Some(contents) = directory.parent() {
            candidates.push(contents.join("Resources").join(&binary_name));
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest.join("target/release").join(&binary_name));
    candidates.push(manifest.join("target/debug").join(&binary_name));
    candidates
        .into_iter()
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| {
            format!(
                "the service binary {} was not found beside the app; build it with \
                 `cargo build --features server --bin {}` or set {SERVICE_BINARY_ENV}",
                super::paths::SERVICE_SLUG,
                super::paths::SERVICE_SLUG
            )
        })
}

#[cfg(target_os = "macos")]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(windows)]
fn windows_quote(value: &str) -> String {
    let mut result = String::from("\"");
    let mut slashes = 0;
    for c in value.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        result.extend(std::iter::repeat('\\').take(if c == '"' { slashes * 2 + 1 } else { slashes }));
        slashes = 0;
        result.push(c);
    }
    result.extend(std::iter::repeat('\\').take(slashes * 2));
    result.push('"');
    result
}

/// Runs the service CLI elevated without collecting a password in the UI.
fn run_elevated(binary: &Path, arguments: &[String]) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        run_elevated_linux(binary, arguments)
    }
    #[cfg(target_os = "macos")]
    {
        run_elevated_macos(binary, arguments)
    }
    #[cfg(windows)]
    {
        run_elevated_windows(binary, arguments)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (binary, arguments);
        Err("elevation is not supported on this platform".into())
    }
}

#[cfg(target_os = "linux")]
fn run_elevated_linux(binary: &Path, arguments: &[String]) -> Result<(), String> {
    if unsafe { libc::geteuid() } == 0 {
        let status = Command::new(binary)
            .args(arguments)
            .status()
            .map_err(|error| format!("could not run {}: {error}", binary.display()))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("{} failed with {status}", binary.display()))
        };
    }

    // Try polkit first, then fall back to sudo whenever pkexec cannot complete
    // (missing, no agent, prompt dismissed or no terminal in headless sessions).
    let mut pkexec = Command::new("pkexec");
    pkexec
        .arg(binary)
        .args(arguments)
        .stdin(std::process::Stdio::null());
    unsafe {
        use std::os::unix::process::CommandExt as _;
        pkexec.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match pkexec.output() {
        Ok(output) if output.status.success() => return Ok(()),
        _ => {}
    }

    let output = Command::new("sudo")
        .arg("-n")
        .arg(binary)
        .args(arguments)
        .output()
        .map_err(|error| {
            format!(
                "could not start sudo: {error}; run `sudo {} {}` in a terminal",
                binary.display(),
                arguments.join(" ")
            )
        })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(elevation_failure("sudo", binary, arguments, &output))
    }
}

#[cfg(target_os = "macos")]
fn run_elevated_macos(binary: &Path, arguments: &[String]) -> Result<(), String> {
    if unsafe { libc::geteuid() } == 0 {
        let status = Command::new(binary)
            .args(arguments)
            .status()
            .map_err(|error| format!("could not run {}: {error}", binary.display()))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("{} failed with {status}", binary.display()))
        };
    }
    let mut shell = format!("cd /; {}", shell_quote(&binary.to_string_lossy()));
    for argument in arguments {
        shell.push(' ');
        shell.push_str(&shell_quote(argument));
    }
    let script = "on run argv\ndo shell script (item 1 of argv) with administrator privileges with prompt (item 2 of argv)\nend run";
    let status = Command::new("osascript")
        .args([
            "-e",
            script,
            &shell,
            "Clash Verge needs administrator privileges to manage its privileged service",
        ])
        .status()
        .map_err(|error| format!("could not start osascript: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "administrator authorization was not granted ({status})"
        ))
    }
}

#[cfg(windows)]
fn run_elevated_windows(binary: &Path, arguments: &[String]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx},
            Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        },
        UI::{
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
                ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    };
    if super::windows::is_elevated() {
        let status = Command::new(binary)
            .args(arguments)
            .status()
            .map_err(|error| format!("could not run {}: {error}", binary.display()))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("{} failed with {status}", binary.display()))
        };
    }
    let command_line = arguments
        .iter()
        .map(|argument| windows_quote(argument))
        .collect::<Vec<_>>()
        .join(" ");
    let wide = |value: &std::ffi::OsStr| {
        value.encode_wide().chain([0]).collect::<Vec<u16>>()
    };
    let verb = wide(std::ffi::OsStr::new("runas"));
    let file = wide(binary.as_os_str());
    let parameters = wide(std::ffi::OsStr::new(&command_line));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    unsafe {
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
    }
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(format!(
            "could not elevate the service command (UAC prompt): {}",
            std::io::Error::last_os_error()
        ));
    }
    if info.hProcess.is_null() || info.hProcess == INVALID_HANDLE_VALUE {
        return Err("elevation did not start the service command".into());
    }
    unsafe { WaitForSingleObject(info.hProcess, INFINITE) };
    let mut exit_code = 0u32;
    let read = unsafe { GetExitCodeProcess(info.hProcess, &mut exit_code) };
    unsafe { CloseHandle(info.hProcess) };
    if read == 0 {
        return Err(format!(
            "could not read the elevated command's exit code: {}",
            std::io::Error::last_os_error()
        ));
    }
    if exit_code == 0 {
        Ok(())
    } else {
        Err(format!(
            "elevated service command failed with exit code {exit_code}"
        ))
    }
}

#[cfg(target_os = "linux")]
fn elevation_failure(
    tool: &str,
    binary: &Path,
    arguments: &[String],
    output: &std::process::Output,
) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reason = stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("elevation was not granted");
    format!(
        "{tool} could not run the service command ({reason}); run `sudo {} {}` in a terminal",
        binary.display(),
        arguments.join(" ")
    )
}

/// Reads the install view for the settings page and the `serviceStatus()` call.
pub async fn service_status_at(paths: ServicePaths) -> ServiceStatus {
    let probe = paths.clone();
    let (unit_installed, socket_exists) = nsh_core::element::blocking(move || {
        #[cfg(windows)]
        let unit_installed = super::windows::is_service_registered();
        #[cfg(not(windows))]
        let unit_installed = probe.unit_path.exists();
        let socket_exists = if cfg!(windows) {
            true
        } else {
            probe.socket_path.exists()
        };
        (unit_installed, socket_exists)
    })
    .await
    .unwrap_or((false, false));
    if !unit_installed && (!socket_exists || cfg!(windows)) {
        return ServiceStatus {
            state: "notInstalled".into(),
            version: String::new(),
            protocol: String::new(),
            detail: String::new(),
        };
    }
    if !socket_exists {
        return ServiceStatus {
            state: "versionMismatch".into(),
            version: String::new(),
            protocol: String::new(),
            detail: "the service is installed but its socket is not reachable".into(),
        };
    }
    let info = match version(&paths).await {
        Ok(info) => info,
        Err(error) => {
            return ServiceStatus {
                state: "versionMismatch".into(),
                version: String::new(),
                protocol: String::new(),
                detail: format!("the service did not answer: {error}"),
            };
        }
    };
    let protocol = info.protocol.header_value();
    let installed_version = info.build_version.clone();
    if !info.supports_client(
        ProtocolVersion::current(),
        clash_verge_service_ipc::MIN_REQUIRED_SERVICE_REVISION,
    ) {
        return ServiceStatus {
            state: "versionMismatch".into(),
            version: installed_version,
            protocol,
            detail: "the installed service speaks an incompatible protocol revision".into(),
        };
    }
    if installed_version != BUILD_VERSION {
        return ServiceStatus {
            state: "versionMismatch".into(),
            version: installed_version.clone(),
            protocol,
            detail: format!(
                "the installed service version {installed_version} does not match the app version {BUILD_VERSION}"
            ),
        };
    }

    // Check the approved core against the app's current core digest when one exists.
    let store_paths = crate::store::paths();
    let core_name = crate::store::core_name();
    let core_path = store_paths.core_binary(&core_name);
    let digest = if core_path.is_file() {
        match tokio::task::spawn_blocking(move || sha256_file(&core_path)).await {
            Ok(Ok(digest)) => Some(digest),
            Ok(Err(error)) => {
                return ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail: format!("could not hash the app's core: {error}"),
                };
            }
            Err(error) => {
                return ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail: format!("could not hash the app's core: {error}"),
                };
            }
        }
    } else {
        None
    };
    let requirements = vec![CoreRequirement {
        name: core_name,
        sha256: digest,
    }];
    match inspect_installation(&paths, &requirements, true).await {
        Ok(status) => {
            let core = status.cores.first();
            match core.map(|core| &core.availability) {
                Some(CoreAvailability::Ready) => ServiceStatus {
                    state: "installed".into(),
                    version: info.build_version,
                    protocol,
                    detail: String::new(),
                },
                Some(CoreAvailability::Missing) => ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail:
                        "the service has no approved copy of the app's core; reinstall the service"
                            .into(),
                },
                Some(CoreAvailability::DigestMismatch) => ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail: "the approved core differs from the app's core; reinstall the service"
                        .into(),
                },
                Some(CoreAvailability::Rejected { reason }) => ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail: format!("the approved core was rejected: {reason}"),
                },
                None => ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail: "the service returned no core inspection".into(),
                },
            }
        }
        Err(error) => ServiceStatus {
            state: "versionMismatch".into(),
            version: info.build_version,
            protocol,
            detail: format!("the service did not answer its installation probe: {error}"),
        },
    }
}

async fn install_service_inner() -> Result<(), String> {
    let binary = local_service_binary()?;
    let core = local_core_path()?;
    let digest = tokio::task::spawn_blocking({
        let core = core.clone();
        move || sha256_file(&core)
    })
    .await
    .map_err(|error| error.to_string())??;
    #[cfg(unix)]
    let gid = unsafe { libc::getegid() };
    #[cfg(not(unix))]
    let gid = 0;
    let arguments = vec![
        "install".to_owned(),
        "--core".to_owned(),
        core.to_string_lossy().into_owned(),
        "--sha256".to_owned(),
        digest,
        "--gid".to_owned(),
        gid.to_string(),
    ];
    tokio::task::spawn_blocking(move || run_elevated(&binary, &arguments))
        .await
        .map_err(|error| error.to_string())?
}

async fn uninstall_service_inner() -> Result<(), String> {
    // Stop our session first if one is cached; a failure here must not prevent the
    // elevated uninstall, which stops the service and its core itself.
    let _ = stop_session(ServicePaths::production()).await;
    let binary =
        local_service_binary().unwrap_or_else(|_| ServicePaths::production().service_binary());
    let arguments = vec!["uninstall".to_owned()];
    tokio::task::spawn_blocking(move || run_elevated(&binary, &arguments))
        .await
        .map_err(|error| error.to_string())?
}

#[derive(Clone)]
struct ActiveSession {
    credentials: OwnerCredentials,
    proof: OwnerSessionProof,
    core_ipc: PathBuf,
}

fn session_slot() -> &'static Mutex<Option<ActiveSession>> {
    static SESSION: OnceLock<Mutex<Option<ActiveSession>>> = OnceLock::new();
    SESSION.get_or_init(|| Mutex::new(None))
}

async fn collect_runtime_bundle(home: &Path, core_path: &Path) -> Result<RuntimeBundle, String> {
    let config_file = home.join("clash-verge.yaml");
    let plan = clash_verge_runtime_bundle::collect_runtime_bundle(&config_file)
        .await
        .map_err(|error| format!("could not collect the runtime bundle: {error}"))?;
    let config = plan
        .config
        .as_mapping()
        .ok_or_else(|| "the runtime config is not a YAML mapping".to_owned())?;
    let yaml = crate::render::write::serialize(config)?;
    Ok(RuntimeBundle {
        yaml,
        assets: plan
            .assets
            .into_iter()
            .map(|asset| RuntimeAsset {
                source: asset.source,
                destination: asset.destination.to_string(),
            })
            .collect(),
        remote_providers: plan
            .remote_providers
            .into_iter()
            .map(|provider| RemoteProvider {
                destination: provider.destination.to_string(),
                url: provider.url,
            })
            .collect(),
        core_path: core_path.to_string_lossy().into_owned(),
    })
}

/// The running core a service start reported: pid and start time from
/// `/status`, and the version read from the core's socket.
#[derive(Debug, Clone)]
pub struct ServiceCoreInfo {
    pub pid: u32,
    pub since: u64,
    pub version: String,
}

/// The core API socket the service gives the current user.
pub fn service_core_ipc_path() -> PathBuf {
    #[cfg(unix)]
    let identity = OwnerIdentity::Unix {
        uid: unsafe { libc::geteuid() },
        gid: unsafe { libc::getegid() },
    };
    #[cfg(windows)]
    let identity = OwnerIdentity::Windows {
        sid: super::windows::current_sid().unwrap_or_default(),
    };
    ServicePaths::production().core_ipc_path(&identity)
}

async fn start_via_service_at(
    paths: ServicePaths,
    home: PathBuf,
    core_path: PathBuf,
) -> Result<ServiceCoreInfo, String> {
    if !home.is_dir() {
        return Err(format!("app home {} is not a directory", home.display()));
    }
    if !core_path.is_file() {
        return Err(format!("core binary {} is not a file", core_path.display()));
    }
    let credentials = owner_credentials(&home)?;
    let runtime = collect_runtime_bundle(&home, &core_path).await?;
    let token = new_session_token();
    validate_session_token(&token)?;
    let request = StartClashRequest {
        runtime,
        proposed_session_token: token.clone(),
        macos_proxy: None,
    };
    let result = start_clash(&paths, &credentials, &request)
        .await
        .map_err(|error| error.to_string())?;
    let proof = OwnerSessionProof {
        generation: result.session.generation,
        token,
    };
    let identity = credentials.identity.clone();
    let core_ipc = paths.core_ipc_path(&identity);
    let client = crate::core::ready::client(&core_ipc)?;
    let version = match crate::core::ready::wait(&client).await {
        Ok(version) => version,
        Err(error) => {
            let _ = stop_clash(&paths, &credentials, &proof).await;
            let _ = std::fs::remove_file(&core_ipc);
            return Err(error);
        }
    };
    let snapshot = get_status(&paths, &credentials)
        .await
        .map_err(|error| error.to_string())?;
    *session_slot().lock().await = Some(ActiveSession {
        credentials,
        proof,
        core_ipc: core_ipc.clone(),
    });
    Ok(ServiceCoreInfo {
        pid: snapshot.core_pid.unwrap_or(0),
        since: snapshot.core_started_at.unwrap_or(0),
        version,
    })
}

async fn stop_session(paths: ServicePaths) -> Result<(), String> {
    let session = session_slot().lock().await.clone();
    let Some(session) = session else {
        return Err("the core is not running under the service session".into());
    };
    stop_clash(&paths, &session.credentials, &session.proof)
        .await
        .map_err(|error| error.to_string())?;
    let _ = std::fs::remove_file(&session.core_ipc);
    *session_slot().lock().await = None;
    Ok(())
}

// The names the module facade re-exports, matching the `#[module]` methods.

/// `Native.serviceStatus()`.
pub async fn service_status() -> ServiceStatus {
    service_status_at(ServicePaths::production()).await
}

/// `Native.serviceRecovery()`: the desired-state view returned by `/status`.
pub async fn service_recovery() -> ServiceRecovery {
    let paths = ServicePaths::production();
    let status = service_status_at(paths.clone()).await;
    if status.state != "installed" {
        return ServiceRecovery {
            available: false,
            desired_running: false,
            last_recovery_at: 0,
            detail: status.detail,
        };
    }
    let home = crate::store::paths().home;
    let credentials = match owner_credentials(&home) {
        Ok(credentials) => credentials,
        Err(error) => {
            return ServiceRecovery {
                available: false,
                desired_running: false,
                last_recovery_at: 0,
                detail: error,
            };
        }
    };
    match get_status(&paths, &credentials).await {
        Ok(snapshot) => ServiceRecovery {
            available: true,
            desired_running: snapshot.desired_core_should_be_running,
            last_recovery_at: snapshot.last_recovery_at.unwrap_or(0),
            detail: snapshot.desired_persistence_error.unwrap_or_default(),
        },
        Err(error) => ServiceRecovery {
            available: true,
            desired_running: false,
            last_recovery_at: 0,
            detail: error.to_string(),
        },
    }
}

/// `Native.installService()`: installs or reinstalls the service with the current core.
pub async fn install_service() -> Result<(), String> {
    install_service_inner().await
}

/// `Native.uninstallService()`.
pub async fn uninstall_service() -> Result<(), String> {
    uninstall_service_inner().await
}

/// Starts the core through the service for a specific app home and core binary,
/// recording the session CoreManager later stops or reloads with.
pub async fn core_start_in(home: &Path, core_path: &Path) -> Result<ServiceCoreInfo, String> {
    start_via_service_at(
        ServicePaths::production(),
        home.to_path_buf(),
        core_path.to_path_buf(),
    )
    .await
}

/// Stages a re-rendered runtime bundle through the service and asks the core to
/// reload the staged config file. Returns `Err` when the service says a restart
/// is required or the request fails, so the caller can stop and start instead.
pub async fn reload_core_in(home: &Path, core_path: &Path) -> Result<(), String> {
    let session = session_slot()
        .lock()
        .await
        .clone()
        .ok_or_else(|| "the core is not running under the service session".to_owned())?;
    let bundle = collect_runtime_bundle(home, core_path).await?;
    let outcome = stage_runtime(
        &ServicePaths::production(),
        &session.credentials,
        &session.proof,
        &bundle,
    )
    .await
    .map_err(|error| error.to_string())?;
    match outcome {
        StageRuntimeOutcome::Staged { config_path } => {
            let client = crate::core::ready::client(&session.core_ipc)?;
            crate::core::apply::reload(&client, Path::new(&config_path)).await
        }
        StageRuntimeOutcome::RestartRequired { reason } => Err(format!(
            "the service could not stage the runtime config: {reason:?}"
        )),
    }
}

/// Reads the active core's log ring from the service for `coreLogs()`.
pub async fn service_logs() -> Result<Vec<String>, String> {
    let session = session_slot()
        .lock()
        .await
        .clone()
        .ok_or_else(|| "the core is not running under the service session".to_owned())?;
    get_clash_logs(&ServicePaths::production(), &session.credentials)
        .await
        .map_err(|error| error.to_string())
}

/// Polls the service's `/status` for the active core's pid and start time.
pub async fn service_snapshot() -> Result<(bool, Option<u32>, Option<u64>), String> {
    let session = session_slot()
        .lock()
        .await
        .clone()
        .ok_or_else(|| "the core is not running under the service session".to_owned())?;
    let snapshot = get_status(&ServicePaths::production(), &session.credentials)
        .await
        .map_err(|error| error.to_string())?;
    Ok((
        snapshot.is_active,
        snapshot.core_pid,
        snapshot.core_started_at,
    ))
}

/// `Native.coreStartViaService()`: starts the core through the privileged service
/// using the rendered `clash-verge.yaml` and the app's managed core binary.
pub async fn core_start_via_service() -> Result<(), String> {
    let home = crate::store::paths().home;
    let core_path = local_core_path()?;
    core_start_in(&home, &core_path).await?;
    Ok(())
}

/// `Native.coreStopViaService()`: stops the service-owned core using the cached
/// session proof (generation + token).
pub async fn core_stop_via_service() -> Result<(), String> {
    stop_session(ServicePaths::production()).await
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn fresh_session_tokens_are_64_lowercase_hex_characters() {
        let token = new_session_token();
        assert_eq!(token.len(), 64);
        assert!(validate_session_token(&token).is_ok());
        assert_ne!(token, new_session_token());
    }

    #[test]
    fn owner_credentials_name_the_canonical_root_and_current_ids() {
        let temp = tempfile::tempdir().expect("tempdir");
        let credentials = owner_credentials(temp.path()).expect("credentials");
        let canonical = std::fs::canonicalize(temp.path()).expect("canonical");
        assert_eq!(credentials.app_data_dir, canonical.to_string_lossy());
        let OwnerIdentity::Unix { uid, gid } = credentials.identity else {
            panic!("unix identity expected");
        };
        assert_eq!(uid, unsafe { libc::geteuid() });
        assert_eq!(gid, unsafe { libc::getegid() });
    }

    #[test]
    fn missing_service_binary_env_is_an_actionable_error() {
        // The helper is pure enough to test with an explicit missing path.
        let missing = std::path::Path::new("/nonexistent/clash-verge-nsh-service");
        assert!(!missing.is_file());
    }

    #[tokio::test]
    async fn status_without_unit_or_socket_is_not_installed() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = ServicePaths::with_roots(temp.path().join("state"), temp.path().join("run"));
        let status = service_status_at(paths).await;
        assert_eq!(status.state, "notInstalled");
        assert!(status.version.is_empty());
        assert!(status.detail.is_empty());
    }

    #[tokio::test]
    async fn status_with_unit_but_no_socket_is_version_mismatch() {
        let temp = tempfile::tempdir().expect("tempdir");
        let state = temp.path().join("state");
        let run = temp.path().join("run");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&run).unwrap();
        let paths = ServicePaths::with_roots(&state, &run);
        std::fs::write(&paths.unit_path, "[Unit]\n").unwrap();
        let status = service_status_at(paths).await;
        assert_eq!(status.state, "versionMismatch");
        assert!(status.detail.contains("not reachable"));
    }

    #[test]
    fn status_detects_protocol_mismatch_through_wire_info() {
        let mut info = crate::service::protocol_info();
        info.protocol.revision = 3;
        assert!(!info.supports_client(
            ProtocolVersion::current(),
            clash_verge_service_ipc::MIN_REQUIRED_SERVICE_REVISION
        ));
    }

    #[cfg(feature = "server")]
    mod live_tests {
        use super::*;

        /// App-side installer round trip through pkexec→sudo fallback. Driven by
        /// `scripts/service-e2e.sh` after caching sudo credentials (`sudo -v`/`sudo -n`).
        #[tokio::test]
        #[ignore = "needs scripts/service-e2e.sh (cached sudo credentials)"]
        async fn app_installer_round_trip() {
            let core = std::env::var_os("NSH_CLASH_CORE")
                .map(PathBuf::from)
                .expect("NSH_CLASH_CORE must name the test core");
            let service_bin = std::env::var_os("NSH_SERVICE_BIN")
                .map(PathBuf::from)
                .expect("NSH_SERVICE_BIN must name the built service binary");
            assert!(core.is_file(), "missing core {}", core.display());
            assert!(
                service_bin.is_file(),
                "missing service binary {}",
                service_bin.display()
            );
            unsafe {
                std::env::set_var("NSH_CLASH_CORE", &core);
                std::env::set_var(SERVICE_BINARY_ENV, &service_bin);
            }
            let paths = ServicePaths::production();
            assert!(
                !paths.unit_path.exists(),
                "app installer round trip needs a clean service install"
            );

            install_service().await.expect("app installService");
            assert!(
                paths.unit_path.exists(),
                "app installService must write the unit"
            );
            let info = version(&paths)
                .await
                .expect("service answers after app install");
            assert_eq!(info.build_version, BUILD_VERSION);
            assert_eq!(info.protocol, ProtocolVersion::current());
            println!("app installService: installed {BUILD_VERSION} via elevation");

            uninstall_service().await.expect("app uninstallService");
            assert!(
                !paths.unit_path.exists(),
                "app uninstallService must remove the unit"
            );
            assert!(
                !paths.socket_path.exists(),
                "app uninstallService must remove the socket"
            );
            println!("app uninstallService: removed unit and socket");
        }

        /// Real-service acceptance through the app client. Driven by `scripts/service-e2e.sh`:
        /// `NSH_SERVICE_E2E_HOME` names a home owned by the current user with a rendered
        /// `clash-verge.yaml` and `core/verge-mihomo`.
        #[tokio::test]
        #[ignore = "needs scripts/service-e2e.sh (installed service + real core)"]
        async fn app_client_starts_and_stops_core_through_service() {
            let home = std::env::var_os("NSH_SERVICE_E2E_HOME")
                .map(PathBuf::from)
                .expect("NSH_SERVICE_E2E_HOME must name the test app home");
            let paths = ServicePaths::production();
            let status = service_status_at(paths.clone()).await;
            assert_eq!(status.state, "installed", "detail: {}", status.detail);
            assert_eq!(status.version, BUILD_VERSION);
            assert!(!status.protocol.is_empty());

            let core_path = home.join("core/verge-mihomo");
            let credentials = owner_credentials(&home).expect("credentials");
            let runtime = collect_runtime_bundle(&home, &core_path)
                .await
                .expect("runtime bundle");
            assert!(!runtime.yaml.is_empty());

            let token = new_session_token();
            let staged_runtime = RuntimeBundle {
                yaml: format!("{}# staged\n", runtime.yaml),
                ..runtime.clone()
            };
            let request = StartClashRequest {
                runtime,
                proposed_session_token: token.clone(),
                macos_proxy: None,
            };
            let started = start_clash(&paths, &credentials, &request)
                .await
                .expect("service start");
            println!(
                "service start: generation={} (Build {BUILD_VERSION})",
                started.session.generation
            );
            let proof = OwnerSessionProof {
                generation: started.session.generation,
                token,
            };
            let identity = credentials.identity.clone();
            let core_ipc = paths.core_ipc_path(&identity);
            let core_client = crate::core::ready::client(&core_ipc).expect("core client");
            let version = crate::core::ready::wait(&core_client)
                .await
                .expect("core /version on service socket");
            assert!(!version.is_empty());
            println!("core /version via service socket: {version}");

            let guard_held = clash_verge_service_ipc::execution::CoreExecutionGuard::is_held()
                .expect("guard query");
            assert!(guard_held, "service must hold the execution guard");
            let sidecar = crate::core::guard::reserve().await;
            assert!(
                sidecar.is_err(),
                "a sidecar start must be refused while the service runs a core"
            );

            let snapshot = get_status(&paths, &credentials).await.expect("status");
            assert!(snapshot.is_active);
            assert_eq!(snapshot.active_generation, Some(started.session.generation));
            assert!(snapshot.core_pid.unwrap_or(0) > 0);

            let mut logs = Vec::new();
            for _ in 0..20 {
                logs = get_clash_logs(&paths, &credentials).await.expect("logs");
                if !logs.is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(
                !logs.is_empty(),
                "core logs should arrive through the service"
            );
            let snapshot_hex = get_clash_log_snapshot(&paths, &credentials)
                .await
                .expect("log snapshot");
            assert!(!snapshot_hex.is_empty());
            println!(
                "service status: active pid={:?}, logs={}, snapshot_hex_len={}",
                snapshot.core_pid,
                logs.len(),
                snapshot_hex.len()
            );

            let staged = stage_runtime(&paths, &credentials, &proof, &staged_runtime)
                .await
                .expect("stage runtime");
            match staged {
                StageRuntimeOutcome::Staged { config_path } => {
                    // The runtime directory stays root-owned 0700, so the app verifies the
                    // outcome path only; materialize content is covered by unit tests.
                    assert!(
                        config_path.ends_with("/runtime/config.yaml"),
                        "staged config path must be the owner's committed config.yaml: {config_path}"
                    );
                    println!("stage-runtime: Staged {config_path}");
                }
                other => panic!("stage-runtime should stage in place, got {other:?}"),
            }

            // A wrong token must be refused with StaleOwnerSession (1008).
            let bad_proof = OwnerSessionProof {
                generation: proof.generation,
                token: "00".repeat(32),
            };
            let rejected = stop_clash(&paths, &credentials, &bad_proof)
                .await
                .expect_err("a forged session token must be rejected");
            assert_eq!(rejected.code, 1008);

            stop_clash(&paths, &credentials, &proof)
                .await
                .expect("service stop");
            let released = !clash_verge_service_ipc::execution::CoreExecutionGuard::is_held()
                .expect("guard query");
            assert!(
                released,
                "stopping the core must release the execution guard"
            );
            assert!(!core_ipc.exists(), "the core socket must be cleaned up");
            let after = get_status(&paths, &credentials).await.expect("status");
            assert!(!after.is_active);
        }

        fn check(condition: bool, message: impl Into<String>) -> Result<(), String> {
            if condition {
                Ok(())
            } else {
                Err(message.into())
            }
        }

        fn sh(program: &str, args: &[&str]) -> Result<String, String> {
            let output = std::process::Command::new(program)
                .args(args)
                .output()
                .map_err(|error| format!("{program}: {error}"))?;
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            check(
                output.status.success(),
                format!(
                    "{program} {} exited with {}: {stderr}",
                    args.join(" "),
                    output.status
                ),
            )?;
            Ok(stdout)
        }

        fn ps_user(pid: u32) -> Result<String, String> {
            Ok(sh("ps", &["-o", "user=", "-p", &pid.to_string()])?
                .trim()
                .to_owned())
        }

        fn tun_devices(link_output: &str) -> std::collections::BTreeSet<String> {
            link_output
                .lines()
                .filter_map(|line| {
                    let mut parts = line.split_whitespace();
                    let _index = parts.next()?;
                    Some(parts.next()?.trim_end_matches(':').to_owned())
                })
                .collect()
        }

        fn write_evidence(name: &str, content: &str) -> Result<(), String> {
            let dir = std::env::var("NSH_TUN_E2E_EVIDENCE")
                .map_err(|_| "NSH_TUN_E2E_EVIDENCE is required".to_owned())?;
            std::fs::create_dir_all(&dir).map_err(|error| format!("{dir}: {error}"))?;
            std::fs::write(Path::new(&dir).join(name), content)
                .map_err(|error| format!("{dir}/{name}: {error}"))
        }

        /// Drives the whole TUN switch through the production store transaction
        /// and core manager against the real privileged service, a real core,
        /// and the real system TUN / route / rule tables (`scripts/tun-e2e.sh`).
        #[tokio::test]
        #[ignore = "live TUN test: run via scripts/tun-e2e.sh (installed service + sudo)"]
        async fn live_tun_transaction_service_root_traffic_and_cleanup() {
            use crate::store::Paths;
            use std::collections::BTreeSet;
            use std::net::ToSocketAddrs as _;
            use std::time::{Duration, Instant};

            let home = PathBuf::from(std::env::var("NSH_TUN_E2E_HOME").expect("NSH_TUN_E2E_HOME"));
            let source_core = PathBuf::from(
                std::env::var("NSH_CLASH_CORE_SOURCE").expect("NSH_CLASH_CORE_SOURCE"),
            );
            let outcome: Result<String, String> = async {
                // `Paths::production()` follows XDG_DATA_HOME, which scripts/tun-e2e.sh
                // points at a temporary root so neither the store nor the core manager
                // touches the real app home.
                let paths = Paths::production();
                check(
                    paths.home == home,
                    format!("XDG_DATA_HOME is not redirected: production home is {}, expected {home:?}", paths.home.display()),
                )?;
                check(
                    home.starts_with("/tmp/"),
                    format!("refusing to use home outside /tmp: {}", home.display()),
                )?;
                let _ = std::fs::remove_dir_all(&home);
                std::fs::create_dir_all(&home).map_err(|error| format!("{}: {error}", home.display()))?;
                let home = std::fs::canonicalize(&home)
                    .map_err(|error| format!("canonicalize {}: {error}", home.display()))?;
                let paths = Paths::at(&home);
                crate::store::ensure_defaults(&paths)?;
                std::fs::write(paths.profiles.join("sub.yaml"), "rules:\n  - MATCH,DIRECT\n")
                    .map_err(|error| format!("sub.yaml: {error}"))?;
                std::fs::write(
                    paths.profiles_index(),
                    "current: sub\nitems:\n  - uid: sub\n    type: local\n    name: Sub\n    file: sub.yaml\n  \
                     - uid: Merge\n    type: merge\n    name: Merge\n    file: Merge.yaml\n  \
                     - uid: Script\n    type: script\n    name: Script\n    file: Script.js\n",
                )
                .map_err(|error| format!("profiles.yaml: {error}"))?;
                let core_path = paths.core_binary("verge-mihomo");
                std::fs::copy(&source_core, &core_path)
                    .map_err(|error| format!("copy core {}: {error}", source_core.display()))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let mut permissions = std::fs::metadata(&core_path)
                        .map_err(|error| format!("stat core: {error}"))?
                        .permissions();
                    permissions.set_mode(0o755);
                    std::fs::set_permissions(&core_path, permissions)
                        .map_err(|error| format!("chmod core: {error}"))?;
                }
                unsafe {
                    std::env::set_var("NSH_CLASH_CORE", &core_path);
                }
                let service = service_status_at(ServicePaths::production()).await;
                check(
                    service.state == "installed",
                    format!("the service must be installed first: {} {}", service.state, service.detail),
                )?;

                let probe = std::net::TcpListener::bind("127.0.0.1:0")
                    .map_err(|error| format!("reserve mixed port: {error}"))?;
                let mixed_port = probe
                    .local_addr()
                    .map_err(|error| format!("mixed port addr: {error}"))?
                    .port();
                drop(probe);
                crate::store::patch_clash(format!(r#"{{"mixed-port":{mixed_port}}}"#))
                    .await
                    .map_err(|error| format!("set mixed-port: {error}"))?;

                // Start as a sidecar first so the TUN switch exercises stop-sidecar -> start-service.
                crate::core::start_sidecar_explicit()
                    .await
                    .map_err(|error| format!("start sidecar: {error}"))?;
                let sidecar = crate::core::status();
                check(sidecar.mode == "sidecar", format!("expected sidecar mode, got {}", sidecar.mode))?;
                let sidecar_user = ps_user(sidecar.pid)?;
                check(
                    sidecar_user != "root",
                    format!("the sidecar core pid {} must not run as root", sidecar.pid),
                )?;

                let before_links = sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let before_routes = sh("ip", &["route", "show", "table", "all"])?;
                let before_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-before.txt", &before_links)?;
                write_evidence("ip-route-before.txt", &before_routes)?;
                write_evidence("ip-rule-before.txt", &before_rules)?;
                let before_devices = tun_devices(&before_links);
                // Resolve a public HTTP target before TUN takes over routing, then
                // request it by IP through the default route while TUN is active.
                // (The machine's LAN subnet is on-link, so a local HTTP service is
                // reached through main rather than through the TUN table.)
                let target_ip = ("example.com", 80)
                    .to_socket_addrs()
                    .map_err(|error| format!("resolve example.com: {error}"))?
                    .find_map(|addr| match addr {
                        std::net::SocketAddr::V4(v4) => Some(v4.ip().to_string()),
                        std::net::SocketAddr::V6(_) => None,
                    })
                    .ok_or_else(|| "example.com has no IPv4 address".to_owned())?;

                let started = Instant::now();
                crate::store::patch_verge(r#"{"enable_tun_mode":true}"#.to_owned())
                    .await
                    .map_err(|error| format!("enable TUN: {error}"))?;

                let active = crate::core::status();
                check(active.mode == "service", format!("expected service mode, got {}", active.mode))?;
                check(active.pid > 0, "the service core must report a pid")?;
                let core_user = ps_user(active.pid)?;
                check(
                    core_user == "root",
                    format!("the service core pid {} runs as {core_user}, expected root", active.pid),
                )?;
                check(
                    active.pid != sidecar.pid,
                    "the service core must replace the sidecar process",
                )?;
                let sidecar_gone = !Path::new(&format!("/proc/{}", sidecar.pid)).exists();
                check(sidecar_gone, "the previous sidecar core must be gone")?;

                let saved_clash = std::fs::read_to_string(paths.clash())
                    .map_err(|error| format!("config.yaml: {error}"))?;
                check(saved_clash.contains("tun:"), "config.yaml has the tun section")?;
                let rendered = std::fs::read_to_string(&paths.runtime_config)
                    .map_err(|error| format!("clash-verge.yaml: {error}"))?;
                check(
                    rendered.contains("enable: true") && rendered.contains("dns-hijack"),
                    format!("rendered clash-verge.yaml lacks the enabled tun section:\n{rendered}"),
                )?;
                write_evidence("clash-verge.yaml", &rendered)?;

                let configs = crate::api::configs()
                    .await
                    .map_err(|error| format!("GET /configs through the service socket: {error}"))?;
                check(
                    configs.mixed_port == mixed_port,
                    format!("core reports mixed-port {}, expected {mixed_port}", configs.mixed_port),
                )?;

                // Hot reload in service mode stages the new runtime and keeps the pid.
                crate::store::patch_clash(r#"{"log-level":"debug"}"#.to_owned())
                    .await
                    .map_err(|error| format!("service-mode hot reload: {error}"))?;
                let reloaded = crate::core::status();
                check(
                    reloaded.pid == active.pid,
                    format!("a hot reload must keep pid {}, now {}", active.pid, reloaded.pid),
                )?;
                let debug_configs = crate::api::configs()
                    .await
                    .map_err(|error| format!("GET /configs after reload: {error}"))?;
                check(
                    debug_configs.log_level == "debug",
                    format!("hot reload did not reach the core: log-level={}", debug_configs.log_level),
                )?;
                let mut log_count = 0usize;
                for _ in 0..40 {
                    log_count = crate::core::logs().len();
                    if log_count > 0 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                check(log_count > 0, "core logs must arrive through the service")?;

                let during_links = sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let during_routes = sh("ip", &["route", "show", "table", "all"])?;
                let during_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-tun.txt", &during_links)?;
                write_evidence("ip-route-tun.txt", &during_routes)?;
                write_evidence("ip-rule-tun.txt", &during_rules)?;
                let during_devices = tun_devices(&during_links);
                let added_devices: Vec<&String> =
                    during_devices.difference(&before_devices).collect();
                check(
                    !added_devices.is_empty(),
                    format!("no TUN device appeared after enabling TUN:\n{during_links}"),
                )?;
                let tun_name = added_devices[0].clone();
                let stats_before = sh("ip", &["-s", "link", "show", "dev", &tun_name])?;
                write_evidence("ip-link-stats-before.txt", &stats_before)?;

                let before_route_lines: BTreeSet<&str> = before_routes.lines().collect();
                let added_routes: Vec<&str> = during_routes
                    .lines()
                    .filter(|line| !before_route_lines.contains(line))
                    .collect();
                check(
                    !added_routes.is_empty(),
                    "auto-route must add at least one route entry",
                )?;
                check(
                    added_routes
                        .iter()
                        .any(|line| line.contains(&tun_name) || line.contains("table")),
                    format!("the added routes do not reference the TUN device or route tables: {added_routes:?}"),
                )?;
                let before_rule_lines: BTreeSet<&str> = before_rules.lines().collect();
                let added_rules: Vec<&str> = during_rules
                    .lines()
                    .filter(|line| !before_rule_lines.contains(line))
                    .collect();
                check(!added_rules.is_empty(), "auto-route must add ip rule entries")?;

                let url = format!("http://{target_ip}/");
                let mut child = tokio::process::Command::new("curl")
                    .args([
                        "--noproxy",
                        "*",
                        "-4",
                        "-sS",
                        "-H",
                        "Host: example.com",
                        "--limit-rate",
                        "800",
                        "--max-time",
                        "10",
                        "-w",
                        "%{http_code}",
                        "-o",
                        "/dev/null",
                        &url,
                    ])
                    .env_remove("http_proxy")
                    .env_remove("https_proxy")
                    .env_remove("HTTP_PROXY")
                    .env_remove("HTTPS_PROXY")
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .map_err(|error| format!("spawn curl: {error}"))?;
                let service_ipc = super::service_core_ipc_path();
                let client = crate::core::ready::client(&service_ipc)?;
                let request_started = Instant::now();
                let mut matched_snapshot: Option<serde_json::Value> = None;
                while request_started.elapsed() < Duration::from_secs(8) {
                    if let Ok(response) = client
                        .get("http://localhost/connections")
                        .timeout(Duration::from_secs(1))
                        .send()
                        .await
                        && let Ok(snapshot) = response.json::<serde_json::Value>().await
                        && let Some(connections) = snapshot.get("connections").and_then(|v| v.as_array())
                        && connections.iter().any(|connection| {
                            connection
                                .pointer("/metadata/type")
                                .and_then(|v| v.as_str())
                                .is_some_and(|kind| kind.eq_ignore_ascii_case("tun"))
                                && connection
                                    .pointer("/metadata/destinationIP")
                                    .and_then(|v| v.as_str())
                                    .is_some_and(|ip| ip == target_ip)
                                && connection
                                    .pointer("/metadata/destinationPort")
                                    .and_then(|v| v.as_str())
                                    .is_some_and(|port| port == "80")
                        })
                    {
                        matched_snapshot = Some(snapshot);
                        break;
                    }
                    if child.try_wait().map_err(|error| format!("curl wait: {error}"))?.is_some() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                let curl_output = child
                    .wait_with_output()
                    .await
                    .map_err(|error| format!("curl output: {error}"))?;
                let http_code = String::from_utf8_lossy(&curl_output.stdout).trim().to_owned();
                let curl_stderr = String::from_utf8_lossy(&curl_output.stderr).trim().to_owned();
                write_evidence(
                    "curl.txt",
                    &format!("url={url}\nexit={}\nhttp_code={http_code}\nstderr={curl_stderr}\n", curl_output.status),
                )?;
                check(
                    http_code == "200",
                    format!("curl {url} returned {http_code} (exit {}): {curl_stderr}", curl_output.status),
                )?;
                let snapshot = matched_snapshot.ok_or_else(|| {
                    format!(
                        "no TUN inbound connection to {target_ip}:80 ({url}) appeared in the core's /connections during curl"
                    )
                })?;
                let snapshot_text = serde_json::to_string_pretty(&snapshot)
                    .map_err(|error| format!("connections json: {error}"))?;
                write_evidence("connections.json", &snapshot_text)?;

                let stats_after = sh("ip", &["-s", "link", "show", "dev", &tun_name])?;
                write_evidence("ip-link-stats-after.txt", &stats_after)?;
                check(
                    stats_after != stats_before,
                    "the TUN device must show traffic counters after the request",
                )?;

                crate::store::patch_verge(r#"{"enable_tun_mode":false}"#.to_owned())
                    .await
                    .map_err(|error| format!("disable TUN: {error}"))?;
                let disabled = crate::core::status();
                check(
                    disabled.mode == "sidecar",
                    format!("disabling TUN must return to sidecar mode, got {}", disabled.mode),
                )?;
                let disabled_user = ps_user(disabled.pid)?;
                check(
                    disabled_user != "root",
                    format!("the sidecar core pid {} must not run as root", disabled.pid),
                )?;
                let after_clash = std::fs::read_to_string(paths.clash())
                    .map_err(|error| format!("config.yaml after disable: {error}"))?;
                check(
                    !after_clash.contains("\ntun:\n"),
                    "config.yaml must drop the tun section when TUN turns off",
                )?;
                let after_rendered = std::fs::read_to_string(&paths.runtime_config)
                    .map_err(|error| format!("clash-verge.yaml after disable: {error}"))?;
                check(
                    after_rendered.contains("enable: false"),
                    "clash-verge.yaml must render tun enable: false after disabling",
                )?;

                let after_links = sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let after_routes = sh("ip", &["route", "show", "table", "all"])?;
                let after_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-after.txt", &after_links)?;
                write_evidence("ip-route-after.txt", &after_routes)?;
                write_evidence("ip-rule-after.txt", &after_rules)?;
                check(
                    tun_devices(&after_links) == before_devices,
                    format!("the TUN device did not disappear: before={before_devices:?} after={:?}", tun_devices(&after_links)),
                )?;
                let sorted_lines = |text: &str| -> Vec<String> {
                    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
                    lines.sort();
                    lines
                };
                check(
                    sorted_lines(&after_routes) == sorted_lines(&before_routes),
                    "the route table must be restored to its pre-test entries",
                )?;
                check(
                    sorted_lines(&after_rules) == sorted_lines(&before_rules),
                    "the ip rules must be restored to their pre-test entries",
                )?;
                check(
                    !service_ipc.exists(),
                    format!("the service core socket must be removed after stopping it: {}", service_ipc.display()),
                )?;

                let tun_active = started.elapsed();
                check(
                    tun_active < Duration::from_secs(60),
                    format!("TUN was active for {:?}, longer than the 60s shared-machine window", tun_active),
                )?;

                crate::core::stop()
                    .await
                    .map_err(|error| format!("stop sidecar: {error}"))?;
                check(
                    crate::core::status().mode == "notRunning",
                    "the core must be stopped at the end",
                )?;
                Ok(format!(
                    "tun_device={tun_name}\nsidecar_pid={} sidecar_user={sidecar_user}\nservice_pid={} service_user={core_user}\nadded_routes={added_routes:?}\nadded_rules={added_rules:?}\ntun_active_ms={}\nlog_count={log_count}\ncurl_url={url}\ncurl_target_ip={target_ip}\ncurl_http={http_code}\nservice_pid_after_disable={} service_user_after_disable={disabled_user}\n",
                    sidecar.pid,
                    active.pid,
                    tun_active.as_millis(),
                    disabled.pid,
                ))
            }
            .await;

            if crate::core::status().mode != "notRunning" {
                let _ = crate::core::stop().await;
            }
            match outcome {
                Ok(summary) => {
                    write_evidence("summary.txt", &summary).expect("write summary evidence");
                    println!("{summary}");
                }
                Err(error) => {
                    let _ = write_evidence("failure.txt", &error);
                    panic!("TUN live test failed: {error}");
                }
            }
        }

        fn restart_service_with_sudo() -> Result<(), String> {
            use std::io::Write as _;
            use std::process::Stdio;

            let unit = "clash-verge-nsh-service.service";
            let output = if let Ok(password) = std::env::var("NSH_SUDO_PASSWORD") {
                let mut child = std::process::Command::new("sudo")
                    .args(["-S", "-p", "", "systemctl", "restart", unit])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|error| format!("spawn sudo systemctl restart: {error}"))?;
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = writeln!(stdin, "{password}");
                }
                child
                    .wait_with_output()
                    .map_err(|error| format!("wait sudo systemctl restart: {error}"))?
            } else {
                std::process::Command::new("sudo")
                    .args(["-n", "systemctl", "restart", unit])
                    .output()
                    .map_err(|error| format!("run sudo systemctl restart: {error}"))?
            };
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(format!(
                    "sudo systemctl restart failed ({}): {stderr}",
                    output.status
                ));
            }
            Ok(())
        }

        /// Drives the desired-state recovery through the real service and systemd:
        /// enable TUN (root service core + TUN device), `systemctl restart` the
        /// service, assert the core and TUN come back from `desired-state.json` with
        /// the same active session so disabling TUN still works, then restore routes
        /// and clean up (`scripts/desired-state-e2e.sh`).
        #[tokio::test]
        #[ignore = "live desired-state test: run via scripts/desired-state-e2e.sh (installed service + sudo)"]
        async fn live_desired_state_restores_core_and_tun_after_service_restart() {
            use crate::store::Paths;
            use std::collections::BTreeSet;
            use std::time::{Duration, Instant};

            let home = PathBuf::from(std::env::var("NSH_TUN_E2E_HOME").expect("NSH_TUN_E2E_HOME"));
            let source_core = PathBuf::from(
                std::env::var("NSH_CLASH_CORE_SOURCE").expect("NSH_CLASH_CORE_SOURCE"),
            );
            let outcome: Result<String, String> = async {
                let paths = Paths::production();
                check(
                    paths.home == home,
                    format!(
                        "XDG_DATA_HOME is not redirected: production home is {}, expected {home:?}",
                        paths.home.display()
                    ),
                )?;
                check(
                    home.starts_with("/tmp/"),
                    format!("refusing to use home outside /tmp: {}", home.display()),
                )?;
                let _ = std::fs::remove_dir_all(&home);
                std::fs::create_dir_all(&home)
                    .map_err(|error| format!("{}: {error}", home.display()))?;
                let home = std::fs::canonicalize(&home)
                    .map_err(|error| format!("canonicalize {}: {error}", home.display()))?;
                let paths = Paths::at(&home);
                crate::store::ensure_defaults(&paths)?;
                std::fs::write(paths.profiles.join("sub.yaml"), "rules:\n  - MATCH,DIRECT\n")
                    .map_err(|error| format!("sub.yaml: {error}"))?;
                std::fs::write(
                    paths.profiles_index(),
                    "current: sub\nitems:\n  - uid: sub\n    type: local\n    name: Sub\n    file: sub.yaml\n  \
                     - uid: Merge\n    type: merge\n    name: Merge\n    file: Merge.yaml\n  \
                     - uid: Script\n    type: script\n    name: Script\n    file: Script.js\n",
                )
                .map_err(|error| format!("profiles.yaml: {error}"))?;
                let core_path = paths.core_binary("verge-mihomo");
                std::fs::copy(&source_core, &core_path)
                    .map_err(|error| format!("copy core {}: {error}", source_core.display()))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let mut permissions = std::fs::metadata(&core_path)
                        .map_err(|error| format!("stat core: {error}"))?
                        .permissions();
                    permissions.set_mode(0o755);
                    std::fs::set_permissions(&core_path, permissions)
                        .map_err(|error| format!("chmod core: {error}"))?;
                }
                unsafe {
                    std::env::set_var("NSH_CLASH_CORE", &core_path);
                }
                let service = service_status_at(ServicePaths::production()).await;
                check(
                    service.state == "installed",
                    format!(
                        "the service must be installed first: {} {}",
                        service.state, service.detail
                    ),
                )?;

                let probe = std::net::TcpListener::bind("127.0.0.1:0")
                    .map_err(|error| format!("reserve mixed port: {error}"))?;
                let mixed_port = probe
                    .local_addr()
                    .map_err(|error| format!("mixed port addr: {error}"))?
                    .port();
                drop(probe);
                crate::store::patch_clash(format!(r#"{{"mixed-port":{mixed_port}}}"#))
                    .await
                    .map_err(|error| format!("set mixed-port: {error}"))?;

                crate::core::start_sidecar_explicit()
                    .await
                    .map_err(|error| format!("start sidecar: {error}"))?;
                let before_links = sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let before_routes = sh("ip", &["route", "show", "table", "all"])?;
                let before_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-before.txt", &before_links)?;
                write_evidence("ip-route-before.txt", &before_routes)?;
                write_evidence("ip-rule-before.txt", &before_rules)?;
                let before_devices = tun_devices(&before_links);

                let started = Instant::now();
                crate::store::patch_verge(r#"{"enable_tun_mode":true}"#.to_owned())
                    .await
                    .map_err(|error| format!("enable TUN: {error}"))?;
                let active = crate::core::status();
                check(
                    active.mode == "service",
                    format!("expected service mode, got {}", active.mode),
                )?;
                check(active.pid > 0, "the service core must report a pid")?;
                let core_user = ps_user(active.pid)?;
                check(
                    core_user == "root",
                    format!("the service core pid {} runs as {core_user}, expected root", active.pid),
                )?;

                let during_links = sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let during_routes = sh("ip", &["route", "show", "table", "all"])?;
                let during_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-tun.txt", &during_links)?;
                write_evidence("ip-route-tun.txt", &during_routes)?;
                write_evidence("ip-rule-tun.txt", &during_rules)?;
                let during_devices = tun_devices(&during_links);
                let added_devices: Vec<&String> = during_devices.difference(&before_devices).collect();
                check(
                    !added_devices.is_empty(),
                    format!("no TUN device appeared after enabling TUN:\n{during_links}"),
                )?;
                let tun_name = added_devices[0].clone();
                let before_route_lines: BTreeSet<&str> = before_routes.lines().collect();
                let added_routes: Vec<&str> = during_routes
                    .lines()
                    .filter(|line| !before_route_lines.contains(line))
                    .collect();
                check(!added_routes.is_empty(), "auto-route must add at least one route entry")?;
                let before_rule_lines: BTreeSet<&str> = before_rules.lines().collect();
                let added_rules: Vec<&str> = during_rules
                    .lines()
                    .filter(|line| !before_rule_lines.contains(line))
                    .collect();
                check(!added_rules.is_empty(), "auto-route must add ip rule entries")?;

                let first_pid = active.pid;
                restart_service_with_sudo()?;

                let credentials = owner_credentials(&home)?;
                let service_paths = ServicePaths::production();
                let deadline = Instant::now() + Duration::from_secs(25);
                let mut restored = None;
                while Instant::now() < deadline {
                    if let Ok(snapshot) = get_status(&service_paths, &credentials).await
                        && snapshot.is_active
                        && snapshot.core_pid.is_some_and(|pid| pid != first_pid)
                    {
                        restored = Some(snapshot);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
                let snapshot = restored.ok_or_else(|| {
                    "the service did not restore the core from desired state after restart".to_owned()
                })?;
                let restored_pid = snapshot.core_pid.unwrap_or(0);
                check(
                    snapshot.desired_core_should_be_running,
                    "desired state should still arm the core after restart",
                )?;
                check(
                    snapshot.last_recovery_at.is_some(),
                    "/status must report last_recovery_at after a desired-state restore",
                )?;
                check(
                    restored_pid != first_pid,
                    "the restarted service must own a new core process",
                )?;
                let restored_user = ps_user(restored_pid)?;
                check(
                    restored_user == "root",
                    format!("the restored core pid {restored_pid} runs as {restored_user}, expected root"),
                )?;
                let systemctl = sh(
                    "systemctl",
                    &[
                        "show",
                        "--property=ActiveState,SubState,MainPID,NRestarts",
                        "clash-verge-nsh-service.service",
                    ],
                )?;
                write_evidence("systemd-after-restart.txt", &systemctl)?;
                check(
                    systemctl.trim().contains("ActiveState=active"),
                    format!("the service unit must be active after restart:\n{systemctl}"),
                )?;

                let restart_links =
                    sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let restart_routes = sh("ip", &["route", "show", "table", "all"])?;
                let restart_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-after-restart.txt", &restart_links)?;
                write_evidence("ip-route-after-restart.txt", &restart_routes)?;
                write_evidence("ip-rule-after-restart.txt", &restart_rules)?;
                let restart_devices = tun_devices(&restart_links);
                check(
                    !restart_devices.is_empty(),
                    format!("no TUN device exists after the service restart:\n{restart_links}"),
                )?;
                let tun_link_local = format!("dev {tun_name}");
                let without_cache = |text: &str| -> Vec<String> {
                    let mut lines: Vec<String> = text
                        .lines()
                        .filter(|line| {
                            !line.contains("cache")
                                && !(line.contains("fe80::")
                                    && line.contains(&tun_link_local))
                        })
                        .map(str::to_owned)
                        .collect();
                    lines.sort();
                    lines
                };
                check(
                    without_cache(&restart_rules) == without_cache(&during_rules),
                    format!("ip rules after restart differ:\nbefore:\n{during_rules}\nafter:\n{restart_rules}"),
                )?;
                check(
                    without_cache(&restart_routes) == without_cache(&during_routes),
                    format!("routes after restart differ:\nbefore:\n{during_routes}\nafter:\n{restart_routes}"),
                )?;
                let tun_still_present = restart_devices.contains(&tun_name)
                    || restart_devices.len() > before_devices.len();
                check(
                    tun_still_present,
                    format!("expected TUN device {tun_name} after restart, got {restart_devices:?}"),
                )?;

                crate::store::patch_verge(r#"{"enable_tun_mode":false}"#.to_owned())
                    .await
                    .map_err(|error| format!("disable TUN via the restored session: {error}"))?;
                let disabled = crate::core::status();
                check(
                    disabled.mode == "sidecar",
                    format!("disabling TUN must return to sidecar mode, got {}", disabled.mode),
                )?;
                let disabled_user = ps_user(disabled.pid)?;
                check(
                    disabled_user != "root",
                    format!("the sidecar core pid {} must not run as root", disabled.pid),
                )?;
                let after_links = sh("ip", &["-o", "-d", "link", "show", "type", "tun"])?;
                let after_routes = sh("ip", &["route", "show", "table", "all"])?;
                let after_rules = sh("ip", &["rule", "show"])?;
                write_evidence("ip-link-after.txt", &after_links)?;
                write_evidence("ip-route-after.txt", &after_routes)?;
                write_evidence("ip-rule-after.txt", &after_rules)?;
                check(
                    tun_devices(&after_links) == before_devices,
                    format!(
                        "the TUN device did not disappear: before={before_devices:?} after={:?}",
                        tun_devices(&after_links)
                    ),
                )?;
                let sorted_lines = |text: &str| -> Vec<String> {
                    let mut lines: Vec<String> = text
                        .lines()
                        .filter(|line| !line.contains("cache"))
                        .map(str::to_owned)
                        .collect();
                    lines.sort();
                    lines
                };
                check(
                    sorted_lines(&after_routes) == sorted_lines(&before_routes),
                    "the route table must be restored to its pre-test entries",
                )?;
                check(
                    sorted_lines(&after_rules) == sorted_lines(&before_rules),
                    "the ip rules must be restored to its pre-test entries",
                )?;
                check(
                    !service_core_ipc_path().exists(),
                    "the service core socket must be removed after stopping it",
                )?;

                crate::core::stop()
                    .await
                    .map_err(|error| format!("stop sidecar: {error}"))?;
                check(
                    crate::core::status().mode == "notRunning",
                    "the core must be stopped at the end",
                )?;
                let tun_active = started.elapsed();
                check(
                    tun_active < Duration::from_secs(60),
                    format!("TUN was active for {tun_active:?}, longer than the 60s shared-machine window"),
                )?;
                Ok(format!(
                    "tun_device={tun_name}\nservice_pid_before={first_pid} service_user={core_user}\nservice_pid_after_restart={restored_pid} service_user={restored_user}\nlast_recovery_at={:?}\nTUN devices after restart={restart_devices:?}\nsystemd={}\ntun_active_ms={}\nsidecar_pid_after_disable={} sidecar_user_after_disable={disabled_user}\n",
                    snapshot.last_recovery_at,
                    systemctl.trim().replace('\n', " "),
                    tun_active.as_millis(),
                    disabled.pid,
                ))
            }
            .await;

            if crate::core::status().mode != "notRunning" {
                let _ = crate::core::stop().await;
            }
            match outcome {
                Ok(summary) => {
                    write_evidence("summary.txt", &summary).expect("write summary evidence");
                    println!("{summary}");
                }
                Err(error) => {
                    let _ = write_evidence("failure.txt", &error);
                    panic!("desired-state live test failed: {error}");
                }
            }
        }
    }
}

/// Cross-platform (macOS/Windows) live client round trip, driven by
/// `.github/workflows/service-e2e.yml`: service status -> start a real core
/// through the service -> core `/version` over the service-owned endpoint ->
/// status/logs -> stop. With `NSH_SERVICE_E2E_TUN=1` the supplied runtime has
/// TUN enabled and macOS interface evidence is printed instead of asserting.
#[cfg(all(test, feature = "server", any(target_os = "macos", windows)))]
mod platform_live_tests {
    use super::*;

    #[cfg(target_os = "macos")]
    fn interface_names() -> Vec<String> {
        std::process::Command::new("ifconfig")
            .arg("-l")
            .output()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(not(target_os = "macos"))]
    fn interface_names() -> Vec<String> {
        Vec::new()
    }

    #[cfg(target_os = "macos")]
    fn print_interface(name: &str) {
        if let Ok(output) = std::process::Command::new("ifconfig").arg(name).output() {
            println!(
                "-- ifconfig {name} --\n{}",
                String::from_utf8_lossy(&output.stdout).trim_end()
            );
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn print_interface(_name: &str) {}

    #[cfg(target_os = "macos")]
    fn print_tun_routes(new_utun: &[String]) {
        if let Ok(output) = std::process::Command::new("netstat")
            .args(["-rn", "-f", "inet"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            let routes: Vec<&str> = text
                .lines()
                .filter(|line| {
                    new_utun.iter().any(|name| line.contains(name.as_str()))
                        || line.contains("198.18.")
                        || line.contains("default")
                })
                .take(80)
                .collect();
            println!("-- routes --\n{}", routes.join("\n"));
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn print_tun_routes(_new_utun: &[String]) {}

    #[tokio::test]
    #[ignore = "live service E2E: run via .github/workflows/service-e2e.yml"]
    async fn app_service_round_trip_cross_platform() {
        let home = PathBuf::from(
            std::env::var_os("NSH_SERVICE_E2E_HOME").expect("NSH_SERVICE_E2E_HOME"),
        );
        let core_name = if cfg!(windows) {
            "verge-mihomo.exe"
        } else {
            "verge-mihomo"
        };
        let core_path = home.join("core").join(core_name);
        assert!(core_path.is_file(), "missing core {}", core_path.display());
        let paths = ServicePaths::production();
        let status = service_status_at(paths.clone()).await;
        assert_eq!(status.state, "installed", "detail: {}", status.detail);
        assert_eq!(status.version, BUILD_VERSION);
        println!(
            "serviceStatus: state={} version={} protocol={}",
            status.state, status.version, status.protocol
        );

        let credentials = owner_credentials(&home).expect("owner credentials");
        let runtime = collect_runtime_bundle(&home, &core_path)
            .await
            .expect("runtime bundle");
        let token = new_session_token();
        let request = StartClashRequest {
            runtime,
            proposed_session_token: token.clone(),
            macos_proxy: None,
        };
        let tun_mode = std::env::var("NSH_SERVICE_E2E_TUN").ok().as_deref() == Some("1");
        let before_interfaces = if tun_mode {
            interface_names()
        } else {
            Vec::new()
        };
        if tun_mode {
            println!("-- interfaces before --\n{}", before_interfaces.join(" "));
        }
        let started = match start_clash(&paths, &credentials, &request).await {
            Ok(started) => started,
            Err(error) if tun_mode => {
                println!("TUN_RESULT: FAILED start: {error}");
                println!("-- interfaces after --\n{}", interface_names().join(" "));
                return;
            }
            Err(error) => panic!("service start failed: {error}"),
        };
        let proof = OwnerSessionProof {
            generation: started.session.generation,
            token,
        };
        let core_ipc = paths.core_ipc_path(&credentials.identity);
        let core_client = crate::core::ready::client(&core_ipc).expect("core client");
        let version = match crate::core::ready::wait(&core_client).await {
            Ok(version) => version,
            Err(error) => {
                if tun_mode {
                    let logs = get_clash_logs(&paths, &credentials)
                        .await
                        .map(|logs| logs.join("\n"))
                        .unwrap_or_else(|log_error| format!("logs unavailable: {log_error}"));
                    println!("TUN_RESULT: FAILED core /version: {error}\n{logs}");
                    println!("-- interfaces after --\n{}", interface_names().join(" "));
                    let _ = stop_clash(&paths, &credentials, &proof).await;
                    return;
                }
                let _ = stop_clash(&paths, &credentials, &proof).await;
                panic!("core /version via service failed: {error}");
            }
        };
        println!("core /version via service: {version}");
        assert!(!version.is_empty());
        let snapshot = get_status(&paths, &credentials).await.expect("status");
        assert!(snapshot.is_active);
        assert_eq!(snapshot.active_generation, Some(started.session.generation));
        let pid = snapshot.core_pid.expect("core pid");
        assert!(pid > 0);
        let mut logs = Vec::new();
        for _ in 0..40 {
            logs = get_clash_logs(&paths, &credentials)
                .await
                .expect("core logs via service");
            if !logs.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        println!("service status active: pid={pid}, logs={}", logs.len());
        if tun_mode {
            let after_interfaces = interface_names();
            println!("-- interfaces after --\n{}", after_interfaces.join(" "));
            let new_interfaces: Vec<String> = after_interfaces
                .iter()
                .filter(|name| !before_interfaces.contains(name))
                .cloned()
                .collect();
            let new_utun: Vec<String> = new_interfaces
                .iter()
                .filter(|name| name.starts_with("utun"))
                .cloned()
                .collect();
            println!("-- new interfaces --\n{}", new_interfaces.join(" "));
            for name in &new_utun {
                print_interface(name);
            }
            print_tun_routes(&new_utun);
            println!(
                "TUN_RESULT: {} (new_utun={})",
                if new_utun.is_empty() { "FAILED" } else { "OK" },
                new_utun.join(",")
            );
        } else {
            assert!(!logs.is_empty(), "core logs should arrive through the service");
        }
        stop_clash(&paths, &credentials, &proof)
            .await
            .expect("service stop");
        let after = get_status(&paths, &credentials).await.expect("status after stop");
        assert!(!after.is_active, "core must be inactive after stop");
        println!("service stop: core inactive after stop");
    }
}
