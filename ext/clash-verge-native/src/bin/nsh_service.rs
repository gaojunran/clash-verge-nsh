//! `clash-verge-nsh-service`: the privileged helper binary (P4 batch 1).
//!
//! Subcommands:
//!   install --core <path> --sha256 <hex> [--gid <gid>]   (root)
//!   uninstall                                            (root)
//!   run                                                  (systemd, root)
//!
//! The binary only builds with `--features server`; the app links the client
//! half of the same module and never touches upstream's `clash-verge-service`.

use clash_verge_native::service::{ServicePaths, install, server, SERVICE_SLUG};

const USAGE: &str = "usage: clash-verge-nsh-service <run | uninstall | install --core <path> --sha256 <hex> [--gid <gid>]>";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let result = match arguments.first().map(String::as_str) {
        Some("install") => install::install_from_args(&arguments[1..]),
        Some("uninstall") if arguments.len() == 1 => install::uninstall(),
        Some("uninstall") => Err("uninstall takes no arguments".into()),
        Some("run") if arguments.len() == 1 => {
            if unsafe { libc::geteuid() } != 0 {
                Err(format!("{SERVICE_SLUG} run must run as root (started by systemd)"))
            } else {
                tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("failed to create the async runtime: {error}"))
                    .and_then(|runtime| {
                        runtime.block_on(server::run_server(ServicePaths::production()))
                    })
            }
        }
        Some("run") => Err("run takes no arguments".into()),
        _ => Err(USAGE.to_owned()),
    };
    if let Err(error) = result {
        eprintln!("{SERVICE_SLUG}: {error}");
        std::process::exit(1);
    }
}
