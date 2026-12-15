//! System information read from Linux's own files (`/etc/os-release` and `/proc`),
//! so the home page's system card needs no new dependency and reports the real
//! machine rather than a compile-time constant.

use super::SystemInfo;

const OS_RELEASE: &str = "/etc/os-release";
const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";
const PROC_VERSION: &str = "/proc/version";
const MEMINFO: &str = "/proc/meminfo";
const UPTIME: &str = "/proc/uptime";

fn read_text(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let unquoted = if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        &value[1..value.len() - 1]
    } else {
        value
    };
    unquoted
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
        .replace("\\$", "$")
        .replace("\\`", "`")
}

/// `/etc/os-release`'s `PRETTY_NAME` when present, else `NAME VERSION` (with the
/// repeated name trimmed, as upstream's `getOsInfo` does).
fn parse_os_release(text: &str) -> Option<String> {
    let mut pretty = None;
    let mut name = None;
    let mut version = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = unquote(value);
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            "VERSION" => version = Some(value),
            _ => {}
        }
    }
    if let Some(pretty) = pretty {
        return Some(pretty);
    }
    match (name, version) {
        (Some(name), Some(version)) => {
            if version.to_lowercase().starts_with(&name.to_lowercase()) {
                Some(version)
            } else {
                Some(format!("{name} {version}"))
            }
        }
        (Some(name), None) => Some(name),
        (None, Some(version)) => Some(version),
        (None, None) => None,
    }
}

/// `/proc/meminfo`'s total and available memory in bytes; `MemAvailable` falls back
/// to `MemFree` on kernels that predate it.
fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let mut total = None;
    let mut available = None;
    let mut free = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(value) = parts.next().and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total = Some(value),
            "MemAvailable:" => available = Some(value),
            "MemFree:" => free = Some(value),
            _ => {}
        }
    }
    let total = total?;
    let available = available.or(free).unwrap_or(0);
    Some((
        total.saturating_sub(available).saturating_mul(1024),
        total.saturating_mul(1024),
    ))
}

/// `/proc/uptime`'s first value (seconds since boot), truncated to whole seconds.
fn parse_uptime(text: &str) -> Option<u64> {
    let first = text.split_whitespace().next()?;
    let seconds = first.parse::<f64>().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds as u64)
}

/// `/proc/version`'s "Linux version <release>" field, for kernels without
/// `/proc/sys/kernel/osrelease`.
fn kernel_from_proc_version(text: &str) -> Option<String> {
    let mut words = text.split_whitespace();
    let _linux = words.next()?;
    let _version = words.next()?;
    words.next().map(str::to_owned)
}

pub fn system_info() -> SystemInfo {
    let os = read_text(OS_RELEASE)
        .and_then(|text| parse_os_release(&text))
        .unwrap_or_else(|| std::env::consts::OS.to_owned());
    let kernel = read_text(KERNEL_RELEASE)
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .or_else(|| read_text(PROC_VERSION).and_then(|text| kernel_from_proc_version(&text)))
        .unwrap_or_default();
    let (memory_used, memory_total) = read_text(MEMINFO)
        .and_then(|text| parse_meminfo(&text))
        .unwrap_or((0, 0));
    let uptime = read_text(UPTIME)
        .and_then(|text| parse_uptime(&text))
        .unwrap_or(0);
    SystemInfo {
        os,
        kernel,
        arch: std::env::consts::ARCH.to_owned(),
        memory_used,
        memory_total,
        uptime,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_meminfo, parse_os_release, parse_uptime, system_info};

    #[test]
    fn os_release_prefers_pretty_name_and_joins_name_and_version() {
        let ubuntu = "NAME=\"Ubuntu\"\nVERSION=\"22.04 LTS (Jammy Jellyfish)\"\nPRETTY_NAME=\"Ubuntu 22.04 LTS\"\n";
        assert_eq!(
            parse_os_release(ubuntu).as_deref(),
            Some("Ubuntu 22.04 LTS")
        );

        let joined = "NAME=\"Debian\"\nVERSION=\"12 (bookworm)\"\n";
        assert_eq!(
            parse_os_release(joined).as_deref(),
            Some("Debian 12 (bookworm)")
        );

        // A VERSION that already repeats NAME is not prefixed a second time.
        let repeated = "NAME='Alpine'\nVERSION=\"Alpine Linux v3.20\"\n";
        assert_eq!(
            parse_os_release(repeated).as_deref(),
            Some("Alpine Linux v3.20")
        );

        let escaped = "PRETTY_NAME=\"My \\\"Linux\\\"\"\n";
        assert_eq!(parse_os_release(escaped).as_deref(), Some("My \"Linux\""));
        assert_eq!(parse_os_release(""), None);
    }

    #[test]
    fn meminfo_uses_available_when_present_and_free_otherwise() {
        let modern = "MemTotal:       32000000 kB\nMemFree:         1000000 kB\nMemAvailable:   20000000 kB\n";
        assert_eq!(
            parse_meminfo(modern),
            Some((12_000_000 * 1024, 32_000_000 * 1024))
        );

        let old = "MemTotal: 16000000 kB\nMemFree: 4000000 kB\n";
        assert_eq!(
            parse_meminfo(old),
            Some((12_000_000 * 1024, 16_000_000 * 1024))
        );
        assert_eq!(parse_meminfo(""), None);
    }

    #[test]
    fn uptime_reads_the_first_float_as_seconds() {
        assert_eq!(parse_uptime("90061.73 12345.00\n"), Some(90061));
        assert_eq!(parse_uptime("0.5 0.0"), Some(0));
        assert_eq!(parse_uptime(""), None);
    }

    #[test]
    fn the_live_machine_reports_every_field() {
        let info = system_info();
        assert!(!info.os.is_empty(), "{info:?}");
        assert!(!info.arch.is_empty(), "{info:?}");
        if cfg!(target_os = "linux") {
            assert!(!info.kernel.is_empty(), "{info:?}");
            assert!(info.memory_total > 0, "{info:?}");
            assert!(info.memory_used <= info.memory_total, "{info:?}");
            assert!(info.uptime > 0, "{info:?}");
        }
    }
}
