//! The `kode-bridge` Unix HTTP server implementing the P4 batch 1 protocol subset:
//! `/magic`, `/version`, `/installation`, `/status`, `/clash/start`, `/clash/stop`,
//! `/clash/stage-runtime`, `/clash/logs`, `/clash/log-snapshot` (`docs/service.md`).

use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use clash_verge_service_ipc::execution::CoreExecutionGuard;
use clash_verge_service_ipc::{
    AuthenticatedRequest, AuthenticatedSessionRequest, CoreInspection, CoreRequirement,
    InstallationStatus, OwnerCredentials, OwnerIdentity, OwnerSessionHandle, OwnerSessionProof,
    ProtocolInfo, ProtocolVersion, ProxyApplyOutcome, RuntimeBundle, SERVICE_PROTOCOL_HEADER,
    ServiceErrorCode, ServiceLifecycleState, ServiceStatusSnapshot, StageRejection,
    StageRuntimeOutcome, StartClashRequest, StartClashResult,
};
use http::StatusCode;
use kode_bridge::ipc_http_server::HttpResponse;
use kode_bridge::{IpcHttpServer, RequestContext, Router, ServerConfig};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::Mutex;

use super::auth::{
    AuthenticatedOwner, ServiceError, authenticate_owner, check_magic, constant_time_eq,
    hash_session_token,
};
use super::core::{CoreManager, read_log_snapshot};
use super::desired::{self, DesiredState};
use super::paths::ServicePaths;
use super::protocol::{BUILD_VERSION, DIGEST_HEADER, Response, protocol_info};
use super::runtime;

const HANDLER_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
struct ActiveOwner {
    owner_key: String,
    identity: OwnerIdentity,
    #[serde(default)]
    app_data_root: String,
    generation: u64,
    session_token_hash: String,
    core_pid: Option<u32>,
    started_at: u64,
}

#[derive(Clone)]
pub struct AppState {
    pub paths: ServicePaths,
    pub core: Arc<Mutex<CoreManager>>,
    active: Arc<Mutex<Option<ActiveOwner>>>,
    mutation: Arc<Mutex<()>>,
    generation: Arc<Mutex<u64>>,
    last_recovery_at: Arc<Mutex<Option<u64>>>,
}

impl AppState {
    /// Creates the process state. A persisted active-owner record is kept for
    /// `restore_desired_state` so a service restart can bring the core back; a
    /// corrupt record is ignored (and replaced) when recovery runs.
    pub fn new(paths: ServicePaths) -> Self {
        let generation = std::fs::read(paths.generation_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<GenerationFile>(&bytes).ok())
            .map(|file| file.generation)
            .unwrap_or(0);
        Self {
            core: Arc::new(Mutex::new(CoreManager::new(paths.clone()))),
            paths,
            active: Arc::new(Mutex::new(None)),
            mutation: Arc::new(Mutex::new(())),
            generation: Arc::new(Mutex::new(generation)),
            last_recovery_at: Arc::new(Mutex::new(None)),
        }
    }
}

impl AppState {
    /// Restores the core recorded by `active-owner.json` when its persisted
    /// desired state still says it should run (a service restart under systemd
    /// `Restart=always`, or an app reconnect after the service crashed). The
    /// active owner keeps its generation and session token hash so the app's
    /// cached session remains valid for stop/reload. Corrupt or unusable state
    /// is cleared instead of blocking IPC startup.
    pub async fn restore_desired_state(&self) -> Result<(), String> {
        let _mutation = self.mutation.lock().await;
        let active_path = self.paths.active_owner_path();
        let bytes = match std::fs::read(&active_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(format!(
                    "failed to read active owner {}: {error}",
                    active_path.display()
                ));
            }
        };
        let active: ActiveOwner = match serde_json::from_slice(&bytes) {
            Ok(active) => active,
            Err(error) => {
                eprintln!(
                    "service: discarding corrupt active-owner state at {}: {error}",
                    active_path.display()
                );
                let _ = std::fs::remove_file(&active_path);
                return Ok(());
            }
        };
        let desired_path = self.paths.desired_state_path(&active.owner_key);
        let desired = desired::load(&desired_path);
        if !desired.core_should_be_running {
            clear_active_owner(self).await;
            return Ok(());
        }
        eprintln!(
            "service: restoring core from desired state generation {} (tun={})",
            desired.generation, desired.enable_tun_mode
        );

        let outcome: Result<(), (String, bool)> = async {
            let Some(core_path) = desired.core_path.as_deref() else {
                return Err(("desired state has no core path".to_owned(), true));
            };
            let Some(runtime_dir) = desired.runtime_dir.as_deref().map(PathBuf::from) else {
                return Err(("desired state has no runtime directory".to_owned(), true));
            };
            let Some(config_path) = desired.config_path.as_deref().map(PathBuf::from) else {
                return Err(("desired state has no config path".to_owned(), true));
            };
            let owner_root = self.paths.owner_root_for(&active.identity);
            if runtime_dir != owner_root.join("runtime")
                || config_path != runtime_dir.join("config.yaml")
                || !config_path.is_file()
            {
                return Err((
                    format!(
                        "persisted config path {} is not the owner's runtime config",
                        config_path.display()
                    ),
                    true,
                ));
            }
            let validated = runtime::validate_core_path(&self.paths, core_path).map_err(|error| {
                (
                    format!("persisted core is no longer usable: {}", error.message),
                    true,
                )
            })?;
            let owner = AuthenticatedOwner {
                key: active.owner_key.clone(),
                identity: active.identity.clone(),
                app_data_root: PathBuf::from(&active.app_data_root),
            };
            let running = {
                let mut core = self.core.lock().await;
                core.start(
                    &owner,
                    &validated.executable,
                    &runtime_dir,
                    &config_path,
                )
                .await
                .map_err(|error| (format!("failed to restore the core: {error}"), false))?
            };
            let updated = ActiveOwner {
                core_pid: Some(running.pid),
                started_at: running.started_at,
                ..active.clone()
            };
            persist_active_owner(self, updated)
                .await
                .map_err(|error| (format!("failed to record the restored owner: {error}"), false))?;
            *self.last_recovery_at.lock().await = Some(desired::now_secs());
            Ok(())
        }
        .await;

