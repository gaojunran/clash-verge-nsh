//! `clash-verge-nsh-service install|uninstall` (root/admin only).
//!
//! Installs our uniquely named service binary, approved core, install manifest
//! and platform registration: a systemd unit on Linux, a LaunchDaemon plist on
//! macOS, or an SCM service on Windows. It never reads or writes any upstream
//! `clash-verge-service` path.

use std::{
    fs::{File, OpenOptions},
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use clash_verge_service_ipc::ProtocolVersion;

use super::paths::{SERVICE_SLUG, ServicePaths};
use super::protocol::BUILD_VERSION;
use super::runtime::{INSTALLED_CORE_NAMES, InstallManifest, InstalledCore, logical_core_name, sha256_file};

#[cfg(target_os = "linux")]
const UNIT_TEMPLATE: &str = "[Unit]
Description=Clash Verge Nsh Service helps to launch Clash Core.
After=network-online.target nftables.service iptables.service

[Service]
Type=simple
User=root
ExecStart={exec_start}
Group={group}
Restart=always
RestartSec=5
RuntimeDirectory={runtime_directory}
RuntimeDirectoryMode=0755

[Install]
WantedBy=multi-user.target
";

pub fn require_root(action: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        if unsafe { libc::geteuid() } != 0 {
            return Err(format!(
                "{action} must run as root (use sudo, pkexec or osascript)"
            ));
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        if !super::windows::is_elevated() {
            return Err(format!(
                "{action} must run elevated (accept the UAC prompt)"
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub fn render_unit(exec_start: &str, group: &str) -> String {
    UNIT_TEMPLATE
        .replace("{exec_start}", exec_start)
        .replace("{group}", group)
        .replace(
            "{runtime_directory}",
            super::paths::RUNTIME_DIR.trim_start_matches("/run/"),
        )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallArgs {
    pub core: PathBuf,
    pub sha256: String,
    pub gid: Option<u32>,
}

pub fn parse_install_args(arguments: &[String]) -> Result<InstallArgs, String> {
    let mut core: Option<PathBuf> = None;
    let mut sha256: Option<String> = None;
    let mut gid: Option<u32> = None;
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].as_str();
        let value = |index: &mut usize| -> Result<String, String> {
            *index += 1;
            arguments
                .get(*index)
                .cloned()
                .ok_or_else(|| format!("{argument} requires a value"))
        };
        match argument {
            "--core" => {
                if core.is_some() {
                    return Err("--core was given more than once".into());
                }
                core = Some(PathBuf::from(value(&mut index)?));
            }
            "--sha256" => {
                if sha256.is_some() {
                    return Err("--sha256 was given more than once".into());
                }
                sha256 = Some(value(&mut index)?);
            }
            "--gid" => {
                if gid.is_some() {
                    return Err("--gid was given more than once".into());
                }
                let raw = value(&mut index)?;
                gid = Some(
                    raw.parse::<u32>()
                        .map_err(|_| format!("invalid --gid value {raw:?}"))?,
                );
            }
            other => return Err(format!("unknown install option {other:?}")),
        }
        index += 1;
    }
    let core = core.ok_or_else(|| "install requires --core <path>".to_owned())?;
    let sha256 = sha256.ok_or_else(|| "install requires --sha256 <hex>".to_owned())?;
    let sha256 = sha256.trim().to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("--sha256 must be 64 hexadecimal characters".into());
    }
    Ok(InstallArgs { core, sha256, gid })
}

#[cfg(unix)]
fn env_u32(key: &str) -> Option<u32> {
    std::env::var(key).ok()?.parse().ok()
}

#[cfg(unix)]
fn lookup_group_name(gid: u32) -> Result<Option<String>, String> {
    use std::ffi::CStr;
    let mut buffer_size = 4096usize;
    loop {
        let mut group = unsafe { std::mem::zeroed::<libc::group>() };
        let mut buffer = vec![0 as libc::c_char; buffer_size];
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getgrgid_r(
                gid,
                &mut group,
                buffer.as_mut_ptr(),
                buffer.len(),
                &mut result,
            )
        };
        match status {
            0 if result.is_null() => return Ok(None),
            0 => {
                let name = unsafe { CStr::from_ptr(group.gr_name) };
                return Ok(Some(name.to_string_lossy().into_owned()));
            }
            libc::ERANGE if buffer_size < 1024 * 1024 => buffer_size *= 2,
            error => {
                return Err(format!(
                    "failed to look up group {gid}: {}",
                    std::io::Error::from_raw_os_error(error)
                ));
            }
        }
    }
}

#[cfg(unix)]
fn lookup_user_gid(uid: u32) -> Result<Option<u32>, String> {
    let mut buffer_size = 4096usize;
    loop {
        let mut passwd = unsafe { std::mem::zeroed::<libc::passwd>() };
        let mut buffer = vec![0 as libc::c_char; buffer_size];
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                &mut passwd,
                buffer.as_mut_ptr(),
                buffer.len(),
                &mut result,
            )
        };
        match status {
            0 if result.is_null() => return Ok(None),
            0 => return Ok(Some(passwd.pw_gid)),
            libc::ERANGE if buffer_size < 1024 * 1024 => buffer_size *= 2,
            error => {
                return Err(format!(
                    "failed to look up user {uid}: {}",
                    std::io::Error::from_raw_os_error(error)
                ));
            }
        }
    }
}

/// Resolves the unit's `Group=` from `--gid`, the invoking user's uid
/// (`SUDO_UID`, `PKEXEC_UID`) or `SUDO_GID`, failing rather than silently using root.
#[cfg(unix)]
pub fn resolve_group_name(explicit_gid: Option<u32>) -> Result<String, String> {
    let from_invoking_user = || {
        env_u32("SUDO_UID")
            .or_else(|| env_u32("PKEXEC_UID"))
            .and_then(|uid| lookup_user_gid(uid).ok().flatten())
    };
    let mut last_error = None;
    for gid in explicit_gid
        .into_iter()
        .chain(env_u32("CLASH_VERGE_SERVICE_GID"))
        .chain(from_invoking_user())
        .chain(env_u32("SUDO_GID"))
    {
        match lookup_group_name(gid) {
            Ok(Some(name)) => return Ok(name),
            Ok(None) => last_error = Some(format!("no group record exists for gid {gid}")),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        "the invoking user's group id is unavailable; pass --gid or run through sudo/pkexec"
            .into()
    }))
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
    if metadata.uid() != 0 {
        return Err(format!(
            "{} is owned by uid {}, expected root",
            path.display(),
            metadata.uid()
        ));
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|error| format!("failed to secure {}: {error}", path.display()))?;
    Ok(())
}

