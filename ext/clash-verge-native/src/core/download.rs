//! C0: installing a mihomo release into the app's own `core` directory.
//!
//! The asset names, the URLs and the order the download is checked in are upstream's
//! (`src-tauri/src/feat/core_upgrade.rs`), so what lands here is the binary the Tauri
//! app would have bundled: unpacked, executable, and asked for the version the release
//! announced before it is allowed near the live path.

use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};

use super::binary;

const VERSION_URL: &str =
    "https://github.com/MetaCubeX/mihomo/releases/latest/download/version.txt";
const ALPHA_BASE_URL: &str =
    "https://github.com/MetaCubeX/mihomo/releases/download/Prerelease-Alpha";
const RELEASE_DOWNLOAD_URL: &str = "https://github.com/MetaCubeX/mihomo/releases/download";
const VERSION_TIMEOUT: Duration = Duration::from_secs(20);
const PACKAGE_TIMEOUT: Duration = Duration::from_secs(300);
/// Well above any real core package, low enough that a wrong response cannot exhaust memory.
const MAX_PACKAGE_BYTES: u64 = 64 * 1024 * 1024;

/// Installs the latest release of `name` into `directory`, and answers its version.
pub async fn fetch(directory: &Path, name: &str) -> Result<String, String> {
    let alpha = name.ends_with("-alpha");
    let version = latest(alpha).await?;
    let url = package_url(alpha, &version)?;
    let package = download(&url).await?;

    std::fs::create_dir_all(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let staged = stage(directory, name, &package, &version)?;
    let target = directory.join(binary_name(name));
    std::fs::rename(&staged, &target).map_err(|error| format!("{}: {error}", target.display()))?;
    Ok(version)
}

/// The release file's name for this platform, as `scripts/prebuild.mjs` names the
/// bundled sidecar.
fn asset_base_name(alpha: bool) -> Result<&'static str, String> {
    let arch = std::env::consts::ARCH;
    let name = if cfg!(target_os = "windows") {
        match arch {
            "x86_64" => "mihomo-windows-amd64-v2",
            "x86" => "mihomo-windows-386",
            "aarch64" => "mihomo-windows-arm64",
            _ => return Err(unsupported()),
        }
    } else if cfg!(target_os = "macos") {
        match arch {
            "x86_64" if alpha => "mihomo-darwin-amd64-v1-go122",
            "x86_64" => "mihomo-darwin-amd64-v2-go122",
            "aarch64" => "mihomo-darwin-arm64-go122",
            _ => return Err(unsupported()),
        }
    } else {
        match arch {
            "x86_64" => "mihomo-linux-amd64-v2",
            "x86" => "mihomo-linux-386",
            "aarch64" => "mihomo-linux-arm64",
            "arm" => "mihomo-linux-armv7",
            "riscv64" => "mihomo-linux-riscv64",
            "loongarch64" => "mihomo-linux-loong64",
            _ => return Err(unsupported()),
        }
    };
    Ok(name)
}

