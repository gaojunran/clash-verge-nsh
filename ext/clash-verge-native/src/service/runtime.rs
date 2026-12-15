//! Runtime bundle validation and the root-owned runtime generation.
//!
//! The rules follow upstream `clash_verge_service_ipc` 2.8.2
//! (`runtime_generation/assets.rs`, `staging.rs`, `source.rs`,
//! `trusted_core_location.rs`): asset sources must be canonical regular files
//! inside the authenticated app root opened without following symlinks,
//! destinations must be non-traversing relative paths not owned by the service,
//! and only installer-approved cores whose root-ownership chain and SHA-256 match
//! the install manifest can run.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{File, OpenOptions},
    io::Write as _,
    path::{Component, Path, PathBuf},
};
#[cfg(unix)]
use std::{
    os::fd::{AsRawFd as _, FromRawFd as _},
    os::unix::ffi::OsStrExt as _,
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
};

use clash_verge_service_ipc::{
    CoreAvailability, CoreRequirement, ProtocolVersion, RemoteProvider, RuntimeBundle,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::auth::{AuthenticatedOwner, ServiceError};

pub const RUNTIME_CONFIG_FILE: &str = "config.yaml";
pub const RUNTIME_MANIFEST_FILE: &str = ".runtime-manifest.json";
pub const STAGING_TEMP_INFIX: &str = ".staging-";
pub const INSTALLED_CORE_NAMES: [&str; 2] = ["verge-mihomo", "verge-mihomo-alpha"];

/// File name of an approved core on this platform (`verge-mihomo.exe` on Windows).
pub fn core_file_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// Maps a core file name to the logical core name in manifests/requirements.
pub fn logical_core_name(file_name: &str) -> Option<&'static str> {
    INSTALLED_CORE_NAMES
        .into_iter()
        .find(|name| core_file_name(name) == file_name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledCore {
    pub name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallManifest {
    pub service_version: String,
    pub protocol: ProtocolVersion,
    pub service_sha256: String,
    pub cores: Vec<InstalledCore>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetRecord {
    pub source: String,
    pub len: u64,
    pub mtime_ns: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuntimeManifest {
    #[serde(default)]
    pub assets: BTreeMap<String, AssetRecord>,
    #[serde(default)]
    pub remote_providers: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct ApprovedCore {
    pub executable: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ValidatedAsset {
    pub source: String,
    pub source_path: PathBuf,
    pub destination: String,
    pub len: u64,
    pub mtime_ns: Option<u64>,
    pub modified: Option<std::time::SystemTime>,
}

#[derive(Debug, Clone)]
pub struct ValidatedRemote {
    pub destination: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct ValidatedBundle {
    pub yaml: String,
    pub assets: Vec<ValidatedAsset>,
    pub remote_providers: Vec<ValidatedRemote>,
    pub core: ApprovedCore,
    pub manifest: RuntimeManifest,
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    use std::io::Read as _;
    let mut file = File::open(path).map_err(|error| format!("could not open {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("could not read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn read_install_manifest(paths: &super::paths::ServicePaths) -> Result<InstallManifest, ServiceError> {
    let path = paths.manifest_path();
    let metadata = std::fs::symlink_metadata(&path).map_err(|error| {
        ServiceError::invalid_location(format!(
            "the service install manifest {} is unavailable: {error}",
            path.display()
        ))
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ServiceError::invalid_location(
            "the service install manifest is not an ordinary file",
        ));
    }
    let bytes = std::fs::read(&path).map_err(|error| {
        ServiceError::invalid_location(format!(
            "could not read the service install manifest: {error}"
        ))
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        ServiceError::invalid_location(format!("the service install manifest is invalid: {error}"))
    })
}

/// Every component from the core file up to `stop_after` (or `/` when `None`)
/// must be owned by `expected_uid` and must not be writable by group or other
/// (upstream Linux rule).
#[cfg(unix)]
pub fn require_trusted_core_chain(
    canonical: &Path,
    expected_uid: u32,
    stop_after: Option<&Path>,
) -> Result<(), ServiceError> {
    for component in canonical.ancestors() {
        let metadata = std::fs::symlink_metadata(component).map_err(|error| {
            ServiceError::invalid_location(format!(
                "failed to inspect core path {:?}: {error}",
                component
            ))
        })?;
        if metadata.uid() != expected_uid {
            return Err(ServiceError::invalid_location(format!(
                "core path {:?} is not owned by uid {expected_uid}",
                component
            )));
        }
        if metadata.mode() & 0o022 != 0 {
            return Err(ServiceError::invalid_location(format!(
                "core path {:?} is writable by group or other",
                component
            )));
        }
        if stop_after == Some(component) {
            break;
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn require_trusted_core_chain(
    canonical: &Path,
    _expected_uid: u32,
    stop_after: Option<&Path>,
) -> Result<(), ServiceError> {
    for component in canonical.ancestors() {
        let metadata = std::fs::symlink_metadata(component).map_err(|error| {
            ServiceError::invalid_location(format!(
                "failed to inspect core path {:?}: {error}",
                component
            ))
        })?;
        if metadata.file_type().is_symlink() {
            return Err(ServiceError::invalid_location(format!(
                "core path {:?} is a reparse point",
                component
            )));
        }
        if stop_after == Some(component) {
            break;
        }
    }
    Ok(())
}

fn canonical_regular_file(path: &Path, label: &str) -> Result<PathBuf, ServiceError> {
    if !path.is_absolute() {
        return Err(ServiceError::invalid_asset(format!(
            "{label} path must be absolute"
        )));
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        ServiceError::invalid_asset(format!("{label} is unavailable: {error}"))
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ServiceError::invalid_asset(format!(
            "{label} must be an ordinary file"
        )));
    }
    std::fs::canonicalize(path)
        .map_err(|error| ServiceError::invalid_asset(format!("failed to canonicalize {label}: {error}")))
}

fn approved_core_path(paths: &super::paths::ServicePaths, name: &str) -> Result<PathBuf, ServiceError> {
    if !INSTALLED_CORE_NAMES.contains(&name) {
        return Err(ServiceError::invalid_location(format!(
            "unsupported core name {name:?}; only {} are allowed",
            INSTALLED_CORE_NAMES.join(" and ")
        )));
    }
    let file_name = core_file_name(name);
    if file_name.ends_with(".next") || file_name.ends_with(".old") {
        return Err(ServiceError::invalid_location(format!(
            "core name {name:?} carries an installer bookkeeping suffix"
        )));
    }
    let core_dir = paths.core_dir();
    let approved = core_dir.join(&file_name);
    if approved.parent() != Some(core_dir.as_path()) {
        return Err(ServiceError::invalid_location(format!(
            "core name {name:?} does not name a file in {core_dir:?}"
        )));
    }
    let metadata = std::fs::symlink_metadata(&approved).map_err(|error| {
        ServiceError::invalid_location(format!(
            "no administrator-approved copy of {name:?} is installed in {core_dir:?} ({error}); \
             run `clash-verge-nsh-service install` with --core to stage it"
        ))
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ServiceError::invalid_location(format!(
            "approved core {approved:?} is not an ordinary file"
        )));
    }
    let canonical = canonical_path(&approved).map_err(|error| {
        ServiceError::invalid_location(format!(
            "failed to canonicalize approved core {approved:?}: {error}"
        ))
    })?;
    if let Some(expected_uid) = paths.trusted_owner_uid {
        require_trusted_core_chain(&canonical, expected_uid, None)?;
    }
    Ok(canonical)
}

fn verify_approved_core_digest(
    paths: &super::paths::ServicePaths,
    name: &str,
    executable: &Path,
) -> Result<String, ServiceError> {
    let manifest = read_install_manifest(paths)?;
    let installed = manifest
        .cores
        .iter()
        .find(|core| core.name == name)
        .ok_or_else(|| {
            ServiceError::invalid_location(format!(
                "the install manifest records no approved digest for {name:?}"
            ))
        })?;
    let expected = installed.sha256.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ServiceError::invalid_location(
            "the install manifest carries an invalid core SHA-256",
        ));
    }
    let actual = sha256_file(executable).map_err(ServiceError::invalid_location)?;
    if actual != expected {
        return Err(ServiceError::invalid_location(format!(
            "approved core {name:?} digest {actual} does not match the install manifest {expected}"
        )));
    }
    Ok(actual)
}

/// Resolves a client core path to the installer-approved copy and verifies it.
pub fn validate_core_path(
    paths: &super::paths::ServicePaths,
    core_path: &str,
) -> Result<ApprovedCore, ServiceError> {
    let client_path = Path::new(core_path);
    if !client_path.is_absolute() {
        return Err(ServiceError::invalid_asset("core path must be absolute"));
    }
    let source = std::fs::canonicalize(client_path)
        .map_err(|error| ServiceError::invalid_asset(format!("failed to canonicalize core: {error}")))?;
    canonical_regular_file(&source, "core")?;
    let Some(file_name) = client_path.file_name().and_then(|name| name.to_str()) else {
        return Err(ServiceError::invalid_location(
            "core path has no valid file name",
        ));
    };
    let Some(name) = logical_core_name(file_name) else {
        return Err(ServiceError::invalid_location(format!(
            "unsupported core name {file_name:?}; only {} are allowed",
            INSTALLED_CORE_NAMES.join(" and ")
        )));
    };
    let executable = approved_core_path(paths, name)?;
    verify_approved_core_digest(paths, name, &executable)?;
    Ok(ApprovedCore { executable })
}

pub fn inspect_core(
    paths: &super::paths::ServicePaths,
    required: &CoreRequirement,
) -> CoreAvailability {
    if !INSTALLED_CORE_NAMES.contains(&required.name.as_str()) {
        return CoreAvailability::Rejected {
            reason: "unsupported core name".into(),
        };
    }
    let requested = paths.core_dir().join(core_file_name(&required.name));
    if matches!(std::fs::symlink_metadata(&requested), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return CoreAvailability::Missing;
    }
    let result = (|| -> Result<CoreAvailability, ServiceError> {
        let approved = approved_core_path(paths, &required.name)?;
        let actual = verify_approved_core_digest(paths, &required.name, &approved)?;
        if let Some(expected) = &required.sha256 {
            let expected = expected.trim().to_ascii_lowercase();
            if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(ServiceError::invalid_location("invalid SHA-256"));
            }
            if actual != expected {
                return Ok(CoreAvailability::DigestMismatch);
            }
        }
        Ok(CoreAvailability::Ready)
    })();
    result.unwrap_or_else(|error| CoreAvailability::Rejected {
        reason: error.message,
    })
}

pub fn validate_destination(destination: &str) -> Result<PathBuf, ServiceError> {
    let path = Path::new(destination);
    let lexical_traversal = destination.is_empty()
        || destination.contains('\\')
        || destination
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..");
    if lexical_traversal
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(ServiceError::invalid_asset(
            "runtime asset destination must be a non-traversing relative path",
        ));
    }
    Ok(path.to_path_buf())
}

fn is_staging_temporary(name: &str) -> bool {
    let Some(tail) = name
        .strip_prefix('.')
        .and_then(|rest| rest.rsplit_once(STAGING_TEMP_INFIX))
        .map(|(_, tail)| tail)
    else {
        return false;
    };
    matches!(tail.split_once('-'), Some((pid, sequence))
        if !pid.is_empty()
            && !sequence.is_empty()
            && pid.bytes().all(|byte| byte.is_ascii_digit())
            && sequence.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_windows_alias(name: &str) -> bool {
    if name.ends_with(['.', ' ']) || name.contains(':') {
        return true;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// Canonicalizes a validated destination, rejecting service-owned generation names.
pub fn destination_key(destination: &Path) -> Result<String, ServiceError> {
    let mut parts = Vec::new();
    for component in destination.components() {
        let Component::Normal(part) = component else {
            return Err(ServiceError::invalid_asset(
                "runtime asset destination must be a non-traversing relative path",
            ));
        };
        let part = part.to_string_lossy();
        if is_staging_temporary(&part) {
            return Err(ServiceError::invalid_asset(format!(
                "runtime asset destination {part:?} is reserved for staging temporaries"
            )));
        }
        if is_windows_alias(&part) {
            return Err(ServiceError::invalid_asset(format!(
                "runtime asset destination {part:?} names another file on Windows filesystems"
            )));
        }
        parts.push(part.into_owned());
    }
    match parts.as_slice() {
        [] => Err(ServiceError::invalid_asset(
            "runtime asset destination is empty",
        )),
        [only]
            if only.eq_ignore_ascii_case(RUNTIME_CONFIG_FILE)
                || only.eq_ignore_ascii_case(RUNTIME_MANIFEST_FILE) =>
        {
            Err(ServiceError::invalid_asset(format!(
                "runtime asset destination {only:?} is owned by the runtime generation"
            )))
        }
        _ => Ok(parts.join("/")),
    }
}

pub fn resolve_in_generation(generation: &Path, destination: &str) -> Result<PathBuf, ServiceError> {
    let key = destination_key(&validate_destination(destination)?)?;
    Ok(generation.join(key))
}

fn canonical_path(path: &Path) -> std::io::Result<PathBuf> {
    #[cfg(windows)]
    {
        super::windows::canonical_path(path).map_err(std::io::Error::other)
    }
    #[cfg(not(windows))]
    {
        std::fs::canonicalize(path)
    }
}

fn paths_equivalent(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy().eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

fn path_is_within(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let path = path.to_string_lossy().to_ascii_lowercase();
        let root = root.to_string_lossy().to_ascii_lowercase();
        path == root
            || path
                .strip_prefix(&root)
                .is_some_and(|rest| rest.starts_with(['\\', '/']))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

/// Validates an asset source: absolute, ordinary file, canonical (no symlink
/// component) and inside the authenticated app data root.
pub fn validate_source(owner: &AuthenticatedOwner, source: &str) -> Result<PathBuf, ServiceError> {
    let requested = Path::new(source);
    if !requested.is_absolute() {
        return Err(ServiceError::invalid_asset(
            "runtime asset path must be absolute",
        ));
    }
    let metadata = std::fs::symlink_metadata(requested)
        .map_err(|error| ServiceError::invalid_asset(format!("runtime asset is unavailable: {error}")))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(ServiceError::invalid_asset(
            "runtime asset must be an ordinary file",
        ));
    }
    let canonical = canonical_path(requested)
        .map_err(|error| ServiceError::invalid_asset(format!("failed to canonicalize runtime asset: {error}")))?;
    if !paths_equivalent(&canonical, requested) {
        return Err(ServiceError::invalid_asset(
            "runtime asset path contains a symlink or non-canonical component",
        ));
    }
    if !path_is_within(&canonical, &owner.app_data_root) {
        return Err(ServiceError::invalid_asset(
            "runtime asset is outside the authenticated application roots",
        ));
    }
    Ok(canonical)
}

/// Opens a validated asset by walking from `/` with `O_NOFOLLOW` at every
/// component, so a symlink swapped in after validation cannot redirect the read.
#[cfg(unix)]
pub fn open_runtime_asset(owner: &AuthenticatedOwner, source: &str) -> Result<File, ServiceError> {
    let source = validate_source(owner, source)?;
    let owner_uid = match owner.identity {
        clash_verge_service_ipc::OwnerIdentity::Unix { uid, .. } => uid,
        _ => {
            return Err(ServiceError::invalid_asset(
                "Unix asset requires a Unix owner",
            ));
        }
    };
    let failure = |error: std::io::Error| {
        ServiceError::invalid_asset(format!("failed to open runtime asset {source:?}: {error}"))
    };
    let mut parent = File::open("/").map_err(failure)?;
    let mut walked = PathBuf::from("/");
    let mut publicly_traversable = true;
    let mut components = source.components().peekable();
    while let Some(component) = components.next() {
        let Component::Normal(name) = component else {
            if component == Component::RootDir {
                continue;
            }
            return Err(ServiceError::invalid_asset(
                "runtime asset path is not canonical",
            ));
        };
        let last = components.peek().is_none();
        let name = std::ffi::CString::new(name.as_bytes())
            .map_err(|_| ServiceError::invalid_asset("asset path contains NUL"))?;
        let flags = libc::O_RDONLY
            | libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | if last { libc::O_NONBLOCK } else { libc::O_DIRECTORY };
        let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(failure(std::io::Error::last_os_error()));
        }
        let file = unsafe { File::from_raw_fd(fd) };
        let metadata = file.metadata().map_err(failure)?;
        walked.push(component.as_os_str());
        let caller_owned = metadata.uid() == owner_uid;
        if walked == owner.app_data_root && (!metadata.is_dir() || !caller_owned) {
            return Err(ServiceError::invalid_asset(
                "opened application root has an unexpected owner or type",
            ));
        }
        if !last && !caller_owned {
            publicly_traversable &= metadata.mode() & 0o011 == 0o011 && no_extended_acl(&file);
        }
        if last {
            let publicly_readable =
                publicly_traversable && metadata.mode() & 0o044 == 0o044 && no_extended_acl(&file);
            if !metadata.is_file() || (!caller_owned && !publicly_readable) {
                return Err(ServiceError::invalid_asset(
                    "opened runtime asset is not caller-owned or protected",
                ));
            }
            return Ok(file);
        }
        parent = file;
    }
    Err(ServiceError::invalid_asset(
        "runtime asset has no file component",
    ))
}

#[cfg(windows)]
pub fn open_runtime_asset(owner: &AuthenticatedOwner, source: &str) -> Result<File, ServiceError> {
    let source = validate_source(owner, source)?;
    let clash_verge_service_ipc::OwnerIdentity::Windows { sid } = &owner.identity else {
        return Err(ServiceError::invalid_asset(
            "Windows asset requires a Windows owner",
        ));
    };
    super::windows::open_asset_file(&source, sid.as_str()).map_err(ServiceError::invalid_asset)
}

#[cfg(target_os = "linux")]
fn no_extended_acl(file: &File) -> bool {
    // Linux posix_acl_access has no data when the file uses plain mode bits.
    let result = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            c"system.posix_acl_access".as_ptr(),
            std::ptr::null_mut(),
            0,
        )
    };
    result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENODATA)
}

#[cfg(target_os = "macos")]
fn no_extended_acl(file: &File) -> bool {
    unsafe extern "C" {
        fn acl_get_fd_np(fd: std::ffi::c_int, acl_type: std::ffi::c_int) -> *mut std::ffi::c_void;
        fn acl_free(object: *mut std::ffi::c_void) -> std::ffi::c_int;
    }
    const ACL_TYPE_EXTENDED: std::ffi::c_int = 0x0000_0100;
    let acl = unsafe { acl_get_fd_np(file.as_raw_fd(), ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        true
    } else {
        unsafe { acl_free(acl) };
        false
    }
}

pub fn validate_bundle(
    paths: &super::paths::ServicePaths,
    owner: &AuthenticatedOwner,
    bundle: &RuntimeBundle,
) -> Result<ValidatedBundle, ServiceError> {
    let core = validate_core_path(paths, &bundle.core_path)?;
    let mut assets = Vec::with_capacity(bundle.assets.len());
    let mut asset_keys = BTreeSet::new();
    let mut manifest = RuntimeManifest::default();
    for asset in &bundle.assets {
        let source_path = validate_source(owner, &asset.source)?;
        let destination = destination_key(&validate_destination(&asset.destination)?)?;
        if !asset_keys.insert(destination.clone()) {
            return Err(ServiceError::invalid_asset(format!(
                "runtime destination {destination:?} is declared as a copied asset twice"
            )));
        }
        let metadata = std::fs::metadata(&source_path).map_err(|error| {
            ServiceError::invalid_asset(format!(
                "failed to inspect runtime asset {:?}: {error}",
                asset.source
            ))
        })?;
        let mtime_ns = modified_nanos(&metadata);
        let modified = metadata.modified().ok();
        manifest.assets.insert(
            destination.clone(),
            AssetRecord {
                source: asset.source.clone(),
                len: metadata.len(),
                mtime_ns,
            },
        );
        assets.push(ValidatedAsset {
            source: asset.source.clone(),
            source_path,
            destination,
            len: metadata.len(),
            mtime_ns,
            modified,
        });
    }
    let remote_providers = declared_remote_providers(&bundle.remote_providers, &asset_keys)?;
    for provider in &remote_providers {
        manifest
            .remote_providers
            .insert(provider.destination.clone(), provider.url.clone());
    }
    Ok(ValidatedBundle {
        yaml: bundle.yaml.clone(),
        assets,
        remote_providers,
        core,
        manifest,
    })
}

fn declared_remote_providers(
    declared: &[RemoteProvider],
    asset_destinations: &BTreeSet<String>,
) -> Result<Vec<ValidatedRemote>, ServiceError> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for provider in declared {
        let destination = destination_key(&validate_destination(&provider.destination)?)?;
        if asset_destinations.contains(&destination) {
            return Err(ServiceError::invalid_asset(format!(
                "runtime destination {destination:?} is declared both as a copied asset and as a remote provider"
            )));
        }
        match seen.entry(destination) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(provider.url.clone());
            }
            std::collections::btree_map::Entry::Occupied(slot) if slot.get() == &provider.url => {}
            std::collections::btree_map::Entry::Occupied(slot) => {
                return Err(ServiceError::invalid_asset(format!(
                    "runtime destination {:?} is declared for two different provider sources",
                    slot.key()
                )));
            }
        }
    }
    Ok(seen
        .into_iter()
        .map(|(destination, url)| ValidatedRemote { destination, url })
        .collect())
}

fn modified_nanos(metadata: &std::fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_nanos() as u64)
}

fn ensure_private_dir(path: &Path, expected_uid: u32) -> Result<(), ServiceError> {
    #[cfg(windows)]
    {
        let _ = expected_uid;
        return super::windows::ensure_private_directory(path).map_err(ServiceError::invalid_asset);
    }
    #[cfg(unix)]
    {
        if let Err(error) = std::fs::create_dir_all(path)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(ServiceError::invalid_asset(format!(
                "failed to create directory {}: {error}",
                path.display()
            )));
        }
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|error| ServiceError::invalid_asset(format!("failed to inspect {}: {error}", path.display())))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(ServiceError::invalid_asset(format!(
                "{} is not a real directory",
                path.display()
            )));
        }
        if metadata.uid() != expected_uid {
            return Err(ServiceError::invalid_asset(format!(
                "{} is owned by uid {}, expected {expected_uid}",
                path.display(),
                metadata.uid()
            )));
        }
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).map_err(|error| {
            ServiceError::invalid_asset(format!("failed to secure {}: {error}", path.display()))
        })?;
        Ok(())
    }
}

/// Creates/validates the parent directory of a destination inside the generation.
fn ensure_generation_parent(
    generation: &Path,
    destination: &str,
    expected_uid: u32,
) -> Result<PathBuf, ServiceError> {
    let validated = validate_destination(destination)?;
    let key = destination_key(&validated)?;
    let mut current = generation.to_path_buf();
    let parts: Vec<&str> = key.split('/').collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        current.push(part);
        if let Err(error) = std::fs::create_dir(&current)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(ServiceError::invalid_asset(format!(
                "failed to create runtime directory {}: {error}",
                current.display()
            )));
        }
        let metadata = std::fs::symlink_metadata(&current).map_err(|error| {
            ServiceError::invalid_asset(format!("failed to inspect {}: {error}", current.display()))
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(ServiceError::invalid_asset(format!(
                "runtime directory {} has an unexpected owner or type",
                current.display()
            )));
        }
        #[cfg(unix)]
        {
            if metadata.uid() != expected_uid {
                return Err(ServiceError::invalid_asset(format!(
                    "runtime directory {} has an unexpected owner or type",
                    current.display()
                )));
            }
            std::fs::set_permissions(&current, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| ServiceError::invalid_asset(error.to_string()))?;
        }
        #[cfg(windows)]
        let _ = expected_uid;
    }
    Ok(current.join(parts.last().copied().unwrap_or("config.yaml")))
}

fn staging_path(destination: &Path, sequence: u64) -> PathBuf {
    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "staged".into());
    destination.with_file_name(format!(
        ".{name}.staging-{}-{sequence}",
        std::process::id()
    ))
}

fn write_atomically(path: &Path, contents: &[u8], mode: u32) -> std::io::Result<()> {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staged = staging_path(path, sequence);
    let result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            options.mode(mode);
        }
        let mut file = options.open(&staged)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&staged, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

fn read_runtime_manifest(generation: &Path) -> Result<RuntimeManifest, String> {
    let path = generation.join(RUNTIME_MANIFEST_FILE);
    let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("manifest is not an ordinary file".into());
    }
    let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

fn copy_asset(source: &mut File, destination: &Path, modified: Option<std::time::SystemTime>) -> std::io::Result<()> {
    use std::io::Seek as _;
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staged = staging_path(destination, sequence);
    let result = (|| -> std::io::Result<()> {
        source.seek(std::io::SeekFrom::Start(0))?;
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            options.mode(0o600);
        }
        let mut output = options.open(&staged)?;
        std::io::copy(source, &mut output)?;
        output.flush()?;
        if let Some(modified) = modified
            && let Err(error) = output.set_modified(modified)
        {
            eprintln!("service: could not keep runtime asset mtime: {error}");
        }
        output.sync_all()?;
        drop(output);
        let metadata = std::fs::symlink_metadata(destination);
        if let Ok(existing) = metadata
            && (existing.is_dir() || existing.file_type().is_symlink())
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "destination is not an ordinary file",
            ));
        }
        std::fs::rename(&staged, destination)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

