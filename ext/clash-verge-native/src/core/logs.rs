//! P2-C: what the core says.
//!
//! Two sinks, as upstream has (`src-tauri/src/core/manager/state.rs:290`): the ring the
//! shell reads with `coreLogs()`, and `<home>/logs/sidecar/sidecar_latest.log`, which
//! outlives the process and the app for whoever has to read it afterwards.
//!
//! The ring is `clash_verge_logging`'s own: it holds the last 100 lines, the number the
//! Tauri app's logs page reads from it too.

use std::{
    fs::{File, OpenOptions},
    io::Write as _,
    sync::{Mutex, OnceLock},
};

use clash_verge_logging::LogRing;

use crate::store::dirs::Paths;

static RING: OnceLock<LogRing> = OnceLock::new();
static SIDECAR: Mutex<Option<File>> = Mutex::new(None);

fn ring() -> &'static LogRing {
    RING.get_or_init(LogRing::new)
}

/// Opens this run's log file and empties the ring: what the shell shows is the core that
/// is running, not the one before it.
pub fn prepare(paths: &Paths) -> Result<(), String> {
    ring().clear_logs();
    let path = paths.logs.join("sidecar").join("sidecar_latest.log");
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    *SIDECAR.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(file);
    Ok(())
}

/// One line the core wrote, to both sinks.
pub fn append(line: String) {
    if line.trim().is_empty() {
        return;
    }
    ring().append_log(line.clone());
    let mut file = SIDECAR.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(file) = file.as_mut() {
        // `File` writes through to the OS: no buffer to flush, so a crash keeps the line.
        let _ = writeln!(file, "{line}");
    }
}

/// The ring, oldest first.
pub fn lines() -> Vec<String> {
    ring().get_logs()
}

#[cfg(test)]
mod tests {
    use super::{append, lines, prepare};
    use crate::store::dirs::Paths;

    // The ring and the file are the process's, so one test covers both behaviours.
    #[test]
    fn lines_reach_the_ring_and_the_file_until_the_next_run() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        prepare(&paths).expect("the log file opens");

        append("start".into());
        append("  ".into());
        assert_eq!(lines(), vec!["start".to_owned()], "a blank line is noise");
        let file = std::fs::read_to_string(paths.logs.join("sidecar").join("sidecar_latest.log"))
            .expect("the log file is readable");
        assert_eq!(file, "start\n", "the file holds the core's own lines");

        prepare(&paths).expect("the log file opens again");
        assert!(lines().is_empty(), "the shell shows the core that runs now");
        let file = std::fs::read_to_string(paths.logs.join("sidecar").join("sidecar_latest.log"))
            .expect("the log file is readable");
        assert!(
            file.is_empty(),
            "the file is this run's, not the last one's"
        );
    }
}
