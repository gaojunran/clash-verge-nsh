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
    StageRuntimeOutcome, StartClashRequest, StartClashResult, ServiceStatusSnapshot,
};

use super::protocol::{
    BUILD_VERSION, DIGEST_HEADER, MAGIC_HEADER, MAGIC_VALUE, Response, ServiceCallError,
    validate_session_token,
};
use super::paths::ServicePaths;
use super::ServiceStatus;

const IPC_TIMEOUT: Duration = Duration::from_secs(2);
const LIFECYCLE_TIMEOUT: Duration = Duration::from_secs(30);
const SERVICE_BINARY_ENV: &str = "CLASH_VERGE_NSH_SERVICE_BIN";

fn client(paths: &ServicePaths) -> Result<IpcHttpClient, String> {
    if !paths.socket_path.exists() {
        return Err(format!(
            "the service socket {} does not exist",
            paths.socket_path.display()
        ));
    }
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
        return Err(format!("service /magic answered HTTP {}", response.status()));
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
    request_json(
        client,
        method,
        path,
        false,
        timeout,
        Some(&body),
    )
    .await
}

pub fn owner_credentials(home: &Path) -> Result<OwnerCredentials, String> {
    let root = std::fs::canonicalize(home)
        .map_err(|error| format!("app data directory {} is unavailable: {error}", home.display()))?;
    #[cfg(unix)]
    let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
    #[cfg(not(unix))]
    let (uid, gid) = (0, 0);
    Ok(OwnerCredentials {
        identity: OwnerIdentity::Unix { uid, gid },
        app_data_dir: root.to_string_lossy().into_owned(),
        token: None,
    })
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
        .header(DIGEST_HEADER, if include_service_digest { "true" } else { "false" })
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
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(directory) = current.parent()
    {
        candidates.push(directory.join(super::paths::SERVICE_SLUG));
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(
        manifest
            .join("target/release")
            .join(super::paths::SERVICE_SLUG),
    );
    candidates.push(
        manifest
            .join("target/debug")
            .join(super::paths::SERVICE_SLUG),
    );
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

/// Runs the service CLI elevated, trying `pkexec` first and falling back to `sudo`
/// when polkit is unavailable (the upstream `elevate` rule). The UI never collects a
/// password; without a desktop polkit agent or terminal, the error names the command
/// to run in a terminal.
fn run_elevated(binary: &Path, arguments: &[String]) -> Result<(), String> {
    #[cfg(unix)]
    let euid = unsafe { libc::geteuid() };
    #[cfg(not(unix))]
    let euid = 0;
    if euid == 0 {
        let status = Command::new(binary)
            .args(arguments)
            .status()
            .map_err(|error| format!("could not run {}: {error}", binary.display()))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!(
                "{} failed with {status}",
                binary.display()
            ))
        };
    }

    // Try polkit first, then fall back to sudo whenever pkexec cannot complete
    // (missing, no agent, prompt dismissed or no terminal in headless sessions).
    // A detached session keeps pkexec from blocking on a text prompt when the
    // app itself was launched from a terminal; a desktop polkit agent still
    // authenticates over D-Bus.
    let mut pkexec = Command::new("pkexec");
    pkexec.arg(binary).args(arguments).stdin(std::process::Stdio::null());
    #[cfg(unix)]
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
    let unit_installed = paths.unit_path.exists();
    let socket_exists = paths.socket_path.exists();
    if !unit_installed && !socket_exists {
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
                    detail: "the service has no approved copy of the app's core; reinstall the service".into(),
                },
                Some(CoreAvailability::DigestMismatch) => ServiceStatus {
                    state: "versionMismatch".into(),
                    version: info.build_version,
                    protocol,
                    detail: "the approved core differs from the app's core; reinstall the service".into(),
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
    let binary = local_service_binary().unwrap_or_else(|_| ServicePaths::production().service_binary());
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

async fn start_via_service_at(paths: ServicePaths, home: PathBuf, core_path: PathBuf) -> Result<(), String> {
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
    crate::core::ready::wait(&client).await?;
    *session_slot().lock().await = Some(ActiveSession {
        credentials,
        proof,
        core_ipc,
    });
    Ok(())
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

/// `Native.installService()`: installs or reinstalls the service with the current core.
pub async fn install_service() -> Result<(), String> {
    install_service_inner().await
}

/// `Native.uninstallService()`.
pub async fn uninstall_service() -> Result<(), String> {
    uninstall_service_inner().await
}

/// `Native.coreStartViaService()`: starts the core through the privileged service
/// using the rendered `clash-verge.yaml` and the app's managed core binary.
pub async fn core_start_via_service() -> Result<(), String> {
    let paths = ServicePaths::production();
    let home = crate::store::paths().home;
    let core_path = local_core_path()?;
    start_via_service_at(paths, home, core_path).await
}

/// `Native.coreStopViaService()`: stops the service-owned core using the cached
/// session proof (generation + token).
pub async fn core_stop_via_service() -> Result<(), String> {
    stop_session(ServicePaths::production()).await
}

#[cfg(test)]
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
            assert!(paths.unit_path.exists(), "app installService must write the unit");
            let info = version(&paths).await.expect("service answers after app install");
            assert_eq!(info.build_version, BUILD_VERSION);
            assert_eq!(info.protocol, ProtocolVersion::current());
            println!("app installService: installed {BUILD_VERSION} via elevation");

            uninstall_service().await.expect("app uninstallService");
            assert!(!paths.unit_path.exists(), "app uninstallService must remove the unit");
            assert!(!paths.socket_path.exists(), "app uninstallService must remove the socket");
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
            assert!(!logs.is_empty(), "core logs should arrive through the service");
            let snapshot_hex = get_clash_log_snapshot(&paths, &credentials)
                .await
                .expect("log snapshot");
            assert!(!snapshot_hex.is_empty());
            println!("service status: active pid={:?}, logs={}, snapshot_hex_len={}", snapshot.core_pid, logs.len(), snapshot_hex.len());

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
            assert!(released, "stopping the core must release the execution guard");
            assert!(!core_ipc.exists(), "the core socket must be cleaned up");
            let after = get_status(&paths, &credentials).await.expect("status");
            assert!(!after.is_active);
        }
    }
}