        match outcome {
            Ok(()) => Ok(()),
            Err((reason, clear_intent)) => {
                if clear_intent {
                    let mut cleared = desired;
                    cleared.core_should_be_running = false;
                    cleared.generation = cleared.generation.wrapping_add(1);
                    cleared.updated_at = desired::now_secs();
                    if let Err(error) = desired::persist(&desired_path, &cleared) {
                        eprintln!("service: failed to clear desired state: {error}");
                    }
                    clear_active_owner(self).await;
                }
                self.core.lock().await.record_failure(reason.clone());
                Err(reason)
            }
        }
    }
}

#[derive(Serialize, serde::Deserialize)]
struct GenerationFile {
    generation: u64,
}

pub(super) fn write_private_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staged = path.with_file_name(format!(
        ".{}.staging-{}-{sequence}",
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "state".into()),
        std::process::id()
    ));
    let result = (|| -> std::io::Result<()> {
        use std::io::Write as _;
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&staged)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&staged, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result.map_err(|error| format!("failed to write {}: {error}", path.display()))
}

async fn persist_active_owner(state: &AppState, owner: ActiveOwner) -> Result<(), String> {
    write_private_json(&state.paths.active_owner_path(), &owner)?;
    *state.active.lock().await = Some(owner);
    Ok(())
}

async fn clear_active_owner(state: &AppState) {
    *state.active.lock().await = None;
    let _ = std::fs::remove_file(state.paths.active_owner_path());
}

async fn persist_generation(state: &AppState, generation: u64) -> Result<(), String> {
    write_private_json(
        &state.paths.generation_path(),
        &GenerationFile { generation },
    )
}

fn service_error(error: ServiceError) -> kode_bridge::Result<HttpResponse> {
    let status = match error.code {
        ServiceErrorCode::UnauthorizedOwner | ServiceErrorCode::AppDataRootNotOwned => {
            StatusCode::UNAUTHORIZED
        }
        ServiceErrorCode::NotActive => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    json_response::<()>(status, error.code as u16, error.message, None)
}

fn ok_json<T: Serialize>(data: T) -> kode_bridge::Result<HttpResponse> {
    json_response(StatusCode::OK, 0, "Success", Some(data))
}

fn ok_empty(message: impl Into<String>) -> kode_bridge::Result<HttpResponse> {
    json_response::<()>(StatusCode::OK, 0, message, None)
}

fn service_unavailable(message: impl Into<String>) -> kode_bridge::Result<HttpResponse> {
    json_response::<()>(StatusCode::SERVICE_UNAVAILABLE, 1, message, None)
}

fn bad_request(message: impl Into<String>) -> kode_bridge::Result<HttpResponse> {
    json_response::<()>(StatusCode::BAD_REQUEST, 400, message, None)
}

fn unsupported(path: &str) -> kode_bridge::Result<HttpResponse> {
    json_response::<()>(
        StatusCode::NOT_IMPLEMENTED,
        1,
        format!("clash-verge-nsh-service does not implement {path}"),
        None,
    )
}

fn json_response<T: Serialize>(
    status: StatusCode,
    code: u16,
    message: impl Into<String>,
    data: Option<T>,
) -> kode_bridge::Result<HttpResponse> {
    let value = Response {
        code,
        message: message.into(),
        data,
    };
    Ok(HttpResponse::builder().status(status).json(&value)?.build())
}

fn require_protocol_version(ctx: &RequestContext) -> Result<(), ServiceError> {
    let supplied = ctx
        .headers
        .get(SERVICE_PROTOCOL_HEADER)
        .and_then(|value| value.to_str().ok());
    let Some(supplied) = supplied.and_then(ProtocolVersion::parse_header) else {
        return Err(ServiceError::protocol_mismatch());
    };
    let current = ProtocolVersion::current();
    (supplied.epoch == current.epoch
        && supplied.revision >= clash_verge_service_ipc::MIN_SUPPORTED_CLIENT_REVISION)
        .then_some(())
        .ok_or_else(ServiceError::protocol_mismatch)
}

trait OwnerRequestEnvelope {
    fn credentials(&self) -> &OwnerCredentials;
}

impl<T> OwnerRequestEnvelope for AuthenticatedRequest<T> {
    fn credentials(&self) -> &OwnerCredentials {
        &self.credentials
    }
}

impl<T> OwnerRequestEnvelope for AuthenticatedSessionRequest<T> {
    fn credentials(&self) -> &OwnerCredentials {
        &self.credentials
    }
}

fn authenticate_request<E>(
    ctx: &RequestContext,
) -> Result<(E, AuthenticatedOwner), HttpResponse>
where
    E: DeserializeOwned + OwnerRequestEnvelope,
{
    if let Err(error) = require_protocol_version(ctx) {
        return Err(service_error(error).unwrap_or_else(|_| HttpResponse::internal_error()));
    }
    let request = match ctx.json::<E>() {
        Ok(request) => request,
        Err(error) => {
            return Err(bad_request(format!("Invalid JSON: {error}"))
                .unwrap_or_else(|_| HttpResponse::internal_error()));
        }
    };
    match authenticate_owner(ctx, request.credentials()) {
        Ok(owner) => Ok((request, owner)),
        Err(error) => Err(service_error(error).unwrap_or_else(|_| HttpResponse::internal_error())),
    }
}

async fn require_active_owner(
    state: &AppState,
    owner: &AuthenticatedOwner,
) -> Result<ActiveOwner, ServiceError> {
    state
        .active
        .lock()
        .await
        .clone()
        .filter(|active| active.owner_key == owner.key)
        .ok_or_else(ServiceError::not_active)
}

async fn require_active_session(
    state: &AppState,
    owner: &AuthenticatedOwner,
    proof: &OwnerSessionProof,
) -> Result<ActiveOwner, ServiceError> {
    let active = state
        .active
        .lock()
        .await
        .clone()
        .ok_or_else(ServiceError::stale_owner_session)?;
    let supplied_hash =
        hash_session_token(&proof.token).map_err(|_| ServiceError::stale_owner_session())?;
    if active.owner_key != owner.key
        || active.generation != proof.generation
        || !constant_time_eq(
            active.session_token_hash.as_bytes(),
            supplied_hash.as_bytes(),
        )
    {
        return Err(ServiceError::stale_owner_session());
    }
    Ok(active)
}

fn sha256_of_executable() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    runtime::sha256_file(&exe)
}