#[cfg(windows)]
fn ensure_root_dir(path: &Path, _mode: u32) -> Result<(), String> {
    super::windows::ensure_private_directory(path)
}

fn ensure_state_layout(paths: &ServicePaths) -> Result<(), String> {
    ensure_root_dir(&paths.state_dir, 0o700)?;
    ensure_root_dir(&paths.install_dir(), 0o700)?;
    ensure_root_dir(&paths.core_dir(), 0o700)?;
    ensure_root_dir(&paths.logs_dir(), 0o700)?;
    ensure_root_dir(&paths.users_dir(), 0o700)?;
    Ok(())
}

/// Validates a core source and its attested SHA-256 before any privileged write.
pub fn validate_core_source(
    source: &Path,
    expected_sha256: &str,
) -> Result<(String, String, std::fs::Metadata), String> {
    let metadata = std::fs::symlink_metadata(source)
        .map_err(|error| format!("failed to inspect core {source:?}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("core source is not an ordinary file: {source:?}"));
    }
    let file_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("core source {source:?} has no valid file name"))?;
    let Some(name) = logical_core_name(file_name) else {
        return Err(format!(
            "unsupported core name {file_name:?}; only {} are allowed",
            INSTALLED_CORE_NAMES.join(" and ")
        ));
    };
    let actual = sha256_file(source)?;
    if actual != expected_sha256 {
        return Err(format!(
            "core {source:?} does not match the attested sha256; refusing to publish it"
        ));
    }
    Ok((name.to_owned(), actual, metadata))
}

