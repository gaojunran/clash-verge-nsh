//! Embeds the stable mihomo release so packaged apps can start a core offline
//! (`docs/p5-packaging.md` §2). The compressed asset is cached outside the
//! repository: binaries are never committed (`docs/core.md`).

use std::{
    env,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const MIHOMO_VERSION: &str = "v1.19.35";

fn main() {
    println!("cargo:rustc-check-cfg=cfg(nsh_bundled_core)");
    println!("cargo:rerun-if-env-changed=NSH_BUNDLED_CORE");
    println!("cargo:rerun-if-env-changed=NSH_MIHOMO_GZ");
    println!("cargo:rerun-if-env-changed=NSH_MIHOMO_CACHE");
    println!("cargo:rerun-if-changed=../../nsh.json");

    // The web target has no process to run and would only bloat the wasm.
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return;
    }

    let mode = env::var("NSH_BUNDLED_CORE").unwrap_or_default();
    if mode == "0" {
        return;
    }
    let strict = mode == "1";

    let Some(asset) = asset_name() else {
        let message = format!(
            "no bundled mihomo asset for {}-{}",
            env::var("CARGO_CFG_TARGET_OS").unwrap_or_default(),
            env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default()
        );
        if strict {
            panic!("{message}");
        }
        println!("cargo:warning={message}; the app will fall back to a downloaded core");
        return;
    };

    match bundled_asset(&asset) {
        Ok(path) => {
            let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
            let target = out.join("bundled-core.bin");
            fs::copy(&path, &target).unwrap_or_else(|error| {
                panic!("cannot copy {} to {}: {error}", path.display(), target.display())
            });
            println!("cargo:rustc-cfg=nsh_bundled_core");
            println!("cargo:rustc-env=NSH_BUNDLED_CORE_VERSION={MIHOMO_VERSION}");
        }
        Err(error) if strict => panic!("cannot bundle mihomo {MIHOMO_VERSION}: {error}"),
        Err(error) => println!(
            "cargo:warning=cannot bundle mihomo {MIHOMO_VERSION} ({error}); the app will fall back to a downloaded core"
        ),
    }
}

fn asset_name() -> Option<String> {
    let os = env::var("CARGO_CFG_TARGET_OS").ok()?;
    let arch = env::var("CARGO_CFG_TARGET_ARCH").ok()?;
    let base = match (os.as_str(), arch.as_str()) {
        ("windows", "x86_64") => "mihomo-windows-amd64-v2",
        ("windows", "x86") => "mihomo-windows-386",
        ("windows", "aarch64") => "mihomo-windows-arm64",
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
    let extension = if os == "windows" { "zip" } else { "gz" };
    Some(format!("{base}-{MIHOMO_VERSION}.{extension}"))
}

fn bundled_asset(asset: &str) -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("NSH_MIHOMO_GZ").map(PathBuf::from) {
        if !path.is_file() {
            return Err(format!("NSH_MIHOMO_GZ names {}, which is not a file", path.display()));
        }
        println!("cargo:rerun-if-changed={}", path.display());
        return Ok(path);
    }

    let cache = cache_dir()?;
    let path = cache.join(asset);
    if path.is_file() {
        println!("cargo:rerun-if-changed={}", path.display());
        return Ok(path);
    }
    fs::create_dir_all(&cache).map_err(|error| format!("{}: {error}", cache.display()))?;
    let url = format!(
        "https://github.com/MetaCubeX/mihomo/releases/download/{MIHOMO_VERSION}/{asset}"
    );
    let temporary = cache.join(format!(".{asset}.{}.tmp", std::process::id()));
    let status = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "--connect-timeout", "20", "-o"])
        .arg(&temporary)
        .arg(&url)
        .status()
        .map_err(|error| format!("cannot run curl for {url}: {error}"))?;
    if !status.success() {
        let _ = fs::remove_file(&temporary);
        return Err(format!("curl failed for {url} ({status})"));
    }
    if fs::metadata(&temporary).map(|metadata| metadata.len()).unwrap_or(0) == 0 {
        let _ = fs::remove_file(&temporary);
        return Err(format!("{url} downloaded an empty file"));
    }
    fs::rename(&temporary, &path).map_err(|error| format!("{}: {error}", path.display()))?;
    println!("cargo:rerun-if-changed={}", path.display());
    Ok(path)
}

fn cache_dir() -> Result<PathBuf, String> {
    if let Some(dir) = env::var_os("NSH_MIHOMO_CACHE").map(PathBuf::from) {
        return Ok(dir);
    }
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
        .ok_or_else(|| "neither XDG_CACHE_HOME nor HOME is set".to_owned())?;
    Ok(base.join("clash-verge-nsh/mihomo"))
}