fn service_digest_opt_in(header: Option<&str>) -> bool {
    header == Some("true")
}

fn build_router(state: AppState) -> Router {
    let installation_state = state.clone();
    let status_state = state.clone();
    let start_state = state.clone();
    let stop_state = state.clone();
    let stage_state = state.clone();
    let logs_state = state.clone();
    let snapshot_state = state.clone();
    Router::new()
        .get("/magic", |ctx: RequestContext| async move {
            if check_magic(&ctx).is_err() {
                return Ok(HttpResponse::error(StatusCode::UNAUTHORIZED, "unauthorized"));
            }
            Ok(HttpResponse::builder().text("Tunglies!").build())
        })
        .get("/version", |ctx: RequestContext| async move {
            if check_magic(&ctx).is_err() {
                return Ok(HttpResponse::error(StatusCode::UNAUTHORIZED, "unauthorized"));
            }
            ok_json(ProtocolInfo {
                build_version: BUILD_VERSION.to_owned(),
                protocol: ProtocolVersion::current(),
                min_client_revision: clash_verge_service_ipc::MIN_SUPPORTED_CLIENT_REVISION,
            })
        })
        .post(
            "/installation",
            move |ctx: RequestContext| {
                let state = installation_state.clone();
                async move {
                    if check_magic(&ctx).is_err() {
                        return Ok(HttpResponse::error(StatusCode::UNAUTHORIZED, "unauthorized"));
                    }
                    if let Err(error) = require_protocol_version(&ctx) {
                        return service_error(error);
                    }
                    let requirements = match ctx.json::<Vec<CoreRequirement>>() {
                        Ok(requirements) => requirements,
                        Err(error) => return bad_request(format!("Invalid core requirements: {error}")),
                    };
                    if requirements.len() > 2 {
                        return bad_request("at most two cores can be inspected");
                    }
                    let include_digest = service_digest_opt_in(
                        ctx.headers
                            .get(DIGEST_HEADER)
                            .and_then(|value| value.to_str().ok()),
                    );
                    let core_busy = state.core.lock().await.is_running()
                        || CoreExecutionGuard::is_held().unwrap_or(false);
                    let cores = requirements
                        .iter()
                        .map(|required| CoreInspection {
                            name: required.name.clone(),
                            availability: runtime::inspect_core(&state.paths, required),
                        })
                        .collect();
                    let service_sha256 = if include_digest {
                        match sha256_of_executable() {
                            Ok(digest) => digest,
                            Err(error) => {
                                return service_unavailable(format!(
                                    "Failed to hash the service executable: {error}"
                                ));
                            }
                        }
                    } else {
                        String::new()
                    };
                    ok_json(InstallationStatus {
                        service_sha256,
                        protocol: protocol_info(),
                        cores,
                        core_busy,
                    })
                }
            },
        )
        .get("/status", move |ctx: RequestContext| {
            let state = status_state.clone();
            async move {
                let (_request, owner) =
                    match authenticate_request::<AuthenticatedRequest<()>>(&ctx) {
                        Ok(authenticated) => authenticated,
                        Err(response) => return Ok(response),
                    };
                let core_snapshot = state.core.lock().await.snapshot();
                let active = state.active.lock().await.clone();
                let mine = active
                    .as_ref()
                    .filter(|active| active.owner_key == owner.key)
                    .filter(|_| core_snapshot.core_pid.is_some());
                let active_generation = mine.map(|active| active.generation);
                let is_active = active_generation.is_some();
                let snapshot = if is_active { core_snapshot } else { Default::default() };
                let desired = desired::load(&state.paths.desired_state_path(&owner.key));
                ok_json(ServiceStatusSnapshot {
                    is_active,
                    active_generation,
                    service_state: ServiceLifecycleState::Running,
                    core_pid: snapshot.core_pid,
                    core_started_at: snapshot.core_started_at,
                    last_core_exit_reason: snapshot.last_core_exit_reason,
                    restart_count: snapshot.restart_count,
                    last_recovery_at: *state.last_recovery_at.lock().await,
                    desired_core_should_be_running: desired.core_should_be_running,
                    desired_generation: desired.generation,
                    desired_updated_at: desired.updated_at,
                    desired_persistence_error: desired.persistence_error,
                })
            }
        })
        .post("/clash/start", move |ctx: RequestContext| {
            let state = start_state.clone();
            async move {
                let (request, owner) =
                    match authenticate_request::<AuthenticatedRequest<StartClashRequest>>(&ctx) {
                        Ok(authenticated) => authenticated,
                        Err(response) => return Ok(response),
                    };
                let start = request.payload;
                let proposed_hash = match hash_session_token(&start.proposed_session_token) {
                    Ok(hash) => hash,
                    Err(_) => return bad_request("Invalid proposed owner session token"),
                };
                if start.macos_proxy.is_some() {
                    return service_error(ServiceError::invalid_proxy_config(
                        "macOS proxy configuration is not supported by clash-verge-nsh-service",
                    ));
                }
                let _mutation = state.mutation.lock().await;
                let validated = match runtime::validate_bundle(&state.paths, &owner, &start.runtime) {
                    Ok(validated) => validated,
                    Err(error) => return service_error(error),
                };
                let enable_tun_mode = desired::tun_enabled_in_yaml(&start.runtime.yaml);
                let previous = state.active.lock().await.clone();
                {
                    let mut core = state.core.lock().await;
                    if core.is_running()
                        && let Err(error) = core.stop().await
                    {
                        return service_error(ServiceError::owner_switch_failed(format!(
                            "Failed to stop the previous owner core: {error}"
                        )));
                    }
                }
                if let Some(previous) = previous {
                    let path = state.paths.desired_state_path(&previous.owner_key);
                    let mut state_desired = desired::load(&path);
                    if state_desired.core_should_be_running {
                        state_desired.core_should_be_running = false;
                        state_desired.generation = state_desired.generation.wrapping_add(1);
                        state_desired.updated_at = desired::now_secs();
                        if let Err(error) = desired::persist(&path, &state_desired) {
                            eprintln!("service: failed to clear the previous owner's desired state: {error}");
                        }
                    }
                }
                clear_active_owner(&state).await;
                let owner_root = state.paths.owner_root_for(&owner.identity);
                let config_path = match runtime::materialize_runtime(
                    &state.paths,
                    &owner,
                    &validated,
                    &owner_root,
                ) {
                    Ok(path) => path,
                    Err(error) => return service_error(error),
                };
                let runtime_dir = owner_root.join("runtime");
                let started = {
                    let mut core = state.core.lock().await;
                    core.start(
                        &owner,
                        &validated.core.executable,
                        &runtime_dir,
                        &config_path,
                    )
                    .await
                };
                let running = match started {
                    Ok(running) => running,
                    Err(error) => {
                        clear_active_owner(&state).await;
                        return service_error(ServiceError::owner_switch_failed(format!(
                            "Failed to start owner core: {error}"
                        )));
                    }
                };
                let generation = {
                    let mut generation = state.generation.lock().await;
                    *generation = generation.wrapping_add(1);
                    let value = *generation;
                    if let Err(error) = persist_generation(&state, value).await {
                        eprintln!("service: failed to persist generation {value}: {error}");
                    }
                    value
                };
                let active = ActiveOwner {
                    owner_key: owner.key.clone(),
                    identity: owner.identity.clone(),
                    app_data_root: owner.app_data_root.to_string_lossy().into_owned(),
                    generation,
                    session_token_hash: proposed_hash,
                    core_pid: Some(running.pid),
                    started_at: running.started_at,
                };
                let desired_state = DesiredState {
                    core_should_be_running: true,
                    enable_tun_mode,
                    core_path: Some(validated.core.executable.to_string_lossy().into_owned()),
                    runtime_dir: Some(runtime_dir.to_string_lossy().into_owned()),
                    config_path: Some(config_path.to_string_lossy().into_owned()),
                    generation,
                    updated_at: desired::now_secs(),
                    persistence_error: None,
                };
                let desired_path = state.paths.desired_state_path(&owner.key);
                if let Err(error) = desired::persist(&desired_path, &desired_state) {
                    let _ = state.core.lock().await.stop().await;
                    clear_active_owner(&state).await;
                    return service_unavailable(format!(
                        "Failed to persist desired state: {error}"
                    ));
                }
                if let Err(error) = persist_active_owner(&state, active).await {
                    let _ = state.core.lock().await.stop().await;
                    clear_active_owner(&state).await;
                    let stopped = DesiredState {
                        core_should_be_running: false,
                        ..desired_state
                    };
                    if let Err(clear_error) = desired::persist(&desired_path, &stopped) {
                        eprintln!("service: failed to clear desired state after a failed start: {clear_error}");
                    }
                    return service_unavailable(format!(
                        "Failed to commit owner state: {error}"
                    ));
                }
                ok_json(StartClashResult {
                    session: OwnerSessionHandle { generation },
                    proxy_outcome: ProxyApplyOutcome::NotRequested,
                })
            }
        })
        .delete("/clash/stop", move |ctx: RequestContext| {
            let state = stop_state.clone();
            async move {
                let (request, owner) =
                    match authenticate_request::<AuthenticatedSessionRequest<()>>(&ctx) {
                        Ok(authenticated) => authenticated,
                        Err(response) => return Ok(response),
                    };
                let _mutation = state.mutation.lock().await;
                if let Err(error) =
                    require_active_session(&state, &owner, &request.session).await
                {
                    return service_error(error);
                }
                if let Err(error) = state.core.lock().await.stop().await {
                    return service_unavailable(format!("Failed to stop core: {error}"));
                }
                let desired_path = state.paths.desired_state_path(&owner.key);
                let mut desired_state = desired::load(&desired_path);
                desired_state.core_should_be_running = false;
                desired_state.generation = desired_state.generation.wrapping_add(1);
                desired_state.updated_at = desired::now_secs();
                if let Err(error) = desired::persist(&desired_path, &desired_state) {
                    return service_unavailable(format!(
                        "Failed to persist desired state: {error}"
                    ));
                }
                clear_active_owner(&state).await;
                ok_empty("Core stopped successfully")
            }
        })
        .put("/clash/stage-runtime", move |ctx: RequestContext| {
            let state = stage_state.clone();
            async move {
                let (request, owner) =
                    match authenticate_request::<AuthenticatedSessionRequest<RuntimeBundle>>(&ctx) {
                        Ok(authenticated) => authenticated,
                        Err(response) => return Ok(response),
                    };
                let _mutation = state.mutation.lock().await;
                if let Err(error) =
                    require_active_session(&state, &owner, &request.session).await
                {
                    return service_error(error);
                }
                let running = match state.core.lock().await.running_core() {
                    Some(running) => running,
                    None => {
                        return ok_json(StageRuntimeOutcome::RestartRequired {
                            reason: StageRejection::CoreNotRunning,
                        });
                    }
                };
                let validated = match runtime::validate_bundle(&state.paths, &owner, &request.payload) {
                    Ok(validated) => validated,
                    Err(error) => return service_error(error),
                };
                if validated.core.executable != running.core_path {
                    return ok_json(StageRuntimeOutcome::RestartRequired {
                        reason: StageRejection::CorePathChanged,
                    });
                }
                let owner_root = state.paths.owner_root_for(&owner.identity);
                match runtime::materialize_runtime(
                    &state.paths,
                    &owner,
                    &validated,
                    &owner_root,
                ) {
                    Ok(config_path) => {
                        let desired_path = state.paths.desired_state_path(&owner.key);
                        let mut desired_state = desired::load(&desired_path);
                        desired_state.enable_tun_mode =
                            desired::tun_enabled_in_yaml(&request.payload.yaml);
                        desired_state.config_path =
                            Some(config_path.to_string_lossy().into_owned());
                        desired_state.updated_at = desired::now_secs();
                        if let Err(error) = desired::persist(&desired_path, &desired_state) {
                            eprintln!(
                                "service: failed to update desired state after staging the runtime: {error}"
                            );
                        }
                        ok_json(StageRuntimeOutcome::Staged {
                            config_path: config_path.to_string_lossy().into_owned(),
                        })
                    }
                    Err(error) => ok_json(StageRuntimeOutcome::RestartRequired {
                        reason: StageRejection::RuntimeUnwritable {
                            detail: error.message,
                        },
                    }),
                }
            }
        })
        .get("/clash/logs", move |ctx: RequestContext| {
            let state = logs_state.clone();
            async move {
                let (_request, owner) =
                    match authenticate_request::<AuthenticatedRequest<()>>(&ctx) {
                        Ok(authenticated) => authenticated,
                        Err(response) => return Ok(response),
                    };
                if let Err(error) = require_active_owner(&state, &owner).await {
                    return service_error(error);
                }
                let logs = state.core.lock().await.logs();
                ok_json(logs)
            }
        })
        .get("/clash/log-snapshot", move |ctx: RequestContext| {
            let state = snapshot_state.clone();
            async move {
                let (_request, owner) =
                    match authenticate_request::<AuthenticatedRequest<()>>(&ctx) {
                        Ok(authenticated) => authenticated,
                        Err(response) => return Ok(response),
                    };
                if let Err(error) = require_active_owner(&state, &owner).await {
                    return service_error(error);
                }
                let path = state.paths.for_owner(&owner.identity).core_log_path();
                match read_log_snapshot(&path) {
                    Ok(snapshot) => ok_json(snapshot),
                    Err(error) => {
                        service_unavailable(format!("Failed to read core log snapshot: {error}"))
                    }
                }
            }
        })
        .get("/clash/runtime-file", move |_ctx: RequestContext| async move {
            unsupported("/clash/runtime-file")
        })
        .put("/system-proxy", move |_ctx: RequestContext| async move {
            unsupported("/system-proxy")
        })
        .put("/writer", move |_ctx: RequestContext| async move {
            unsupported("/writer")
        })
}