/// Writes the validated bundle into `runtime_dir` atomically, committing
/// `config.yaml` last so a failure leaves the previous configuration in place.
pub fn materialize_runtime(
    paths: &super::paths::ServicePaths,
    owner: &AuthenticatedOwner,
    validated: &ValidatedBundle,
    owner_root: &Path,
) -> Result<PathBuf, ServiceError> {
    #[cfg(unix)]
    let expected_uid = paths.trusted_owner_uid.unwrap_or(unsafe { libc::geteuid() });
    #[cfg(windows)]
    let expected_uid = 0u32;
    let runtime_dir = owner_root.join("runtime");
    let logs_dir = owner_root.join("logs");
    ensure_private_dir(owner_root, expected_uid)?;
    ensure_private_dir(&runtime_dir, expected_uid)?;
    ensure_private_dir(&logs_dir, expected_uid)?;
    let _ = owner;

    let previous = match read_runtime_manifest(&runtime_dir) {
        Ok(manifest) => manifest,
        Err(detail) => {
            eprintln!("service: rebuilding runtime generation, previous manifest unreadable: {detail}");
            RuntimeManifest::default()
        }
    };

    let mut required_deletes = Vec::new();
    let mut copies = Vec::new();
    let mut skipped = 0usize;
    for asset in &validated.assets {
        let target = resolve_in_generation(&runtime_dir, &asset.destination)?;
        let runtime_copy = std::fs::symlink_metadata(&target)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|metadata| (metadata.len(), modified_nanos(&metadata)));
        let recorded = previous.assets.get(&asset.destination);
        let matches_record = recorded
            == Some(&AssetRecord {
                source: asset.source.clone(),
                len: asset.len,
                mtime_ns: asset.mtime_ns,
            });
        if matches_record && runtime_copy == Some((asset.len, asset.mtime_ns)) {
            skipped += 1;
        } else {
            copies.push(asset);
        }
    }
    for provider in &validated.remote_providers {
        if previous.remote_providers.get(&provider.destination) != Some(&provider.url) {
            required_deletes.push(provider.destination.clone());
        }
    }
    let mut hygiene_deletes: Vec<String> = previous
        .assets
        .keys()
        .chain(previous.remote_providers.keys())
        .filter(|destination| {
            !validated.manifest.assets.contains_key(*destination)
                && !validated.manifest.remote_providers.contains_key(*destination)
        })
        .cloned()
        .collect();
    hygiene_deletes.sort();
    hygiene_deletes.dedup();

    for destination in &required_deletes {
        let target = resolve_in_generation(&runtime_dir, destination)?;
        if target.exists() {
            let metadata = std::fs::symlink_metadata(&target).map_err(|error| {
                ServiceError::invalid_asset(format!("failed to inspect {destination}: {error}"))
            })?;
            if metadata.is_dir() {
                return Err(ServiceError::invalid_asset(format!(
                    "refusing to delete runtime directory {destination}"
                )));
            }
            std::fs::remove_file(&target).map_err(|error| {
                ServiceError::invalid_asset(format!("failed to discard stale cache {destination}: {error}"))
            })?;
        }
    }

    let mut manifest = validated.manifest.clone();
    for asset in copies {
        let target = ensure_generation_parent(&runtime_dir, &asset.destination, expected_uid)?;
        let mut source = open_runtime_asset(owner, &asset.source)?;
        let source_metadata = source.metadata().map_err(|error| {
            ServiceError::invalid_asset(format!("failed to inspect runtime asset {}: {error}", asset.source))
        })?;
        copy_asset(&mut source, &target, asset.modified).map_err(|error| {
            ServiceError::invalid_asset(format!("failed to write runtime asset {}: {error}", asset.destination))
        })?;
        let after = source.metadata().map_err(|error| {
            ServiceError::invalid_asset(format!("failed to re-inspect runtime asset {}: {error}", asset.source))
        })?;
        if after.len() != asset.len
            || Some(after.len()) != Some(source_metadata.len())
            || modified_nanos(&after) != asset.mtime_ns
        {
            eprintln!(
                "service: runtime asset {} changed while copying; not recording its provenance",
                asset.destination
            );
            manifest.assets.remove(&asset.destination);
        }
    }

    let manifest_path = runtime_dir.join(RUNTIME_MANIFEST_FILE);
    let encoded = serde_json::to_vec(&manifest)
        .map_err(|error| ServiceError::invalid_asset(format!("failed to encode manifest: {error}")))?;
    write_atomically(&manifest_path, &encoded, 0o600).map_err(|error| {
        ServiceError::invalid_asset(format!("failed to commit the runtime manifest: {error}"))
    })?;
    let config_path = runtime_dir.join(RUNTIME_CONFIG_FILE);
    if let Err(error) = write_atomically(&config_path, validated.yaml.as_bytes(), 0o600) {
        let _ = std::fs::remove_file(&manifest_path);
        return Err(ServiceError::invalid_asset(format!(
            "failed to commit the runtime configuration: {error}"
        )));
    }

    for destination in hygiene_deletes {
        match resolve_in_generation(&runtime_dir, &destination) {
            Ok(target) => {
                if let Err(error) = std::fs::remove_file(&target) {
                    eprintln!("service: left undeclared runtime file {destination}: {error}");
                }
            }
            Err(error) => eprintln!("service: refused to sweep recorded destination {destination}: {error}"),
        }
    }
    eprintln!(
        "service: prepared runtime generation (copied {:?}, skipped {skipped}, discarded {:?})",
        validated.assets.len() - skipped,
        required_deletes.len()
    );
    Ok(config_path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::service::paths::ServicePaths;

    fn setup() -> (
        tempfile::TempDir,
        ServicePaths,
        AuthenticatedOwner,
        PathBuf,
    ) {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().canonicalize().expect("canonical");
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let uid = unsafe { libc::geteuid() };
        let owner = AuthenticatedOwner {
            key: uid.to_string(),
            identity: clash_verge_service_ipc::OwnerIdentity::Unix {
                uid,
                gid: unsafe { libc::getegid() },
            },
            app_data_root: home,
        };
        let paths = ServicePaths::with_roots(root.join("state"), root.join("run"));
        (temp, paths, owner, root)
    }

    fn write_core(paths: &ServicePaths, name: &str, bytes: &[u8]) -> String {
        std::fs::create_dir_all(paths.core_dir()).unwrap();
        let core = paths.core_dir().join(name);
        std::fs::write(&core, bytes).unwrap();
        std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o550)).unwrap();
        let digest = sha256_bytes(bytes);
        let manifest = InstallManifest {
            service_version: super::super::protocol::BUILD_VERSION.into(),
            protocol: ProtocolVersion::current(),
            service_sha256: "00".repeat(32),
            cores: vec![InstalledCore {
                name: name.into(),
                sha256: digest.clone(),
            }],
        };
        std::fs::write(paths.manifest_path(), serde_json::to_vec(&manifest).unwrap()).unwrap();
        digest
    }

    #[test]
    fn destination_rules_reject_traversal_reserved_and_alias_names() {
        for bad in [
            "",
            "/etc/passwd",
            "../escape",
            "a/../../escape",
            "a/./b",
            "config.yaml",
            "CONFIG.YAML",
            ".runtime-manifest.json",
            "CON",
            "lpt1.dat",
            "name.",
            "name ",
            "c:evil",
            ".x.staging-12-3",
        ] {
            let validated = validate_destination(bad);
            if validated.is_ok() {
                assert!(
                    destination_key(&validated.unwrap()).is_err(),
                    "{bad:?} should be rejected"
                );
            }
        }
        assert_eq!(
            destination_key(&validate_destination("rules/remote.yaml").unwrap()).unwrap(),
            "rules/remote.yaml"
        );
        assert!(destination_key(&validate_destination("rules/remote.yaml").unwrap()).is_ok());
    }

    #[test]
    fn asset_sources_reject_symlinks_and_escape_the_app_root() {
        let (_temp, paths, owner, root) = setup();
        let outside = root.join("outside.txt");
        std::fs::write(&outside, b"secret").unwrap();
        let inside = owner.app_data_root.join("asset.txt");
        std::fs::write(&inside, b"ok").unwrap();
        let link = owner.app_data_root.join("link.txt");
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        assert!(validate_source(&owner, inside.to_str().unwrap()).is_ok());
        assert_eq!(
            validate_source(&owner, link.to_str().unwrap())
                .unwrap_err()
                .code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidRuntimeAsset
        );
        assert_eq!(
            validate_source(&owner, outside.to_str().unwrap())
                .unwrap_err()
                .code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidRuntimeAsset
        );
        assert_eq!(
            validate_source(&owner, "relative.txt").unwrap_err().code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidRuntimeAsset
        );
        // Opening refuses the symlink too, even if the source string passes validation.
        assert!(open_runtime_asset(&owner, link.to_str().unwrap()).is_err());
        // A directory is not a valid asset.
        let dir = owner.app_data_root.join("dir");
        std::fs::create_dir(&dir).unwrap();
        assert!(validate_source(&owner, dir.to_str().unwrap()).is_err());
        let _ = paths;
    }

    #[test]
    fn traversal_destination_bundle_is_rejected_before_any_write() {
        let (_temp, paths, owner, _root) = setup();
        let core = owner.app_data_root.join("verge-mihomo");
        std::fs::write(&core, b"#!/bin/sh\n").unwrap();
        write_core(&paths, "verge-mihomo", b"#!/bin/sh\n");
        let asset = owner.app_data_root.join("asset.txt");
        std::fs::write(&asset, b"data").unwrap();
        let bundle = RuntimeBundle {
            yaml: "mode: rule\n".into(),
            assets: vec![clash_verge_service_ipc::RuntimeAsset {
                source: asset.to_string_lossy().into(),
                destination: "../escape".into(),
            }],
            remote_providers: vec![],
            core_path: core.to_string_lossy().into(),
        };
        let error = validate_bundle(&paths, &owner, &bundle).unwrap_err();
        assert_eq!(
            error.code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidRuntimeAsset
        );
        let runtime = paths.owner_root_for(&owner.identity).join("runtime");
        assert!(!runtime.join("config.yaml").exists());
        assert!(!paths.owner_root_for(&owner.identity).join("../escape").exists());
    }

    #[test]
    fn core_digest_mismatch_and_unapproved_names_are_rejected() {
        let (_temp, paths, owner, _root) = setup();
        let client_core = owner.app_data_root.join("verge-mihomo");
        std::fs::write(&client_core, b"approved").unwrap();
        write_core(&paths, "verge-mihomo", b"approved");
        assert!(validate_core_path(&paths, client_core.to_str().unwrap()).is_ok());

        // Mutating the approved binary makes its digest disagree with the manifest.
        let approved = paths.core_dir().join("verge-mihomo");
        std::fs::set_permissions(&approved, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::fs::write(&approved, b"tampered").unwrap();
        let error = validate_core_path(&paths, client_core.to_str().unwrap()).unwrap_err();
        assert_eq!(
            error.code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidInstallLocation
        );
        assert!(error.message.contains("digest"));

        // A different core name is refused even if it exists in the cores directory.
        let other = owner.app_data_root.join("evil-core");
        std::fs::write(&other, b"evil").unwrap();
        std::fs::write(paths.core_dir().join("evil-core"), b"evil").unwrap();
        let error = validate_core_path(&paths, other.to_str().unwrap()).unwrap_err();
        assert_eq!(
            error.code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidInstallLocation
        );
    }

    #[test]
    fn trusted_chain_rejects_foreign_owners_and_group_writable_components() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().canonicalize().unwrap();
        // The host umask may leave the temp dir group-writable; production dirs are 0700.
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
        let core = root.join("verge-mihomo");
        std::fs::write(&core, b"x").unwrap();
        std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o555)).unwrap();
        let uid = unsafe { libc::geteuid() };
        assert!(require_trusted_core_chain(&core, uid, Some(&root)).is_ok());
        let error = require_trusted_core_chain(&core, 0, Some(&root)).unwrap_err();
        assert_eq!(
            error.code,
            clash_verge_service_ipc::ServiceErrorCode::InvalidInstallLocation
        );
        std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o575)).unwrap();
        let error = require_trusted_core_chain(&core, uid, Some(&root)).unwrap_err();
        assert!(error.message.contains("writable"));
        // Without a stop bound the walk continues above the temp root, where /tmp
        // is group/other-writable on Linux, so the production call must refuse it.
        let error = require_trusted_core_chain(&core, uid, None).unwrap_err();
        assert!(error.message.contains("writable"));
    }

    #[test]
    fn materialize_commits_config_last_and_stage_runtime_updates_it() {
        let (_temp, paths, owner, _root) = setup();
        let client_core = owner.app_data_root.join("verge-mihomo");
        std::fs::write(&client_core, b"core").unwrap();
        write_core(&paths, "verge-mihomo", b"core");
        let asset = owner.app_data_root.join("rule-list.yaml");
        std::fs::write(&asset, b"payload: []\n").unwrap();
        let bundle = RuntimeBundle {
            yaml: "mode: rule\n".into(),
            assets: vec![clash_verge_service_ipc::RuntimeAsset {
                source: asset.to_string_lossy().into(),
                destination: "rules/remote.yaml".into(),
            }],
            remote_providers: vec![],
            core_path: client_core.to_string_lossy().into(),
        };
        let validated = validate_bundle(&paths, &owner, &bundle).expect("valid bundle");
        let owner_root = paths.owner_root_for(&owner.identity);
        let config = materialize_runtime(&paths, &owner, &validated, &owner_root).expect("materialize");
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "mode: rule\n"
        );
        assert_eq!(
            std::fs::read_to_string(owner_root.join("runtime/rules/remote.yaml")).unwrap(),
            "payload: []\n"
        );
        let manifest = read_runtime_manifest(&owner_root.join("runtime")).unwrap();
        assert!(manifest.assets.contains_key("rules/remote.yaml"));

        // A rejected bundle leaves the committed config untouched.
        let bad = RuntimeBundle {
            yaml: "mode: global\n".into(),
            assets: vec![clash_verge_service_ipc::RuntimeAsset {
                source: asset.to_string_lossy().into(),
                destination: "../outside".into(),
            }],
            remote_providers: vec![],
            core_path: client_core.to_string_lossy().into(),
        };
        assert!(validate_bundle(&paths, &owner, &bad).is_err());
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "mode: rule\n");
    }

    #[test]
    fn duplicate_and_conflicting_destinations_are_refused() {
        let (_temp, paths, owner, _root) = setup();
        let client_core = owner.app_data_root.join("verge-mihomo");
        std::fs::write(&client_core, b"core").unwrap();
        write_core(&paths, "verge-mihomo", b"core");
        let asset = owner.app_data_root.join("asset");
        std::fs::write(&asset, b"x").unwrap();
        let source = asset.to_string_lossy().into_owned();
        let duplicate = RuntimeBundle {
            yaml: String::new(),
            assets: vec![
                clash_verge_service_ipc::RuntimeAsset {
                    source: source.clone(),
                    destination: "same".into(),
                },
                clash_verge_service_ipc::RuntimeAsset {
                    source,
                    destination: "same".into(),
                },
            ],
            remote_providers: vec![],
            core_path: client_core.to_string_lossy().into(),
        };
        assert!(validate_bundle(&paths, &owner, &duplicate).is_err());

        let conflicting = RuntimeBundle {
            yaml: String::new(),
            assets: vec![clash_verge_service_ipc::RuntimeAsset {
                source: asset.to_string_lossy().into(),
                destination: "shared".into(),
            }],
            remote_providers: vec![RemoteProvider {
                destination: "shared".into(),
                url: "https://example.com/x".into(),
            }],
            core_path: client_core.to_string_lossy().into(),
        };
        assert!(validate_bundle(&paths, &owner, &conflicting).is_err());
    }
}
