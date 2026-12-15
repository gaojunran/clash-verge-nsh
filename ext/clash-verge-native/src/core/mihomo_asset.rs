//! Mihomo release asset names for each compiled platform, shared by `build.rs`
//! (embedded stable core) and `core::download` (downloaded core).

/// The stable mihomo release embedded in packaged apps.
#[cfg_attr(not(test), allow(dead_code))]
pub const MIHOMO_VERSION: &str = "v1.19.35";

/// The release asset base name for `(os, arch)` using Rust's target spellings
/// (`macos`/`aarch64`), matching upstream `core_upgrade.rs` and the published
/// MetaCubeX/mihomo assets.
pub fn asset_base_name(os: &str, arch: &str, alpha: bool) -> Option<&'static str> {
    let name = match (os, arch) {
        ("windows", "x86_64") => "mihomo-windows-amd64-v2",
        ("windows", "x86") => "mihomo-windows-386",
        ("windows", "aarch64") => "mihomo-windows-arm64",
        ("macos", "x86_64") if alpha => "mihomo-darwin-amd64-v1-go122",
        ("macos", "x86_64") => "mihomo-darwin-amd64-v2-go122",
        ("macos", "aarch64") => "mihomo-darwin-arm64-go122",
        ("linux", "x86_64") => "mihomo-linux-amd64-v2",
        ("linux", "x86") => "mihomo-linux-386",
        ("linux", "aarch64") => "mihomo-linux-arm64",
        ("linux", "arm") => "mihomo-linux-armv7",
        ("linux", "riscv64") => "mihomo-linux-riscv64",
        ("linux", "loongarch64") => "mihomo-linux-loong64",
        _ => return None,
    };
    Some(name)
}

/// The release file name: `.gz` on Unix and `.zip` on Windows.
pub fn release_asset_name(os: &str, arch: &str, alpha: bool, version: &str) -> Option<String> {
    let base = asset_base_name(os, arch, alpha)?;
    let extension = if os == "windows" { "zip" } else { "gz" };
    Some(format!("{base}-{version}.{extension}"))
}

#[cfg(test)]
mod tests {
    use super::{MIHOMO_VERSION, asset_base_name, release_asset_name};

    #[test]
    fn stable_assets_cover_the_desktop_targets_upstream_ships() {
        assert_eq!(
            release_asset_name("macos", "aarch64", false, MIHOMO_VERSION).as_deref(),
            Some("mihomo-darwin-arm64-go122-v1.19.35.gz")
        );
        assert_eq!(
            release_asset_name("macos", "x86_64", false, MIHOMO_VERSION).as_deref(),
            Some("mihomo-darwin-amd64-v2-go122-v1.19.35.gz")
        );
        assert_eq!(
            release_asset_name("windows", "x86_64", false, MIHOMO_VERSION).as_deref(),
            Some("mihomo-windows-amd64-v2-v1.19.35.zip")
        );
        assert_eq!(
            release_asset_name("linux", "x86_64", false, MIHOMO_VERSION).as_deref(),
            Some("mihomo-linux-amd64-v2-v1.19.35.gz")
        );
    }

    #[test]
    fn alpha_uses_upstreams_darwin_amd64_asset() {
        assert_eq!(
            asset_base_name("macos", "x86_64", true),
            Some("mihomo-darwin-amd64-v1-go122")
        );
        assert_eq!(
            release_asset_name("windows", "x86_64", true, "v1.0.0").as_deref(),
            Some("mihomo-windows-amd64-v2-v1.0.0.zip")
        );
    }

    #[test]
    fn unsupported_targets_have_no_asset() {
        assert_eq!(asset_base_name("macos", "arm", false), None);
        assert_eq!(
            release_asset_name("plan9", "x86_64", false, MIHOMO_VERSION),
            None
        );
    }
}