#[cfg(unix)]
fn ensure_root_dir(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    if let Err(error) = std::fs::create_dir_all(path)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("failed to create {}: {error}", path.display()));
    }
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("{} is not a real directory", path.display()));
    }
    if unsafe { libc::geteuid() } == 0 && metadata.uid() != 0 {
        return Err(format!(
            "{} is owned by uid {}, expected root",
            path.display(),
            metadata.uid()
        ));
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|error| format!("failed to set permissions on {}: {error}", path.display()))?;
    Ok(())
}

#[cfg(windows)]
fn ensure_root_dir(path: &Path, _mode: u32) -> Result<(), String> {
    super::windows::ensure_private_directory(path)
}

#[cfg(unix)]
async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut sigint = signal(SignalKind::interrupt()).expect("install SIGINT handler");
    let mut sigterm = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    tokio::select! {
        _ = sigint.recv() => {}
        _ = sigterm.recv() => {}
    }
}

#[cfg(windows)]
async fn shutdown_signal() {
    let mut ctrl_c = tokio::signal::windows::ctrl_c().expect("install Ctrl+C handler");
    let mut shutdown = tokio::signal::windows::ctrl_shutdown().expect("install shutdown handler");
    tokio::select! {
        _ = ctrl_c.recv() => {}
        _ = shutdown.recv() => {}
    }
}

