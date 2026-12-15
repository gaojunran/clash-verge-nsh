//! C0: which core binary the app runs, and the version it reports.
//!
//! NSH has no Tauri `bundle.externalBin` (`docs/p2-runtime.md` R2), so the app decides:
//! the variable first (a package or a developer points at a file), then the stable
//! release packed into the app (unpacked to `<home>/core` on first resolve), then the
//! one it manages under `<home>/core`, then whatever `PATH` has.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::store::dirs::Paths;

/// Names the core binary to run instead of the managed one.
pub const ENV: &str = "NSH_CLASH_CORE";

/// The binary to spawn for the core named `name` (`verge-mihomo`, `-alpha`).
pub fn resolve(paths: &Paths, name: &str) -> Result<PathBuf, String> {
    resolve_from(std::env::var_os(ENV), paths, name)
}

/// Where the core binary is without unpacking the bundled one: safe for a path
/// display on a page while a start is still materializing it elsewhere.
pub fn locate(paths: &Paths, name: &str) -> Result<PathBuf, String> {
    locate_from(std::env::var_os(ENV), paths, name)
}

fn locate_from(
    named: Option<std::ffi::OsString>,
    paths: &Paths,
    name: &str,
) -> Result<PathBuf, String> {
    if let Some(path) = named.map(PathBuf::from) {
        // A variable that names nothing is a typo, not an invitation to guess: say so
        // rather than silently running a different core than the one asked for.
        return match is_executable(&path) {
            true => Ok(path),
            false => Err(format!(
                "{ENV} names {}, which is not an executable file",
                path.display()
            )),
        };
    }
    let managed = paths.core_binary(name);
    if is_executable(&managed) {
        return Ok(managed);
    }
    if let Some(found) = search_path(name) {
        return Ok(found);
    }
    Err(format!(
        "no {name} core: put one in {} or name one in {ENV}",
        managed.display()
    ))
}

/// [`resolve`] with the variable already read, so a test says what it names rather than
/// writing to the process's environment.
fn resolve_from(
    named: Option<std::ffi::OsString>,
    paths: &Paths,
    name: &str,
) -> Result<PathBuf, String> {
    if let Some(path) = named.map(PathBuf::from) {
        // A variable that names nothing is a typo, not an invitation to guess: say so
        // rather than silently running a different core than the one asked for.
        return match is_executable(&path) {
            true => Ok(path),
            false => Err(format!(
                "{ENV} names {}, which is not an executable file",
                path.display()
            )),
        };
    }

    super::bundled::ensure(paths, name)?;
    locate_from(None, paths, name)
}

/// The version a binary reports (`Mihomo Meta v1.19.30 linux amd64 with go1.22`): its
/// third word, as upstream reads it (`src-tauri/src/feat/core_upgrade.rs:449`).
pub fn version(path: &Path) -> Result<String, String> {
    let output = command(path)
        .arg("-v")
        .output()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !output.status.success() {
        return Err(format!(
            "{} -v exited with {}",
            path.display(),
            output.status
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .split_whitespace()
        .nth(2)
        .map(str::to_owned)
        .ok_or_else(|| {
            format!(
                "unexpected version output from {}: {stdout}",
                path.display()
            )
        })
}

fn search_path(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|directory| directory.join(&file))
        .find(|candidate| is_executable(candidate))
}

pub(super) fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        path.metadata()
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Keeps the `-v` probe from flashing a console window.
fn command(program: &Path) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

#[cfg(test)]
mod tests {
    use super::{ENV, resolve_from};
    use crate::store::dirs::Paths;

    #[test]
    fn the_variable_names_the_binary() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        let named = tmp.path().join("my-core");
        std::fs::write(&named, b"#!/bin/sh\n").expect("a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&named, std::fs::Permissions::from_mode(0o755))
                .expect("an executable");
        }

        assert_eq!(
            resolve_from(Some(named.clone().into()), &paths, "verge-mihomo")
                .expect("the named core"),
            named
        );

        // A typo must not fall through to another binary: the user asked for this one.
        let missing = tmp.path().join("typo");
        let error = resolve_from(Some(missing.clone().into()), &paths, "verge-mihomo")
            .expect_err("a missing core is reported");
        assert!(error.contains(&missing.display().to_string()), "{error}");
    }

    #[test]
    fn the_managed_binary_comes_before_the_path() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        std::fs::create_dir_all(&paths.core).expect("the core directory");
        let managed = paths.core_binary("verge-mihomo");
        std::fs::write(&managed, b"#!/bin/sh\n").expect("a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&managed, std::fs::Permissions::from_mode(0o755))
                .expect("an executable");
        }

        assert_eq!(
            resolve_from(None, &paths, "verge-mihomo").expect("the managed core"),
            managed
        );
    }

    #[cfg(nsh_bundled_core)]
    #[test]
    fn the_bundled_stable_core_is_materialized_when_missing() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        let resolved = resolve_from(None, &paths, "verge-mihomo").expect("the bundled core");
        assert_eq!(resolved, paths.core_binary("verge-mihomo"));
        assert!(resolved.is_file());
        let version = super::version(&resolved).expect("the bundled core reports a version");
        assert_eq!(version, env!("NSH_BUNDLED_CORE_VERSION"));
    }

    #[test]
    fn nothing_found_names_both_places() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        // A name no `PATH` holds, so the answer cannot depend on this machine.
        let error =
            resolve_from(None, &paths, "verge-mihomo-nsh-test").expect_err("no core is reported");
        assert!(
            error.contains(
                &paths
                    .core_binary("verge-mihomo-nsh-test")
                    .display()
                    .to_string()
            ),
            "{error}"
        );
        assert!(error.contains(ENV), "{error}");
    }
}
