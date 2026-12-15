//! macOS LaunchDaemon installation (`/Library/LaunchDaemons/<label>.plist`).
//!
//! The installer itself runs as root (the app elevates it with
//! `osascript ... with administrator privileges`); it writes only our unique
//! service paths and never touches upstream's `clash-verge-service` bundle or
//! plist.

use std::{
    path::Path,
    process::Command,
    time::Duration,
};

use super::super::paths::{MACOS_SERVICE_LABEL, UNIT_PATH};
use super::*;

fn launchctl(args: &[&str]) -> Result<(), String> {
    let output = Command::new("launchctl")
        .args(args)
        .output()
        .map_err(|error| format!("failed to run launchctl {}: {error}", args.join(" ")))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "launchctl {} failed with {}: {}",
            args.join(" "),
            output.status,
            stderr.trim()
        ))
    }
}

fn wait_until_unloaded() {
    for _ in 0..60 {
        let loaded = Command::new("launchctl")
            .args(["print", &format!("system/{MACOS_SERVICE_LABEL}")])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        if !loaded {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn install(args: InstallArgs) -> Result<(), String> {
    let (core_name, core_sha256, core_metadata) =
        validate_core_source(&args.core, &args.sha256)?;
    let service_binary = std::env::current_exe()
        .map_err(|error| format!("could not locate the service binary: {error}"))?;
    let service_sha256 = sha256_file(&service_binary)?;
    let paths = ServicePaths::production();

    let _ = launchctl(&["bootout", &format!("system/{MACOS_SERVICE_LABEL}")]);
    wait_until_unloaded();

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
        .join(super::super::runtime::core_file_name(&core_name));
    publish_file(
        &args.core,
        &core_target,
        &core_sha256,
        0o550,
        core_metadata.modified().ok(),
    )?;
    sweep_core_leftovers(&paths.core_dir());
    write_manifest(&paths, &service_sha256, &core_name, &core_sha256)?;

    let plist = render_launchd_plist(
        MACOS_SERVICE_LABEL,
        &service_target.to_string_lossy(),
        &paths.service_log_path().to_string_lossy(),
    );
    write_public_file(Path::new(UNIT_PATH), &plist, 0o644)?;

    launchctl(&["enable", &format!("system/{MACOS_SERVICE_LABEL}")])?;
    if let Err(error) = launchctl(&["bootstrap", "system", UNIT_PATH]) {
        let status = Command::new("launchctl")
            .args(["print", &format!("system/{MACOS_SERVICE_LABEL}")])
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        return Err(format!("{error}\n{status}"));
    }
    // With RunAtLoad launchd already started the job; kickstart is a no-op when
    // running and starts it if launchd deferred it.
    let _ = launchctl(&["kickstart", &format!("system/{MACOS_SERVICE_LABEL}")]);
    if let Err(error) = wait_for_service_ready(&paths) {
        let status = Command::new("launchctl")
            .args(["print", &format!("system/{MACOS_SERVICE_LABEL}")])
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        let log = std::fs::read_to_string(paths.service_log_path()).unwrap_or_default();
        return Err(format!(
            "{error}\nlaunchctl print:\n{status}\nservice log:\n{log}"
        ));
    }
    println!(
        "installed LaunchDaemon {} ({} -> {}, core -> {})",
        MACOS_SERVICE_LABEL,
        service_binary.display(),
        service_target.display(),
        core_target.display()
    );
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let paths = ServicePaths::production();
    let _ = launchctl(&["bootout", &format!("system/{MACOS_SERVICE_LABEL}")]);
    let _ = launchctl(&["disable", &format!("system/{MACOS_SERVICE_LABEL}")]);
    wait_until_unloaded();

    let plist = Path::new(UNIT_PATH);
    if let Ok(metadata) = std::fs::symlink_metadata(plist) {
        if metadata.is_dir() {
            return Err(format!(
                "refusing to remove directory at plist path {plist:?}"
            ));
        }
        std::fs::remove_file(plist)
            .map_err(|error| format!("failed to remove plist {plist:?}: {error}"))?;
    }
    remove_tree(&paths.state_dir)?;
    remove_tree(&paths.runtime_dir)?;
    println!(
        "uninstalled LaunchDaemon {} and removed {}",
        MACOS_SERVICE_LABEL,
        paths.state_dir.display()
    );
    Ok(())
}