#[cfg(unix)]
async fn cleanup_stale_socket(socket: &Path) -> Result<(), String> {
    if !socket.exists() {
        return Ok(());
    }
    match tokio::time::timeout(
        Duration::from_millis(500),
        tokio::net::UnixStream::connect(socket),
    )
    .await
    {
        Ok(Ok(_)) => Err(format!(
            "IPC socket {} is already served by another process",
            socket.display()
        )),
        _ => {
            std::fs::remove_file(socket)
                .map_err(|error| format!("failed to remove stale socket {}: {error}", socket.display()))
        }
    }
}

#[cfg(windows)]
async fn cleanup_stale_socket(_socket: &Path) -> Result<(), String> {
    Ok(())
}

/// Runs the daemon until SIGTERM/SIGINT, stopping the core and cleaning up the
/// socket on the way out.
pub async fn run_server(paths: ServicePaths) -> Result<(), String> {
    run_server_until(paths, shutdown_signal()).await
}

/// Runs the daemon until `shutdown` resolves (used by the Windows SCM handler and
/// the Unix signal path alike).
pub async fn run_server_until<F>(paths: ServicePaths, shutdown: F) -> Result<(), String>
where
    F: Future<Output = ()>,
{
    #[cfg(unix)]
    if unsafe { libc::geteuid() } != 0 {
        return Err("clash-verge-nsh-service must run as root".into());
    }
    #[cfg(windows)]
    super::windows::append_service_log(&format!(
        "run_server_until starting state={} runtime={}",
        paths.state_dir.display(),
        paths.runtime_dir.display()
    ));
    ensure_root_dir(&paths.state_dir, 0o700)?;
    ensure_root_dir(&paths.state_dir.join("users"), 0o700)?;
    ensure_root_dir(&paths.state_dir.join("logs"), 0o700)?;
    ensure_root_dir(&paths.runtime_dir, 0o755)?;

    let lock_path = paths.owner_lock_path();
    let mut lock_options = std::fs::OpenOptions::new();
    lock_options.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        lock_options.mode(0o600);
    }
    let lock_file = lock_options
        .open(&lock_path)
        .map_err(|error| format!("failed to open service owner lock {}: {error}", lock_path.display()))?;
    match lock_file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err("another clash-verge-nsh-service instance already owns the lock".into());
        }
        Err(std::fs::TryLockError::Error(error)) => {
            return Err(format!("failed to acquire service owner lock: {error}"));
        }
    }

    cleanup_stale_socket(&paths.socket_path).await?;
    let state = AppState::new(paths.clone());
    if let Err(error) = state.restore_desired_state().await {
        eprintln!(
            "service: desired-state restore failed; keeping IPC available: {error}"
        );
    }
    eprintln!(
        "clash-verge-nsh-service {BUILD_VERSION}: serving {}",
        paths.socket_path.display()
    );
    let router = build_router(state.clone());
    let server = IpcHttpServer::with_config(
        &paths.socket_path,
        ServerConfig {
            shutdown_timeout: Duration::ZERO,
            write_timeout: HANDLER_TIMEOUT,
            ..ServerConfig::default()
        },
    )
    .map_err(|error| {
        #[cfg(windows)]
        super::windows::append_service_log(&format!("failed to create IPC server: {error}"));
        format!("failed to create IPC server: {error}")
    })?;
    #[cfg(unix)]
    let server = server.with_listener_mode(0o666);
    #[cfg(windows)]
    let server = server.with_listener_security_descriptor(super::windows::CONTROL_PIPE_SDDL);
    let mut server = server.router(router);
    #[cfg(windows)]
    super::windows::append_service_log("IPC server configured; serving");
    let shutdown_handle = server.shutdown_handle();
    let mut serve = tokio::spawn(async move { server.serve().await });

    tokio::pin!(shutdown);
    let server_failure = tokio::select! {
        _ = &mut shutdown => None,
        result = &mut serve => match result {
            Ok(Ok(())) => Some("IPC server exited unexpectedly".to_owned()),
            Ok(Err(error)) => Some(format!("IPC server failed: {error}")),
            Err(error) => Some(format!("IPC server task failed: {error}")),
        },
    };

    shutdown_handle.shutdown();
    state.core.lock().await.shutdown().await;
    #[cfg(unix)]
    let _ = std::fs::remove_file(&paths.socket_path);
    let _ = tokio::time::timeout(Duration::from_secs(2), &mut serve).await;
    drop(lock_file);
    match server_failure {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::service::native::{
        get_clash_logs, get_status, inspect_installation, magic, start_clash, stop_clash,
        version,
    };
    use clash_verge_service_ipc::{CoreAvailability, OwnerSessionProof, RuntimeAsset};

    struct TestServer {
        _temp: tempfile::TempDir,
        paths: ServicePaths,
        home: std::path::PathBuf,
        shutdown: kode_bridge::HttpServerShutdown,
        handle: tokio::task::JoinHandle<kode_bridge::Result<()>>,
    }

    impl TestServer {
        async fn stop(self) {
            self.shutdown.shutdown();
            let _ = tokio::time::timeout(Duration::from_secs(2), self.handle).await;
        }
    }

    async fn start_test_server() -> TestServer {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().canonicalize().expect("canonical");
        let state_dir = root.join("state");
        let runtime_dir = root.join("run");
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&state_dir).unwrap();
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let uid = unsafe { libc::geteuid() };
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
        let paths = ServicePaths::with_roots(&state_dir, &runtime_dir);
        let paths = ServicePaths {
            trusted_owner_uid: None,
            ..paths
        };
        std::fs::create_dir_all(paths.core_dir()).unwrap();
        let approved = paths.core_dir().join("verge-mihomo");
        let core_bytes = b"#!/bin/sh\nexit 0\n";
        std::fs::write(&approved, core_bytes).unwrap();
        let client_core = home.join("verge-mihomo");
        std::fs::write(&client_core, core_bytes).unwrap();
        let manifest = runtime::InstallManifest {
            service_version: BUILD_VERSION.into(),
            protocol: ProtocolVersion::current(),
            service_sha256: "00".repeat(32),
            cores: vec![runtime::InstalledCore {
                name: "verge-mihomo".into(),
                sha256: runtime::sha256_bytes(core_bytes),
            }],
        };
        std::fs::write(paths.manifest_path(), serde_json::to_vec(&manifest).unwrap()).unwrap();
        let _ = uid;
        let state = AppState::new(paths.clone());
        let router = build_router(state);
        let mut server = IpcHttpServer::with_config(
            &paths.socket_path,
            ServerConfig {
                shutdown_timeout: Duration::ZERO,
                ..ServerConfig::default()
            },
        )
        .expect("server")
        .with_listener_mode(0o666)
        .router(router);
        let shutdown = server.shutdown_handle();
        let handle = tokio::spawn(async move { server.serve().await });
        for _ in 0..100 {
            if magic(&paths).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(magic(&paths).await.is_ok(), "test server should answer magic");
        TestServer {
            _temp: temp,
            paths,
            home,
            shutdown,
            handle,
        }
    }

    fn owner_credentials(home: &Path) -> OwnerCredentials {
        OwnerCredentials {
            identity: OwnerIdentity::Unix {
                uid: unsafe { libc::geteuid() },
                gid: unsafe { libc::getegid() },
            },
            app_data_dir: home.canonicalize().unwrap().to_string_lossy().into_owned(),
            token: None,
        }
    }

    fn request(home: &Path, token: &str, assets: Vec<RuntimeAsset>) -> StartClashRequest {
        StartClashRequest {
            runtime: RuntimeBundle {
                yaml: "mode: rule\n".into(),
                assets,
                remote_providers: vec![],
                core_path: home.join("verge-mihomo").to_string_lossy().into_owned(),
            },
            proposed_session_token: token.into(),
            macos_proxy: None,
        }
    }

    #[tokio::test]
    async fn magic_version_and_protocol_headers_behave_like_upstream() {
        let server = start_test_server().await;
        let raw = kode_bridge::IpcHttpClient::new(&server.paths.socket_path).unwrap();
        let without = raw.get("/magic").send().await.unwrap();
        assert_eq!(without.status(), 401);
        let bad = raw
            .get("/magic")
            .header(crate::service::protocol::MAGIC_HEADER, "wrong")
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), 401);
        // /version also requires magic; without it is 401.
        let no_magic = raw.get("/version").send().await.unwrap();
        assert_eq!(no_magic.status(), 401);

        let info = version(&server.paths).await.expect("version");
        assert_eq!(info.protocol, ProtocolVersion::current());
        assert_eq!(info.build_version, BUILD_VERSION);

        // A protected route with an old protocol revision must return ProtocolMismatch(1007).
        let credentials = owner_credentials(&server.home);
        let body = serde_json::to_value(AuthenticatedRequest {
            credentials: credentials.clone(),
            payload: (),
        })
        .unwrap();
        let response = raw
            .get("/status")
            .header(SERVICE_PROTOCOL_HEADER, "1.0")
            .json_body(&body)
            .send()
            .await
            .unwrap();
        let parsed: Response<()> = response.json().unwrap();
        assert_eq!(parsed.code, ServiceErrorCode::ProtocolMismatch as u16);
        server.stop().await;
    }

    #[tokio::test]
    async fn status_rejects_forged_uid_and_unowned_app_root() {
        let server = start_test_server().await;
        let real = owner_credentials(&server.home);

        let forged = OwnerCredentials {
            identity: OwnerIdentity::Unix {
                uid: real_uid().wrapping_add(1),
                gid: real_gid(),
            },
            ..real.clone()
        };
        let error = get_status(&server.paths, &forged)
            .await
            .expect_err("forged uid must be refused");
        assert_eq!(error.code, ServiceErrorCode::UnauthorizedOwner as u16);

        // A root-owned directory declared by a non-root uid (or vice versa).
        let unowned_root = if unsafe { libc::geteuid() } != 0 {
            "/".to_owned()
        } else {
            let dir = server._temp.path().join("foreign-root");
            std::fs::create_dir_all(&dir).unwrap();
            unsafe {
                libc::chown(
                    std::ffi::CString::new(dir.to_str().unwrap()).unwrap().as_ptr(),
                    1,
                    1,
                );
            }
            dir.to_string_lossy().into_owned()
        };
        let wrong_root = OwnerCredentials {
            app_data_dir: unowned_root,
            ..real.clone()
        };
        let error = get_status(&server.paths, &wrong_root)
            .await
            .expect_err("unowned root must be refused");
        assert_eq!(error.code, ServiceErrorCode::AppDataRootNotOwned as u16);

        let ok = get_status(&server.paths, &real).await.expect("status");
        assert!(!ok.is_active);
        assert_eq!(ok.service_state, ServiceLifecycleState::Running);
        server.stop().await;
    }

    fn real_uid() -> u32 {
        unsafe { libc::geteuid() }
    }

    fn real_gid() -> u32 {
        unsafe { libc::getegid() }
    }

    #[tokio::test]
    async fn start_rejects_traversal_symlinks_digest_mismatch_and_bad_tokens() {
        let server = start_test_server().await;
        let credentials = owner_credentials(&server.home);
        let token = "ab".repeat(32);

        // Path traversal destination -> InvalidRuntimeAsset(1004).
        let asset = server.home.join("asset.txt");
        std::fs::write(&asset, b"data").unwrap();
        let traversal = request(
            &server.home,
            &token,
            vec![RuntimeAsset {
                source: asset.to_string_lossy().into(),
                destination: "../escape".into(),
            }],
        );
        let error = start_clash(&server.paths, &credentials, &traversal)
            .await
            .expect_err("traversal must be refused");
        assert_eq!(error.code, ServiceErrorCode::InvalidRuntimeAsset as u16);

        // Symlink asset source -> InvalidRuntimeAsset(1004).
        let outside = server._temp.path().join("outside.txt");
        std::fs::write(&outside, b"secret").unwrap();
        let link = server.home.join("link.txt");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let symlinked = request(
            &server.home,
            &token,
            vec![RuntimeAsset {
                source: link.to_string_lossy().into(),
                destination: "rules/link.yaml".into(),
            }],
        );
        let error = start_clash(&server.paths, &credentials, &symlinked)
            .await
            .expect_err("symlink asset must be refused");
        assert_eq!(error.code, ServiceErrorCode::InvalidRuntimeAsset as u16);

        // Asset outside app data root -> InvalidRuntimeAsset(1004).
        let outside_asset = request(
            &server.home,
            &token,
            vec![RuntimeAsset {
                source: outside.to_string_lossy().into(),
                destination: "rules/outside.yaml".into(),
            }],
        );
        let error = start_clash(&server.paths, &credentials, &outside_asset)
            .await
            .expect_err("outside asset must be refused");
        assert_eq!(error.code, ServiceErrorCode::InvalidRuntimeAsset as u16);

        // Invalid proposed session token -> 400.
        let bad_token = request(&server.home, &"not-hex".repeat(8), vec![]);
        let error = start_clash(&server.paths, &credentials, &bad_token)
            .await
            .expect_err("bad token must be refused");
        assert_eq!(error.code, 400);

        // Tampered approved core digest in the install manifest -> InvalidInstallLocation(1003).
        let manifest_path = server.paths.manifest_path();
        let mut manifest: runtime::InstallManifest =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        manifest.cores[0].sha256 = "11".repeat(32);
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let normal = request(&server.home, &token, vec![]);
        let error = start_clash(&server.paths, &credentials, &normal)
            .await
            .expect_err("digest mismatch must be refused");
        assert_eq!(error.code, ServiceErrorCode::InvalidInstallLocation as u16);

        // No owner became active; logs are NotActive(1002) and stop is StaleOwnerSession(1008).
        let not_active = get_clash_logs(&server.paths, &credentials)
            .await
            .expect_err("logs need an active owner");
        assert_eq!(not_active.code, ServiceErrorCode::NotActive as u16);
        let stale = stop_clash(
            &server.paths,
            &credentials,
            &OwnerSessionProof {
                generation: 1,
                token: token.clone(),
            },
        )
        .await
        .expect_err("no session is active");
        assert_eq!(stale.code, ServiceErrorCode::StaleOwnerSession as u16);
        server.stop().await;
    }

    #[tokio::test]
    async fn installation_inspection_is_authenticated_by_magic_and_reports_digest() {
        let server = start_test_server().await;
        let requirement = CoreRequirement {
            name: "verge-mihomo".into(),
            sha256: None,
        };
        let status = inspect_installation(&server.paths, &[requirement], true)
            .await
            .expect("installation");
        assert_eq!(status.service_sha256.len(), 64);
        assert!(status.service_sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(status.protocol.build_version, BUILD_VERSION);
        assert_eq!(status.cores.len(), 1);
        assert_eq!(status.cores[0].availability, CoreAvailability::Ready);
        assert!(!status.core_busy);

        let without_digest = inspect_installation(
            &server.paths,
            &[CoreRequirement {
                name: "verge-mihomo".into(),
                sha256: Some("00".repeat(32)),
            }],
            false,
        )
        .await
        .expect("installation");
        assert!(without_digest.service_sha256.is_empty());
        assert_eq!(
            without_digest.cores[0].availability,
            CoreAvailability::DigestMismatch
        );

        // Wrong core name is rejected in the inspection rather than executed.
        let rejected = inspect_installation(
            &server.paths,
            &[CoreRequirement {
                name: "other".into(),
                sha256: None,
            }],
            false,
        )
        .await
        .expect("installation");
        assert!(matches!(
            rejected.cores[0].availability,
            CoreAvailability::Rejected { .. }
        ));
        server.stop().await;
    }

    #[tokio::test]
    async fn start_failure_releases_guard_and_leaves_no_active_owner() {
        let server = start_test_server().await;
        let credentials = owner_credentials(&server.home);
        // Replace the approved core with /bin/true: it exits before opening a socket.
        let true_bytes = std::fs::read("/bin/true").expect("/bin/true");
        std::fs::write(server.paths.core_dir().join("verge-mihomo"), &true_bytes).unwrap();
        let mut manifest: runtime::InstallManifest =
            serde_json::from_slice(&std::fs::read(server.paths.manifest_path()).unwrap()).unwrap();
        manifest.cores[0].sha256 = runtime::sha256_bytes(&true_bytes);
        std::fs::write(
            server.paths.manifest_path(),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        std::fs::write(server.home.join("verge-mihomo"), &true_bytes).unwrap();

        let token = "cd".repeat(32);
        let start = request(&server.home, &token, vec![]);
        let error = start_clash(&server.paths, &credentials, &start)
            .await
            .expect_err("exiting core must fail the start");
        assert_eq!(error.code, ServiceErrorCode::OwnerSwitchFailed as u16);
        assert!(
            !CoreExecutionGuard::is_held().unwrap(),
            "failed start must release the execution guard"
        );
        let status = get_status(&server.paths, &credentials).await.expect("status");
        assert!(!status.is_active);
        assert_eq!(status.core_pid, None);
        server.stop().await;
    }

    #[tokio::test]
    async fn stage_runtime_without_session_is_stale_and_paths_never_touch_upstream() {
        let server = start_test_server().await;
        let credentials = owner_credentials(&server.home);
        let bundle = RuntimeBundle {
            yaml: "mode: rule\n".into(),
            assets: vec![],
            remote_providers: vec![],
            core_path: server.home.join("verge-mihomo").to_string_lossy().into_owned(),
        };
        let error = crate::service::native::stage_runtime(
            &server.paths,
            &credentials,
            &OwnerSessionProof {
                generation: 1,
                token: "ef".repeat(32),
            },
            &bundle,
        )
        .await
        .expect_err("stale session");
        assert_eq!(error.code, ServiceErrorCode::StaleOwnerSession as u16);

        // Our paths never alias any upstream clash-verge-service path.
        assert!(!ServicePaths::is_upstream_path(&server.paths.socket_path));
        assert!(!ServicePaths::is_upstream_path(&server.paths.state_dir));
        assert!(!ServicePaths::is_upstream_path(&server.paths.unit_path));
        server.stop().await;
    }

}