fn unsupported() -> String {
    format!(
        "no mihomo release for {}-{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Pins the package to the resolved version, so a release moving on mid-upgrade cannot 404.
fn package_url(alpha: bool, version: &str) -> Result<String, String> {
    let asset = asset_base_name(alpha)?;
    let extension = if cfg!(windows) { "zip" } else { "gz" };
    Ok(if alpha {
        format!("{ALPHA_BASE_URL}/{asset}-{version}.{extension}")
    } else {
        format!("{RELEASE_DOWNLOAD_URL}/{version}/{asset}-{version}.{extension}")
    })
}

async fn latest(alpha: bool) -> Result<String, String> {
    let url = if alpha {
        format!("{ALPHA_BASE_URL}/version.txt")
    } else {
        VERSION_URL.to_owned()
    };
    let response = client()?
        .get(&url)
        .timeout(VERSION_TIMEOUT)
        .send()
        .await
        .map_err(|error| format!("{url}: {error}"))?
        .error_for_status()
        .map_err(|error| format!("{url}: {error}"))?;
    let body = response
        .text()
        .await
        .map_err(|error| format!("{url}: {error}"))?;
    // An error page answered with 200 must not become a version, nor reach the URL.
    let version = body.trim();
    if !is_usable_version(version) {
        return Err(format!("{url} returned an unusable version: {version:?}"));
    }
    Ok(version.to_owned())
}

/// Keeps error pages, and anything that could steer the package URL, out of the version.
fn is_usable_version(version: &str) -> bool {
    version.starts_with(|c: char| c.is_ascii_alphanumeric())
        && version.len() <= 64
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

async fn download(url: &str) -> Result<Vec<u8>, String> {
    let response = client()?
        .get(url)
        .timeout(PACKAGE_TIMEOUT)
        .send()
        .await
        .map_err(|error| format!("{url}: {error}"))?
        .error_for_status()
        .map_err(|error| format!("{url}: {error}"))?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_PACKAGE_BYTES)
    {
        return Err(format!("{url} is larger than a core package"));
    }
    let package = response
        .bytes()
        .await
        .map_err(|error| format!("{url}: {error}"))?;
    if package.len() as u64 > MAX_PACKAGE_BYTES {
        return Err(format!("{url} is larger than a core package"));
    }
    Ok(package.to_vec())
}

/// Unpacks, permits and runs the new core before it is allowed near the live path, so a
/// bad download can never replace a working one.
fn stage(directory: &Path, name: &str, package: &[u8], version: &str) -> Result<PathBuf, String> {
    let path = directory.join(format!(".{name}.{}.tmp", std::process::id()));
    let checked = write_staged(&path, package).and_then(|()| {
        let staged = binary::version(&path)?;
        match staged == version {
            true => Ok(()),
            false => Err(format!(
                "the staged core reports {staged}, expected {version}"
            )),
        }
    });
    match checked {
        Ok(()) => Ok(path),
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            Err(error)
        }
    }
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

        file.set_permissions(std::fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    file.sync_all()
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(windows)]
fn unpack(package: &[u8], out: &mut File) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))
        .map_err(|error| format!("invalid core archive: {error}"))?;
    let mut entry = archive
        .by_index(0)
        .map_err(|error| format!("the core archive is empty: {error}"))?;
    std::io::copy(&mut entry, out)
        .map_err(|error| format!("failed to extract the core: {error}"))?;
    Ok(())
}

#[cfg(not(windows))]
fn unpack(package: &[u8], out: &mut File) -> Result<(), String> {
    let mut decoder = flate2::read::GzDecoder::new(package);
    std::io::copy(&mut decoder, out)
        .map_err(|error| format!("failed to decompress the core: {error}"))?;
    Ok(())
}

/// The managed file's name, as `IVerge` names the core.
fn binary_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("clash-verge-nsh/", env!("CARGO_PKG_VERSION")))
        .build()
        // GitHub is reached over TLS, so this client needs the system's trust store — unlike
        // the one that talks to the core (`ready::client`). Say so, because the bare error
        // underneath is `builder error`.
        .map_err(|error| {
            format!(
                "cannot reach GitHub: no HTTPS client from this system's certificate store ({error})"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{binary_name, is_usable_version, package_url};
    use std::io::Write as _;

    #[test]
    fn only_plain_version_tokens_reach_the_package_url() {
        assert!(is_usable_version("v1.19.30"));
        assert!(is_usable_version("alpha-c0e43eb"));
        for rejected in [
            "",
            ".",
            "..",
            "/etc/passwd",
            "v1.19.30 extra",
            "<html>nope</html>",
        ] {
            assert!(!is_usable_version(rejected), "accepted {rejected:?}");
        }
        assert!(!is_usable_version(&"v".repeat(65)));
    }

    #[test]
    fn package_urls_pin_the_resolved_version() {
        let release = package_url(false, "v1.19.30").expect("a release URL");
        assert!(
            release.contains("/releases/download/v1.19.30/"),
            "{release}"
        );
        assert!(
            release.ends_with("-v1.19.30.gz") || release.ends_with("-v1.19.30.zip"),
            "{release}"
        );
        let alpha = package_url(true, "alpha-c0e43eb").expect("an alpha URL");
        assert!(alpha.contains("/Prerelease-Alpha/"), "{alpha}");
    }

    #[test]
    fn the_managed_name_keeps_the_core_name() {
        let expected = if cfg!(windows) {
            "verge-mihomo-alpha.exe"
        } else {
            "verge-mihomo-alpha"
        };
        assert_eq!(binary_name("verge-mihomo-alpha"), expected);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_gzipped_core_unpacks_byte_for_byte() {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder
            .write_all(b"#!/bin/sh\necho Mihomo Meta v1.19.30\n")
            .expect("a payload");
        let package = encoder.finish().expect("a package");

        let out = tempfile::NamedTempFile::new().expect("a temporary file");
        let mut file = out.reopen().expect("a handle");
        super::unpack(&package, &mut file).expect("the package unpacks");
        drop(file);

        assert_eq!(
            std::fs::read(out.path()).expect("the unpacked file"),
            b"#!/bin/sh\necho Mihomo Meta v1.19.30\n"
        );
    }
}
