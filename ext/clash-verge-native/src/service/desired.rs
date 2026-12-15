//! Persisted desired state for the minimal service recovery path
//! (`docs/service.md`, upstream `core/desired.rs` trimmed to what this service
//! needs): whether an owner's core should be running, its TUN switch, the
//! rendered config path and the approved core path. The service restores the
//! core from this file after a restart; an explicit `/clash/stop` clears the
//! running intent.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::server::write_private_json;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesiredState {
    pub core_should_be_running: bool,
    pub enable_tun_mode: bool,
    pub core_path: Option<String>,
    pub runtime_dir: Option<String>,
    pub config_path: Option<String>,
    pub generation: u64,
    pub updated_at: u64,
    #[serde(default)]
    pub persistence_error: Option<String>,
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

/// Reads the rendered `tun.enable` flag from a runtime config; a config that
/// does not parse or has no TUN section means TUN is off.
pub fn tun_enabled_in_yaml(yaml: &str) -> bool {
    serde_yaml_ng::from_str::<serde_yaml_ng::Value>(yaml)
        .ok()
        .and_then(|value| {
            value
                .get("tun")
                .and_then(|tun| tun.get("enable"))
                .and_then(|enable| enable.as_bool())
        })
        .unwrap_or(false)
}

/// Loads an owner's desired state, quarantining a corrupt file and falling back
/// to "not running" so stale state can never block service startup.
pub fn load(path: &Path) -> DesiredState {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return DesiredState::default(),
        Err(error) => {
            eprintln!(
                "service: could not read desired state {}: {error}; ignoring recovery hint",
                path.display()
            );
            return DesiredState::default();
        }
    };
    match serde_json::from_slice::<DesiredState>(&bytes) {
        Ok(state) => state,
        Err(error) => {
            eprintln!(
                "service: desired state {} is corrupt ({error}); quarantining it",
                path.display()
            );
            quarantine(path);
            DesiredState::default()
        }
    }
}

fn quarantine(path: &Path) {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "desired-state.json".into());
    let backup: PathBuf = path.with_file_name(format!(
        "{name}.corrupt-{}-{}",
        now_secs(),
        std::process::id()
    ));
    if let Err(error) = std::fs::rename(path, &backup) {
        eprintln!(
            "service: could not quarantine {} to {}: {error}",
            path.display(),
            backup.display()
        );
    }
}

/// Atomically writes the desired state with the service's private JSON helper.
pub fn persist(path: &Path, state: &DesiredState) -> Result<(), String> {
    write_private_json(path, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tun_flag_is_read_from_the_rendered_config() {
        assert!(tun_enabled_in_yaml(
            "tun:\n  enable: true\n  stack: mixed\n"
        ));
        assert!(!tun_enabled_in_yaml(
            "tun:\n  enable: false\n  stack: mixed\n"
        ));
        assert!(!tun_enabled_in_yaml("mode: rule\n"));
        assert!(!tun_enabled_in_yaml("tun: ["));
    }

    #[test]
    fn persist_and_load_round_trip() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("desired-state.json");
        let state = DesiredState {
            core_should_be_running: true,
            enable_tun_mode: true,
            core_path: Some("/state/cores/verge-mihomo".into()),
            runtime_dir: Some("/state/users/1001/runtime".into()),
            config_path: Some("/state/users/1001/runtime/config.yaml".into()),
            generation: 7,
            updated_at: 1234,
            persistence_error: None,
        };
        persist(&path, &state).expect("persist");
        assert_eq!(load(&path), state);
        assert!(load(&temp.path().join("missing.json")).core_should_be_running == false);
    }

    #[test]
    fn corrupt_state_is_quarantined_and_loads_as_stopped() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("desired-state.json");
        std::fs::write(&path, b"{not json").expect("corrupt file");
        let state = load(&path);
        assert!(!state.core_should_be_running);
        assert!(!path.exists());
        let quarantined: Vec<_> = std::fs::read_dir(temp.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("desired-state.json.corrupt-")
            })
            .collect();
        assert_eq!(quarantined.len(), 1);
    }
}
