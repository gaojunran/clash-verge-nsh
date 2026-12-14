//! `clash-verge-nsh-service install|uninstall` (root only).
//!
//! Installs our uniquely named service binary, approved core, install manifest
//! and systemd unit under `/var/lib/clash-verge-nsh-service`,
//! `/etc/systemd/system/clash-verge-nsh-service.service` and
//! `/run/clash-verge-nsh-service`; it never reads or writes any upstream
//! `clash-verge-service` path.

use std::{
    ffi::CStr,
    fs::{File, OpenOptions},
    io::{Read as _, Write as _},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
};

use clash_verge_service_ipc::ProtocolVersion;

use super::paths::{
    RUNTIME_DIR, SERVICE_SLUG, UNIT_NAME, UNIT_PATH, ServicePaths,
};
use super::protocol::BUILD_VERSION;
use super::runtime::{INSTALLED_CORE_NAMES, InstallManifest, InstalledCore, sha256_file};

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

fn require_root(action: &str) -> Result<(), String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(format!(
            "{action} must run as root (use sudo or pkexec)"
        ));
    }
    Ok(())
}

pub fn render_unit(exec_start: &str, group: &str) -> String {
    UNIT_TEMPLATE
        .replace("{exec_start}", exec_start)
        .replace("{group}", group)
        .replace("{runtime_directory}", RUNTIME_DIR.trim_start_matches("/run/"))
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

fn env_u32(key: &str) -> Option<u32> {
    std::env::var(key).ok()?.parse().ok()
}

fn lookup_group_name(gid: u32) -> Result<Option<String>, String> {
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
    Err(last_error
        .unwrap_or_else(|| {
            "the invoking user's group id is unavailable; pass --gid or run through sudo/pkexec"
                .into()
        }))
}

fn ensure_root_dir(path: &Path, mode: u32) -> Result<(), String> {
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
) -> Result<(PathBuf, String, std::fs::Metadata), String> {
    let metadata =
        std::fs::symlink_metadata(source).map_err(|error| format!("failed to inspect core {source:?}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("core source is not an ordinary file: {source:?}"));
    }
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("core source {source:?} has no valid file name"))?;
    if !INSTALLED_CORE_NAMES.contains(&name) {
        return Err(format!(
            "unsupported core name {name:?}; only {} are allowed",
            INSTALLED_CORE_NAMES.join(" and ")
        ));
    }
    let actual = sha256_file(source)?;
    if actual != expected_sha256 {
        return Err(format!(
            "core {source:?} does not match the attested sha256; refusing to publish it"
        ));
    }
    Ok((PathBuf::from(name), actual, metadata))
}

fn staging_name(target: &Path, suffix: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| SERVICE_SLUG.into());
    target.with_file_name(format!(".{name}.{suffix}-{}", std::process::id()))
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
        let mut input = File::open(source)
            .map_err(|error| format!("failed to open {source:?}: {error}"))?;
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&staged)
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
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(mode))
            .map_err(|error| format!("failed to set mode on {staged:?}: {error}"))?;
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
            .map(|name| name.to_string_lossy().contains(".next-") || name.to_string_lossy().contains(".old-"))
            .unwrap_or(false);
        if leftover && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn write_unit_file(path: &Path, content: &str) -> Result<(), String> {
    if let Ok(existing) = std::fs::symlink_metadata(path)
        && (existing.file_type().is_symlink() || !existing.is_file())
    {
        return Err(format!(
            "refusing to replace non-file unit path {path:?}"
        ));
    }
    let staged = staging_name(path, "tmp");
    let _ = std::fs::remove_file(&staged);
    let result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o644)
            .open(&staged)
            .map_err(|error| format!("failed to create unit staging file {staged:?}: {error}"))?;
        file.write_all(content.as_bytes())
            .map_err(|error| format!("failed to write unit staging file: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("failed to sync unit staging file: {error}"))?;
        drop(file);
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o644))
            .map_err(|error| error.to_string())?;
        std::fs::rename(&staged, path)
            .map_err(|error| format!("failed to publish unit {path:?}: {error}"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let output = std::process::Command::new("systemctl")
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

fn systemctl_best_effort(args: &[&str]) {
    let _ = std::process::Command::new("systemctl").args(args).output();
}

fn wait_for_service_ready(paths: &ServicePaths) -> Result<(), String> {
    use std::io::Read as _;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    let request = format!(
        "GET /magic HTTP/1.1\r\nHost: localhost\r\n{}: {}\r\nConnection: close\r\n\r\n",
        super::protocol::MAGIC_HEADER,
        super::protocol::MAGIC_VALUE
    );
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

pub fn install_from_args(arguments: &[String]) -> Result<(), String> {
    require_root("install")?;
    let args = parse_install_args(arguments)?;
    let group = resolve_group_name(args.gid)?;
    let (core_name, core_sha256, core_metadata) =
        validate_core_source(&args.core, &args.sha256)?;
    let service_binary =
        std::env::current_exe().map_err(|error| format!("could not locate the service binary: {error}"))?;
    let service_sha256 = sha256_file(&service_binary)?;
    let paths = ServicePaths::production();

    // Stop a previous instance before replacing the binaries it may be running.
    if paths.unit_path.exists() {
        systemctl_best_effort(&["stop", UNIT_NAME]);
    }
    ensure_state_layout(&paths)?;

    let service_target = paths.service_binary();
    publish_file(
        &service_binary,
        &service_target,
        &service_sha256,
        0o550,
        service_binary.metadata().ok().and_then(|meta| meta.modified().ok()),
    )?;
    let core_target = paths.core_dir().join(&core_name);
    publish_file(
        &args.core,
        &core_target,
        &core_sha256,
        0o550,
        core_metadata.modified().ok(),
    )?;
    sweep_core_leftovers(&paths.core_dir());

    let manifest = InstallManifest {
        service_version: BUILD_VERSION.to_owned(),
        protocol: ProtocolVersion::current(),
        service_sha256: service_sha256.clone(),
        cores: vec![InstalledCore {
            name: core_name.to_string_lossy().into_owned(),
            sha256: core_sha256,
        }],
    };
    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    let manifest_tmp = staging_name(&paths.manifest_path(), "tmp");
    let _ = std::fs::remove_file(&manifest_tmp);
    {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&manifest_tmp)
            .map_err(|error| format!("failed to create install manifest staging file: {error}"))?;
        file.write_all(&manifest_bytes)
            .map_err(|error| format!("failed to write install manifest: {error}"))?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::set_permissions(&manifest_tmp, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
        std::fs::rename(&manifest_tmp, paths.manifest_path())
            .map_err(|error| format!("failed to publish install manifest: {error}"))?;
    }

    let unit = render_unit(
        &format!("{} run", service_target.display()),
        &group,
    );
    write_unit_file(Path::new(UNIT_PATH), &unit)?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", UNIT_NAME])?;
    if let Err(error) = systemctl(&["start", UNIT_NAME]) {
        let status = std::process::Command::new("systemctl")
            .args(["status", "--no-pager", UNIT_NAME])
            .output()
            .ok();
        let detail = status
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        return Err(format!("{error}\n{detail}"));
    }
    wait_for_service_ready(&paths)?;
    println!(
        "installed {UNIT_NAME} ({} -> {}, core -> {})",
        service_binary.display(),
        service_target.display(),
        core_target.display()
    );
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    require_root("uninstall")?;
    let paths = ServicePaths::production();
    systemctl_best_effort(&["stop", UNIT_NAME]);
    systemctl_best_effort(&["disable", UNIT_NAME]);

    let unit_path = Path::new(UNIT_PATH);
    if let Ok(metadata) = std::fs::symlink_metadata(unit_path) {
        if metadata.is_dir() {
            return Err(format!("refusing to remove directory at unit path {unit_path:?}"));
        }
        std::fs::remove_file(unit_path)
            .map_err(|error| format!("failed to remove unit file {unit_path:?}: {error}"))?;
    }
    systemctl_best_effort(&["daemon-reload"]);

    let remove_tree = |path: &Path| -> Result<(), String> {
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
    };
    remove_tree(&paths.state_dir)?;
    remove_tree(&paths.runtime_dir)?;
    println!("uninstalled {UNIT_NAME} and removed {}", paths.state_dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_file_is_uniquely_named_and_uses_root_runtime_directory() {
        let unit = render_unit(
            "/var/lib/clash-verge-nsh-service/bin/clash-verge-nsh-service run",
            "nebula",
        );
        assert!(unit.contains("User=root"));
        assert!(unit.contains("Group=nebula"));
        assert!(unit.contains("ExecStart=/var/lib/clash-verge-nsh-service/bin/clash-verge-nsh-service run"));
        assert!(unit.contains("RuntimeDirectory=clash-verge-nsh-service"));
        assert!(unit.contains("RuntimeDirectoryMode=0755"));
        assert!(unit.contains("Restart=always"));
        assert!(unit.contains("RestartSec=5"));
        assert!(!unit.contains("clash-verge-service.service"));
        assert!(!unit.contains("/var/lib/clash-verge-service"));
        assert_eq!(UNIT_NAME, "clash-verge-nsh-service.service");
        assert_ne!(UNIT_NAME, "clash-verge-service.service");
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

    #[test]
    fn group_resolution_uses_a_real_group_and_fails_cleanly_otherwise() {
        let gid = unsafe { libc::getegid() };
        let name = resolve_group_name(Some(gid)).expect("current group resolves");
        assert!(!name.is_empty());
        assert!(resolve_group_name(Some(2_000_000_000)).is_err());
    }

    #[test]
    fn non_root_install_and_uninstall_are_refused() {
        if unsafe { libc::geteuid() } != 0 {
            let error = install_from_args(&[
                "--core".into(),
                "/tmp/verge-mihomo".into(),
                "--sha256".into(),
                "aa".repeat(32),
            ])
            .unwrap_err();
            assert!(error.contains("root"), "{error}");
            assert!(uninstall().unwrap_err().contains("root"));
        }
    }

    #[test]
    fn core_source_must_be_ordinary_and_match_the_attestation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let core = temp.path().join("verge-mihomo");
        std::fs::write(&core, b"core-bytes").unwrap();
        let digest = super::super::runtime::sha256_bytes(b"core-bytes");
        let (name, actual, _) = validate_core_source(&core, &digest).expect("valid source");
        assert_eq!(name, PathBuf::from("verge-mihomo"));
        assert_eq!(actual, digest);
        assert!(validate_core_source(&core, &"00".repeat(32)).is_err());

        let link = temp.path().join("link-core");
        std::os::unix::fs::symlink(&core, &link).unwrap();
        assert!(validate_core_source(&link, &digest).is_err());

        let other = temp.path().join("other-name");
        std::fs::write(&other, b"core-bytes").unwrap();
        assert!(validate_core_source(&other, &digest).is_err());
    }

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
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o550);
    }

    #[test]
    fn upstream_paths_are_never_our_constants() {
        let paths = ServicePaths::production();
        assert!(!ServicePaths::is_upstream_path(&paths.service_binary()));
        assert!(!ServicePaths::is_upstream_path(Path::new(UNIT_PATH)));
        assert!(!ServicePaths::is_upstream_path(&paths.socket_path));
        assert!(!ServicePaths::is_upstream_path(&paths.state_dir));
        assert!(!ServicePaths::is_upstream_path(&paths.runtime_dir));
    }
}
