//! P2-C: starting the core process.
//!
//! The arguments are upstream's (`src-tauri/src/core/manager/state.rs:230`), and so is the
//! order around the spawn: `umask` narrowed for the moment it happens, both pipes drained
//! from the first byte. A full stdout pipe stops mihomo before it ever binds its socket,
//! which looks exactly like a core that is slow to start.

use std::{path::Path, process::Stdio};

use tokio::{
    io::{AsyncBufReadExt as _, AsyncRead, BufReader},
    process::{Child, Command},
};

use super::logs;
use crate::store::dirs::Paths;

/// Spawns `binary` on `paths`, and returns the child with its PID.
///
/// The caller owns the child: draining the pipes happens here, because it has to start
/// before anything else waits on the core.
pub async fn spawn(binary: &Path, paths: &Paths, config: &Path) -> Result<(Child, u32), String> {
    let mut command = Command::new(binary);
    command
        .arg("-d")
        .arg(&paths.home)
        .arg("-f")
        .arg(config)
        .arg(controller_flag())
        .arg(paths.core_ipc())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    if let Ok(sid) = crate::service::windows::current_sid() {
        command.env(
            "LISTEN_NAMEDPIPE_SDDL",
            crate::service::windows::owner_pipe_sddl(&sid),
        );
    }

    // The core's own files — `cache.db` above all — are the user's alone, so it starts
    // with a mask that keeps everything it creates private (`state.rs:224`).
    #[cfg(unix)]
    let previous_mask = unsafe { libc::umask(0o077) };
    let spawned = command.spawn();
    #[cfg(unix)]
    unsafe {
        libc::umask(previous_mask)
    };

    let mut child = spawned
        .map_err(|error| format!("failed to start the core {}: {error}", binary.display()))?;
    let pid = child.id().unwrap_or_default();

    // Both, at once, and before the readiness probe: the core writes its startup lines
    // first, and nobody else will read them.
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(drain(stdout));
    }
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(drain(stderr));
    }
    Ok((child, pid))
}

/// The flag that tells the core where to serve its API: a unix socket on unix, a named
/// pipe on Windows (`state.rs:235`).
fn controller_flag() -> &'static str {
    if cfg!(windows) {
        "-ext-ctl-pipe"
    } else {
        "-ext-ctl-unix"
    }
}

async fn drain(pipe: impl AsyncRead + Unpin) {
    let mut lines = BufReader::new(pipe).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        logs::append(line);
    }
}
