//! The stable mihomo release packed into the app at build time
//! (`docs/p5-packaging.md` §2, `docs/core.md`).
//!
//! NSH 0.9 has no `resources` field in `nsh.json`, so the compressed binary
//! lives in the Rust extension and is unpacked to `<home>/core/verge-mihomo`
//! the first time the stable core is resolved. An existing managed binary is
//! never overwritten, so `coreDownload()` updates stay in place.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

use super::binary;
use crate::store::dirs::Paths;

/// The file name the stable core is managed under.
pub const NAME: &str = "verge-mihomo";

#[cfg(nsh_bundled_core)]
const PACKAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bundled-core.bin"));

#[cfg(nsh_bundled_core)]
const VERSION: &str = env!("NSH_BUNDLED_CORE_VERSION");

/// Materializes the bundled stable core at `<home>/core/verge-mihomo` when it is
/// missing. Development builds without an embedded core do nothing.
pub fn ensure(paths: &Paths, name: &str) -> Result<(), String> {
    #[cfg(nsh_bundled_core)]
    {
        if name != NAME {
            return Ok(());
        }
        let target = paths.core_binary(name);
        crate::perf::mark("core-bundled-check-start");
        if binary::is_executable(&target) {
            crate::perf::mark("core-bundled-present");
            return Ok(());
        }
        materialize(&target, PACKAGE, VERSION)?;
        crate::perf::mark("core-bundled-extracted");
        eprintln!(
            "core: extracted bundled mihomo {VERSION} to {}",
            target.display()
        );
        Ok(())
    }
    #[cfg(not(nsh_bundled_core))]
    {
        let _ = (paths, name);
        Ok(())
    }
}

/// Unpacks `package` beside `target`, checks its `-v` output and renames it into
/// place. A failed check leaves neither a temporary file nor `target`.
fn materialize(target: &Path, package: &[u8], expected: &str) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("invalid core path: {}", target.display()))?;
    let staged = target.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    let _ = fs::remove_file(&staged);
    let result = write_staged(&staged, package).and_then(|()| {
        let version = binary::version(&staged)?;
        if version != expected {
            return Err(format!(
                "the bundled core reports {version}, expected {expected}"
            ));
        }
        fs::rename(&staged, target)
            .map_err(|error| format!("{}: {error}", target.display()))
    });
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

fn write_staged(path: &Path, package: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    unpack(package, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        file.set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    file.sync_all()
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(windows)]
fn unpack(package: &[u8], out: &mut impl Write) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))
        .map_err(|error| format!("invalid bundled core archive: {error}"))?;
    let mut entry = archive
        .by_index(0)
        .map_err(|error| format!("the bundled core archive is empty: {error}"))?;
    std::io::copy(&mut entry, out)
        .map_err(|error| format!("failed to extract the bundled core: {error}"))?;
    Ok(())
}

#[cfg(not(windows))]
fn unpack(package: &[u8], out: &mut impl Write) -> Result<(), String> {
    let mut decoder = flate2::read::GzDecoder::new(package);
    std::io::copy(&mut decoder, out)
        .map_err(|error| format!("failed to decompress the bundled core: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::materialize;
    use std::{io::Write as _, path::PathBuf};

    fn gzipped(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(bytes).expect("a payload");
        encoder.finish().expect("a package")
    }

    #[cfg(not(windows))]
    #[test]
    fn a_bundled_core_is_unpacked_executable_and_version_checked() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let target = tmp.path().join("core/verge-mihomo");
        let package = gzipped(b"#!/bin/sh\necho Mihomo Meta v1.19.35 linux amd64\n");

        materialize(&target, &package, "v1.19.35").expect("the core materializes");
        assert!(target.is_file());
        let leftovers: Vec<PathBuf> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.file_name().unwrap().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_wrong_version_is_refused_and_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let target = tmp.path().join("core/verge-mihomo");
        let package = gzipped(b"#!/bin/sh\necho Mihomo Meta v1.0.0 linux amd64\n");

        let error = materialize(&target, &package, "v1.19.35").expect_err("a wrong version");
        assert!(error.contains("v1.0.0"), "{error}");
        assert!(!target.exists());
    }
}
