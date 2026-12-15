//! `clash-verge-nsh-service`: the privileged helper binary (P4 batch 1, extended
//! to macOS LaunchDaemon and Windows SCM in P9).
//!
//! Subcommands:
//!   install --core <path> --sha256 <hex> [--gid <gid>]   (root/admin)
//!   uninstall                                            (root/admin)
//!   run                                                  (systemd/launchd/SCM, root/admin)
//!
//! The binary only builds with `--features server`; the app links the client
//! half of the same module and never touches upstream's `clash-verge-service`.

use clash_verge_native::service::{ServicePaths, SERVICE_SLUG, install, server};

const USAGE: &str = "usage: clash-verge-nsh-service <run | uninstall | install --core <path> --sha256 <hex> [--gid <gid>]>";

fn run_cli() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("install") => install::install_from_args(&arguments[1..]),
        Some("uninstall") if arguments.len() == 1 => install::uninstall(),
        Some("uninstall") => Err("uninstall takes no arguments".into()),
        Some("run") if arguments.len() == 1 => {
            install::require_root("run")?;
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("failed to create the async runtime: {error}"))
                .and_then(|runtime| {
                    runtime.block_on(server::run_server(ServicePaths::production()))
                })
        }
        Some("run") => Err("run takes no arguments".into()),
        _ => Err(USAGE.to_owned()),
    }
}

#[cfg(windows)]
mod service {
    use std::{
        ffi::OsString,
        time::Duration,
    };

    use clash_verge_native::service::{ServicePaths, server, windows as windows_security};
    use windows_service::{
        define_windows_service,
        service::{
            ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
            ServiceType,
        },
        service_control_handler::{self, ServiceControlHandlerResult},
        service_dispatcher,
    };

    define_windows_service!(ffi_service_main, service_main);

    pub fn try_run_as_service() -> bool {
        match service_dispatcher::start(clash_verge_native::service::paths::WINDOWS_SERVICE_NAME, ffi_service_main) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("clash-verge-nsh-service: not started by SCM ({error}); running CLI");
                false
            }
        }
    }

    fn service_main(_arguments: Vec<OsString>) {
        windows_security::append_service_log(&format!(
            "clash-verge-nsh-service {} service_main starting",
            env!("CARGO_PKG_VERSION")
        ));
        let (shutdown_tx, mut shutdown_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        let event_handler = move |control_event| -> ServiceControlHandlerResult {
            match control_event {
                ServiceControl::Stop | ServiceControl::Shutdown => {
                    let _ = shutdown_tx.send(());
                    ServiceControlHandlerResult::NoError
                }
                ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                _ => ServiceControlHandlerResult::NotImplemented,
            }
        };
        let status_handle = match service_control_handler::register(
            clash_verge_native::service::paths::WINDOWS_SERVICE_NAME,
            event_handler,
        ) {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("clash-verge-nsh-service: failed to register service control handler: {error}");
                return;
            }
        };
        let report = |state: ServiceState, controls: ServiceControlAccept, exit_code: u32| {
            let _ = status_handle.set_service_status(ServiceStatus {
                service_type: ServiceType::OWN_PROCESS,
                current_state: state,
                controls_accepted: controls,
                exit_code: ServiceExitCode::Win32(exit_code),
                checkpoint: 0,
                wait_hint: Duration::default(),
                process_id: None,
            });
        };
        report(
            ServiceState::Running,
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            0,
        );
        let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("clash-verge-nsh-service: failed to create the async runtime: {error}");
                report(ServiceState::Stopped, ServiceControlAccept::empty(), 1);
                return;
            }
        };
        let result = runtime.block_on(async {
            server::run_server_until(ServicePaths::production(), async {
                let _ = shutdown_rx.recv().await;
            })
            .await
        });
        let fatal = match &result {
            Ok(()) => {
                windows_security::append_service_log("service_main stopped normally");
                false
            }
            Err(error) => {
                windows_security::append_service_log(&format!("service_main failed: {error}"));
                eprintln!("clash-verge-nsh-service: {error}");
                true
            }
        };
        report(
            ServiceState::Stopped,
            ServiceControlAccept::empty(),
            if fatal { 1 } else { 0 },
        );
    }
}

#[cfg(windows)]
fn main() {
    if service::try_run_as_service() {
        return;
    }
    if let Err(error) = run_cli() {
        eprintln!("{SERVICE_SLUG}: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    if let Err(error) = run_cli() {
        eprintln!("{SERVICE_SLUG}: {error}");
        std::process::exit(1);
    }
}
