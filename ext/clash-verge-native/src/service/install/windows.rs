//! Windows SCM service installation (`clash_verge_nsh_service`, auto-start),
//! with the service binary and approved core under ProgramData.

use std::{
    ffi::c_void,
    path::Path,
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{
        GetLastError, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST,
        ERROR_SERVICE_NOT_ACTIVE,
    },
    System::Services::{
        ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
        OpenSCManagerW, OpenServiceW, QueryServiceStatus, StartServiceW, SC_HANDLE,
        SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_ALL_ACCESS, SERVICE_AUTO_START,
        SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP, SERVICE_ERROR_NORMAL, SERVICE_QUERY_STATUS,
        SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
        SERVICE_WIN32_OWN_PROCESS,
    },
};

use super::super::paths::WINDOWS_SERVICE_NAME;
use super::*;

struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseServiceHandle(self.0) };
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn last_error(context: &str) -> String {
    format!("{context}: {}", std::io::Error::last_os_error())
}

fn open_manager(access: u32) -> Result<ScHandle, String> {
    let manager = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), access) };
    if manager.is_null() {
        return Err(last_error("failed to open the Service Control Manager (run elevated)"));
    }
    Ok(ScHandle(manager))
}

fn open_service(manager: SC_HANDLE, access: u32) -> Result<Option<ScHandle>, String> {
    let name = wide(WINDOWS_SERVICE_NAME);
    let service = unsafe { OpenServiceW(manager, name.as_ptr(), access) };
    if service.is_null() {
        let error = unsafe { GetLastError() };
        if error == ERROR_SERVICE_DOES_NOT_EXIST {
            return Ok(None);
        }
        return Err(format!(
            "failed to open service {WINDOWS_SERVICE_NAME}: Win32 error {error}"
        ));
    }
    Ok(Some(ScHandle(service)))
}

fn wait_for_state(service: SC_HANDLE, desired: u32, timeout: Duration, what: &str) -> Result<(), String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { QueryServiceStatus(service, &mut status) } == 0 {
            return Err(last_error("failed to query service status"));
        }
        if status.dwCurrentState == desired {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!(
                "timed out waiting for {WINDOWS_SERVICE_NAME} to become {what} (state {})",
                status.dwCurrentState
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn stop_service(service: SC_HANDLE) -> Result<(), String> {
    let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { ControlService(service, SERVICE_CONTROL_STOP, &mut status) } == 0
        && unsafe { GetLastError() } != ERROR_SERVICE_NOT_ACTIVE
    {
        return Err(last_error("failed to stop the service"));
    }
    wait_for_state(service, SERVICE_STOPPED, Duration::from_secs(20), "stopped")
}

fn stop_existing_service() -> Result<(), String> {
    let manager = open_manager(SC_MANAGER_CONNECT)?;
    if let Some(service) = open_service(
        manager.0,
        SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_CHANGE_CONFIG | SERVICE_START,
    )? {
        let _ = stop_service(service.0);
    }
    Ok(())
}

fn register_and_start(binary: &Path) -> Result<(), String> {
    let manager = open_manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    let name = wide(WINDOWS_SERVICE_NAME);
    let display = wide("Clash Verge Nsh Service");
    let command = wide(&format!("\"{}\"", binary.display()));
    let existing = open_service(manager.0, SERVICE_ALL_ACCESS)?;
    let service = match existing {
        Some(service) => {
            stop_service(service.0)?;
            if unsafe {
                ChangeServiceConfigW(
                    service.0,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    command.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    display.as_ptr(),
                )
            } == 0
            {
                return Err(last_error("failed to update the service configuration"));
            }
            service
        }
        None => {
            let service = unsafe {
                CreateServiceW(
                    manager.0,
                    name.as_ptr(),
                    display.as_ptr(),
                    SERVICE_ALL_ACCESS,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    command.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                )
            };
            if service.is_null() {
                return Err(last_error("failed to create the service"));
            }
            ScHandle(service)
        }
    };
    if unsafe { StartServiceW(service.0, 0, std::ptr::null()) } == 0 {
        let error = unsafe { GetLastError() };
        if error != ERROR_SERVICE_ALREADY_RUNNING {
            return Err(format!(
                "failed to start {WINDOWS_SERVICE_NAME}: Win32 error {error}"
            ));
        }
    }
    wait_for_state(service.0, SERVICE_RUNNING, Duration::from_secs(20), "running")
}

fn stop_and_delete_service() -> Result<(), String> {
    let manager = open_manager(SC_MANAGER_CONNECT)?;
    let Some(service) = open_service(
        manager.0,
        SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_ALL_ACCESS,
    )? else {
        return Ok(());
    };
    let _ = stop_service(service.0);
    if unsafe { DeleteService(service.0) } == 0 {
        let error = unsafe { GetLastError() };
        if error != ERROR_SERVICE_DOES_NOT_EXIST {
            return Err(format!(
                "failed to delete service {WINDOWS_SERVICE_NAME}: Win32 error {error}"
            ));
        }
    }
    Ok(())
}

pub fn install(args: InstallArgs) -> Result<(), String> {
    let (core_name, core_sha256, core_metadata) =
        validate_core_source(&args.core, &args.sha256)?;
    let service_binary = std::env::current_exe()
        .map_err(|error| format!("could not locate the service binary: {error}"))?;
    let service_sha256 = sha256_file(&service_binary)?;
    let paths = ServicePaths::production();

    // Stop a previous instance before replacing binaries it may hold open.
    stop_existing_service()?;
    ensure_state_layout(&paths)?;
    ensure_root_dir(&paths.runtime_dir, 0o700)?;

    let service_target = paths.service_binary();
    publish_file(
        &service_binary,
        &service_target,
        &service_sha256,
        0o750,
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
        0o750,
        core_metadata.modified().ok(),
    )?;
    sweep_core_leftovers(&paths.core_dir());
    write_manifest(&paths, &service_sha256, &core_name, &core_sha256)?;

    register_and_start(&service_target)?;
    let marker = write_public_file(&paths.unit_path, "clash_verge_nsh_service\n", 0o600);
    if let Err(error) = marker {
        let _ = stop_and_delete_service();
        return Err(error);
    }
    if let Err(error) = wait_for_service_ready(&paths) {
        let status = std::process::Command::new("sc.exe")
            .args(["query", WINDOWS_SERVICE_NAME])
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        let log = std::fs::read_to_string(paths.service_log_path()).unwrap_or_default();
        let _ = stop_and_delete_service();
        let _ = remove_tree(&paths.state_dir);
        return Err(format!("{error}\nsc query:\n{status}\nservice log:\n{log}"));
    }
    println!(
        "installed service {} ({} -> {}, core -> {})",
        WINDOWS_SERVICE_NAME,
        service_binary.display(),
        service_target.display(),
        core_target.display()
    );
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let paths = ServicePaths::production();
    stop_and_delete_service()?;
    remove_tree(&paths.state_dir)?;
    remove_tree(&paths.runtime_dir)?;
    println!(
        "uninstalled service {WINDOWS_SERVICE_NAME} and removed {}",
        paths.state_dir.display()
    );
    Ok(())
}

// Keep `c_void` referenced on all feature combinations of the Windows module.
#[allow(dead_code)]
fn _unused(_: *mut c_void) {}