fn staging_name(target: &Path, suffix: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| SERVICE_SLUG.into());
    target.with_file_name(format!(".{name}.{suffix}-{}", std::process::id()))
}

fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|error| format!("failed to set mode on {}: {error}", path.display()))
    }
    #[cfg(windows)]
    {
        let _ = (path, mode);
        Ok(())
    }
}

fn open_exclusive(path: &Path, mode: u32) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(mode);
    }
    #[cfg(windows)]
    let _ = mode;
    options.open(path)
}

/// Copies `source` to a staging file, verifies its digest, sets mode/ownership and
/// atomically renames it over `target`.
fn publish_file(
    source: &Path,
    target: &Path,
    expected_sha256: &str,
    mode: u32,
    modified: Option<std::time::SystemTime>,
) -> Result<String, String> {
    let staged = staging_name(target, "next");
    let _ = std::fs::remove_file(&staged);
    let result = (|| -> Result<String, String> {
        let mut input =
            File::open(source).map_err(|error| format!("failed to open {source:?}: {error}"))?;
        let mut output = open_exclusive(&staged, 0o600)
            .map_err(|error| format!("failed to create staging file {staged:?}: {error}"))?;
        let mut hasher = sha2::Sha256::default();
        use sha2::Digest as _;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = input
                .read(&mut buffer)
                .map_err(|error| format!("failed to read {source:?}: {error}"))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            output
                .write_all(&buffer[..read])
                .map_err(|error| format!("failed to write {staged:?}: {error}"))?;
        }
        output
            .sync_all()
            .map_err(|error| format!("failed to sync {staged:?}: {error}"))?;
        let actual: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if actual != expected_sha256 {
            return Err(format!(
                "staged copy of {source:?} stopped matching the attested sha256; it changed while being copied"
            ));
        }
        if let Some(modified) = modified {
            output
                .set_modified(modified)
                .map_err(|error| format!("failed to stamp {staged:?}: {error}"))?;
        }
        set_mode(&staged, mode)?;
        drop(output);
        // The target must be an ordinary file or absent; never follow a symlink.
        if let Ok(existing) = std::fs::symlink_metadata(target)
            && (existing.file_type().is_symlink() || !existing.is_file())
        {
            return Err(format!("refusing to replace non-file target {target:?}"));
        }
        std::fs::rename(&staged, target)
            .map_err(|error| format!("failed to publish {target:?}: {error}"))?;
        Ok(actual)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

fn sweep_core_leftovers(core_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(core_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let leftover = path
            .file_name()
            .map(|name| {
                let name = name.to_string_lossy();
                name.contains(".next-") || name.contains(".old-")
            })
            .unwrap_or(false);
        if leftover && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn write_public_file(path: &Path, content: &str, mode: u32) -> Result<(), String> {
    if let Ok(existing) = std::fs::symlink_metadata(path)
        && (existing.file_type().is_symlink() || !existing.is_file())
    {
        return Err(format!("refusing to replace non-file {path:?}"));
    }
    let staged = staging_name(path, "tmp");
    let _ = std::fs::remove_file(&staged);
    let result = (|| -> Result<(), String> {
        let mut file = open_exclusive(&staged, mode)
            .map_err(|error| format!("failed to create staging file {staged:?}: {error}"))?;
        file.write_all(content.as_bytes())
            .map_err(|error| format!("failed to write staging file {staged:?}: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("failed to sync staging file {staged:?}: {error}"))?;
        drop(file);
        set_mode(&staged, mode)?;
        std::fs::rename(&staged, path)
            .map_err(|error| format!("failed to publish {path:?}: {error}"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

fn write_manifest(
    paths: &ServicePaths,
    service_sha256: &str,
    core_name: &str,
    core_sha256: &str,
) -> Result<(), String> {
    let manifest = InstallManifest {
        service_version: BUILD_VERSION.to_owned(),
        protocol: ProtocolVersion::current(),
        service_sha256: service_sha256.to_owned(),
        cores: vec![InstalledCore {
            name: core_name.to_owned(),
            sha256: core_sha256.to_owned(),
        }],
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    let manifest_tmp = staging_name(&paths.manifest_path(), "tmp");
    let _ = std::fs::remove_file(&manifest_tmp);
    let result = (|| -> Result<(), String> {
        let mut file = open_exclusive(&manifest_tmp, 0o600)
            .map_err(|error| format!("failed to create install manifest staging file: {error}"))?;
        file.write_all(&manifest_bytes)
            .map_err(|error| format!("failed to write install manifest: {error}"))?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        set_mode(&manifest_tmp, 0o600)?;
        std::fs::rename(&manifest_tmp, paths.manifest_path())
            .map_err(|error| format!("failed to publish install manifest: {error}"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&manifest_tmp);
    }
    result
}

fn remove_tree(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            std::fs::remove_dir_all(path)
                .map_err(|error| format!("failed to remove {}: {error}", path.display()))
        }
        Ok(_) => std::fs::remove_file(path)
            .map_err(|error| format!("failed to remove {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to inspect {}: {error}", path.display())),
    }
}

fn wait_for_service_ready(paths: &ServicePaths) -> Result<(), String> {
    let request = format!(
        "GET /magic HTTP/1.1\r\nHost: localhost\r\n{}: {}\r\nConnection: close\r\n\r\n",
        super::protocol::MAGIC_HEADER,
        super::protocol::MAGIC_VALUE
    );
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let mut last_error = String::from("socket did not appear");
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            match UnixStream::connect(&paths.socket_path) {
                Ok(mut stream) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                    if stream.write_all(request.as_bytes()).is_err() {
                        last_error = "could not write to the service socket".into();
                        continue;
                    }
                    let mut response = String::new();
                    let _ = stream.read_to_string(&mut response);
                    if response.contains("200") && response.contains("Tunglies!") {
                        return Ok(());
                    }
                    last_error = format!("unexpected /magic answer: {response:?}");
                }
                Err(error) => last_error = error.to_string(),
            }
        }
        Err(format!(
            "the service did not become ready at {}: {last_error}",
            paths.socket_path.display()
        ))
    }
    #[cfg(windows)]
    {
        use kode_bridge::{ClientConfig, IpcHttpClient};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("failed to create the readiness runtime: {error}"))?;
        let client = IpcHttpClient::with_config(
            &paths.socket_path,
            ClientConfig {
                default_timeout: Duration::from_millis(500),
                // kode-bridge loops `0..max_retries`; 0 would never connect.
                max_retries: 1,
                enable_pooling: false,
                ..Default::default()
            },
        )
        .map_err(|error| format!("failed to create the service pipe client: {error}"))?;
        let mut last_error = String::from("pipe did not appear");
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            let answer = runtime.block_on(async {
                client
                    .get("/magic")
                    .header(
                        super::protocol::MAGIC_HEADER,
                        super::protocol::MAGIC_VALUE,
                    )
                    .timeout(Duration::from_millis(500))
                    .send()
                    .await
            });
            match answer {
                Ok(response) => {
                    let status = response.status();
                    let body = response.body().unwrap_or_default();
                    if status == 200 && body == "Tunglies!" {
                        return Ok(());
                    }
                    last_error = format!("unexpected /magic answer: HTTP {status} {body:?}");
                }
                Err(error) => last_error = error.to_string(),
            }
        }
        Err(format!(
            "the service did not become ready at {}: {last_error}",
            paths.socket_path.display()
        ))
    }
}

pub fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Renders the macOS LaunchDaemon plist (pure so every platform's tests can
/// assert its contents).
pub fn render_launchd_plist(label: &str, service_binary: &str, log_path: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
    <key>Label</key>\n\
    <string>{label}</string>\n\
    <key>ProgramArguments</key>\n\
    <array>\n\
        <string>{binary}</string>\n\
        <string>run</string>\n\
    </array>\n\
    <key>RunAtLoad</key>\n\
    <true/>\n\
    <key>KeepAlive</key>\n\
    <true/>\n\
    <key>StandardOutPath</key>\n\
    <string>{log}</string>\n\
    <key>StandardErrorPath</key>\n\
    <string>{log}</string>\n\
</dict>\n\
</plist>\n",
        label = xml_escape(label),
        binary = xml_escape(service_binary),
        log = xml_escape(log_path),
    )
}

pub fn install_from_args(arguments: &[String]) -> Result<(), String> {
    require_root("install")?;
    let args = parse_install_args(arguments)?;
    #[cfg(target_os = "linux")]
    {
        install_linux(args)
    }
    #[cfg(target_os = "macos")]
    {
        macos::install(args)
    }
    #[cfg(windows)]
    {
        windows::install(args)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = args;
        Err("the privileged service is not supported on this platform".into())
    }
}

pub fn uninstall() -> Result<(), String> {
    require_root("uninstall")?;
    #[cfg(target_os = "linux")]
    {
        uninstall_linux()
    }
    #[cfg(target_os = "macos")]
    {
        macos::uninstall()
    }
    #[cfg(windows)]
    {
        windows::uninstall()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Err("the privileged service is not supported on this platform".into())
    }
}

#[cfg(target_os = "linux")]
fn systemctl(args: &[&str]) -> Result<(), String> {
    let output = Command::new("systemctl")
        .args(args)
        .output()
        .map_err(|error| format!("failed to run systemctl {}: {error}", args.join(" ")))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "systemctl {} failed with {}: {}",
            args.join(" "),
            output.status,
            stderr.trim()
        ))
    }
}

#[cfg(target_os = "linux")]
fn systemctl_best_effort(args: &[&str]) {
    let _ = Command::new("systemctl").args(args).output();
}

#[cfg(target_os = "linux")]
fn install_linux(args: InstallArgs) -> Result<(), String> {
    let group = resolve_group_name(args.gid)?;
    let (core_name, core_sha256, core_metadata) =
        validate_core_source(&args.core, &args.sha256)?;
    let service_binary = std::env::current_exe()
        .map_err(|error| format!("could not locate the service binary: {error}"))?;
    let service_sha256 = sha256_file(&service_binary)?;
    let paths = ServicePaths::production();

    // Stop a previous instance before replacing the binaries it may be running.
    if paths.unit_path.exists() {
        systemctl_best_effort(&["stop", super::paths::UNIT_NAME]);
    }
    ensure_state_layout(&paths)?;
    ensure_root_dir(&paths.runtime_dir, 0o755)?;

    let service_target = paths.service_binary();
    publish_file(
        &service_binary,
        &service_target,
        &service_sha256,
        0o550,
        service_binary
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok()),
    )?;
    let core_target = paths
        .core_dir()
        .join(super::runtime::core_file_name(&core_name));
    publish_file(
        &args.core,
        &core_target,
        &core_sha256,
        0o550,
        core_metadata.modified().ok(),
    )?;
    sweep_core_leftovers(&paths.core_dir());
    write_manifest(&paths, &service_sha256, &core_name, &core_sha256)?;

    let unit = render_unit(&format!("{} run", service_target.display()), &group);
    write_public_file(Path::new(super::paths::UNIT_PATH), &unit, 0o644)?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", super::paths::UNIT_NAME])?;
    if let Err(error) = systemctl(&["start", super::paths::UNIT_NAME]) {
        let status = Command::new("systemctl")
            .args(["status", "--no-pager", super::paths::UNIT_NAME])
            .output()
            .ok();
        let detail = status
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        return Err(format!("{error}\n{detail}"));
    }
    wait_for_service_ready(&paths)?;
    println!(
        "installed {} ({} -> {}, core -> {})",
        super::paths::UNIT_NAME,
        service_binary.display(),
        service_target.display(),
        core_target.display()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn uninstall_linux() -> Result<(), String> {
    let paths = ServicePaths::production();
    systemctl_best_effort(&["stop", super::paths::UNIT_NAME]);
    systemctl_best_effort(&["disable", super::paths::UNIT_NAME]);

    let unit_path = Path::new(super::paths::UNIT_PATH);
    if let Ok(metadata) = std::fs::symlink_metadata(unit_path) {
        if metadata.is_dir() {
            return Err(format!(
                "refusing to remove directory at unit path {unit_path:?}"
            ));
        }
        std::fs::remove_file(unit_path)
            .map_err(|error| format!("failed to remove unit file {unit_path:?}: {error}"))?;
    }
    systemctl_best_effort(&["daemon-reload"]);
    remove_tree(&paths.state_dir)?;
    remove_tree(&paths.runtime_dir)?;
    println!(
        "uninstalled {} and removed {}",
        super::paths::UNIT_NAME,
        paths.state_dir.display()
    );
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos;

#[cfg(windows)]
mod windows;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn unit_file_is_uniquely_named_and_uses_root_runtime_directory() {
        let unit = render_unit(
            "/var/lib/clash-verge-nsh-service/bin/clash-verge-nsh-service run",
            "nebula",
        );
        assert!(unit.contains("User=root"));
        assert!(unit.contains("Group=nebula"));
        assert!(
            unit.contains("ExecStart=/var/lib/clash-verge-nsh-service/bin/clash-verge-nsh-service run")
        );
        assert!(unit.contains("RuntimeDirectory=clash-verge-nsh-service"));
        assert!(unit.contains("RuntimeDirectoryMode=0755"));
        assert!(unit.contains("Restart=always"));
        assert!(unit.contains("RestartSec=5"));
        assert!(!unit.contains("clash-verge-service.service"));
        assert!(!unit.contains("/var/lib/clash-verge-service"));
        assert_eq!(super::super::paths::UNIT_NAME, "clash-verge-nsh-service.service");
        assert_ne!(super::super::paths::UNIT_NAME, "clash-verge-service.service");
    }

    #[test]
    fn install_arguments_are_validated() {
        let args = parse_install_args(&[
            "--core".into(),
            "/tmp/verge-mihomo".into(),
            "--sha256".into(),
            "AB".repeat(32),
            "--gid".into(),
            "1001".into(),
        ])
        .expect("valid args");
        assert_eq!(args.core, PathBuf::from("/tmp/verge-mihomo"));
        assert_eq!(args.sha256, "ab".repeat(32));
        assert_eq!(args.gid, Some(1001));

        assert!(parse_install_args(&[]).is_err());
        assert!(parse_install_args(&["--core".into(), "/tmp/x".into()]).is_err());
        assert!(
            parse_install_args(&[
                "--core".into(),
                "/tmp/x".into(),
                "--sha256".into(),
                "not-hex".into()
            ])
            .is_err()
        );
        assert!(
            parse_install_args(&[
                "--core".into(),
                "/tmp/x".into(),
                "--sha256".into(),
                "aa".repeat(32),
                "--gid".into(),
                "abc".into()
            ])
            .is_err()
        );
        assert!(
            parse_install_args(&[
                "--core".into(),
                "/tmp/x".into(),
                "--sha256".into(),
                "aa".repeat(32),
                "--bogus".into()
            ])
            .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn group_resolution_uses_a_real_group_and_fails_cleanly_otherwise() {
        let gid = unsafe { libc::getegid() };
        let name = resolve_group_name(Some(gid)).expect("current group resolves");
        assert!(!name.is_empty());
        assert!(resolve_group_name(Some(2_000_000_000)).is_err());
    }

    #[test]
    fn non_root_install_and_uninstall_are_refused() {
        let elevated = {
            #[cfg(unix)]
            {
                unsafe { libc::geteuid() == 0 }
            }
            #[cfg(windows)]
            {
                super::super::windows::is_elevated()
            }
            #[cfg(not(any(unix, windows)))]
            {
                false
            }
        };
        if !elevated {
            let error = install_from_args(&[
                "--core".into(),
                "/tmp/verge-mihomo".into(),
                "--sha256".into(),
                "aa".repeat(32),
            ])
            .unwrap_err();
            assert!(error.contains("root") || error.contains("elevated"), "{error}");
            let error = uninstall().unwrap_err();
            assert!(error.contains("root") || error.contains("elevated"), "{error}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn core_source_must_be_ordinary_and_match_the_attestation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let core = temp.path().join("verge-mihomo");
        std::fs::write(&core, b"core-bytes").unwrap();
        let digest = super::super::runtime::sha256_bytes(b"core-bytes");
        let (name, actual, _) = validate_core_source(&core, &digest).expect("valid source");
        assert_eq!(name, "verge-mihomo");
        assert_eq!(actual, digest);
        assert!(validate_core_source(&core, &"00".repeat(32)).is_err());

        let link = temp.path().join("link-core");
        std::os::unix::fs::symlink(&core, &link).unwrap();
        assert!(validate_core_source(&link, &digest).is_err());

        let other = temp.path().join("other-name");
        std::fs::write(&other, b"core-bytes").unwrap();
        assert!(validate_core_source(&other, &digest).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn publish_file_rejects_mismatch_without_overwriting_target() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        std::fs::write(&source, b"new").unwrap();
        std::fs::write(&target, b"old").unwrap();
        let good = super::super::runtime::sha256_bytes(b"new");
        let bad = "00".repeat(32);
        assert!(publish_file(&source, &target, &bad, 0o550, None).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        publish_file(&source, &target, &good, 0o550, None).expect("publish");
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o550);
    }

    #[test]
    fn launchd_plist_has_unique_label_run_at_load_and_keep_alive() {
        let plist = render_launchd_plist(
            super::super::paths::MACOS_SERVICE_LABEL,
            "/Library/Application Support/clash-verge-nsh-service/bin/clash-verge-nsh-service",
            "/Library/Application Support/clash-verge-nsh-service/logs/service.log",
        );
        assert!(plist.contains("<key>Label</key>"));
        assert!(plist.contains("io.github.clash-verge-rev.clash-verge-nsh-service"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains("<key>KeepAlive</key>"));
        assert!(plist.contains("<string>run</string>"));
        assert!(plist.contains("/Library/Application Support/clash-verge-nsh-service/bin/clash-verge-nsh-service"));
        assert!(!plist.contains("clash-verge-service"));
        let escaped = render_launchd_plist("label", "/Apps/A&B <Test>.app/bin", "/tmp/log");
        assert!(escaped.contains("/Apps/A&amp;B &lt;Test&gt;.app/bin"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_and_core_filename_use_exe_suffix() {
        assert_eq!(super::super::runtime::core_file_name("verge-mihomo"), "verge-mihomo.exe");
        assert!(super::super::paths::STATE_DIR.contains("ProgramData"));
    }

    #[test]
    fn upstream_paths_are_never_our_constants() {
        let paths = ServicePaths::production();
        assert!(!ServicePaths::is_upstream_path(&paths.service_binary()));
        assert!(!ServicePaths::is_upstream_path(Path::new(
            super::super::paths::UNIT_PATH
        )));
        assert!(!ServicePaths::is_upstream_path(&paths.socket_path));
        assert!(!ServicePaths::is_upstream_path(&paths.state_dir));
        assert!(!ServicePaths::is_upstream_path(&paths.runtime_dir));
    }
}
