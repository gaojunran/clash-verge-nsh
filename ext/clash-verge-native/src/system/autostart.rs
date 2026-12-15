//! Login autostart (`docs/system.md`).
//!
//! On Linux a freedesktop autostart entry is the whole mechanism: GNOME, KDE and
//! Xfce all read `$XDG_CONFIG_HOME/autostart/<id>.desktop`. On macOS and Windows
//! the `auto-launch` crate (the same crate upstream's `tauri-plugin-autostart`
//! wraps) writes a LaunchAgent plist under `~/Library/LaunchAgents` or the
//! current user's `Run` registry value.

use std::path::{Path, PathBuf};

use crate::store::dirs::APP_ID;
use crate::store::{Config, apply::Snapshot, io, verge::IVerge};

/// Serializes entry writes so a double press cannot leave a half-applied pair.
static AUTOSTART_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `$XDG_CONFIG_HOME/autostart/<app>.desktop`, or `~/.config/autostart/<app>.desktop`.
pub fn desktop_path_in(
    xdg_config_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    let base = match xdg_config_home.filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => match home.filter(|value| !value.is_empty()) {
            Some(home) => PathBuf::from(home).join(".config"),
            None => return Err("neither XDG_CONFIG_HOME nor HOME is set".into()),
        },
    };
    Ok(base.join("autostart").join(format!("{APP_ID}.desktop")))
}

pub fn desktop_path() -> Result<PathBuf, String> {
    desktop_path_in(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}

/// Quotes an `Exec=` argument according to the Desktop Entry specification.
fn quote_exec(argument: &str) -> String {
    let escaped = argument.replace('%', "%%");
    if !escaped
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '$' | '`'))
    {
        return escaped;
    }
    let mut quoted = String::with_capacity(escaped.len() + 2);
    quoted.push('"');
    for c in escaped.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// The desktop entry written for `executable`.
pub fn desktop_entry(executable: &Path) -> String {
    let exec = quote_exec(&executable.to_string_lossy());
    format!(
        "[Desktop Entry]\nType=Application\nName=Clash Verge\nComment=Clash Verge\nExec={exec}\nHidden=false\nNoDisplay=false\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// Writes or removes `path`, then records `enable_auto_launch`; if the save
/// fails the entry is restored to what it was.
pub async fn set_enabled_at(
    store: &Config,
    path: &Path,
    executable: &Path,
    enabled: bool,
) -> Result<(), String> {
    let _guard = AUTOSTART_LOCK.lock().await;
    let snapshot = Snapshot::capture(path)?;

    if enabled {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        io::save_bytes(path, desktop_entry(executable).as_bytes())?;
    } else {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }

    let patch = IVerge {
        enable_auto_launch: Some(enabled),
        ..Default::default()
    };
    if let Err(error) = store.patch_verge(&patch).await {
        let _ = snapshot.restore();
        return Err(error);
    }
    Ok(())
}

/// `~/Library/LaunchAgents/<app>.plist`: where `auto-launch`'s LaunchAgent
/// mode writes the login entry on macOS.
#[cfg_attr(not(test), allow(dead_code))]
pub fn macos_launch_agent_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{APP_ID}.plist"))
}

fn escape_plist_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The LaunchAgent plist written by `auto-launch`'s LaunchAgent mode: one
/// `ProgramArguments` entry naming the app executable directly (a `.app`
/// bundle is not itself an executable), loaded at login.
#[cfg_attr(not(test), allow(dead_code))]
pub fn macos_launch_agent_plist(executable: &Path) -> String {
    let app = escape_plist_text(APP_ID);
    let program = escape_plist_text(&executable.to_string_lossy());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n  <dict>\n  \
    <key>Label</key>\n    <string>{app}</string>\n  \
    <key>AssociatedBundleIdentifiers</key>\n    <array><string>{app}</string></array>\n  \
    <key>ProgramArguments</key>\n    <array><string>{program}</string></array>\n  \
    <key>RunAtLoad</key>\n    <true/>\n  \
  </dict>\n</plist>\n"
    )
}

/// The HKCU registry key `auto-launch` writes the Windows login entry under.
#[cfg_attr(not(test), allow(dead_code))]
pub const WINDOWS_RUN_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";

/// The `Run` value name; the same app id NSH's Windows uninstaller looks for.
#[cfg_attr(not(test), allow(dead_code))]
pub fn windows_run_value_name() -> &'static str {
    APP_ID
}

/// The command stored in the Windows `Run` value: the executable path quoted,
/// with no arguments.
#[cfg_attr(not(test), allow(dead_code))]
pub fn windows_run_command(executable: &Path) -> Result<String, String> {
    let path = executable.to_string_lossy();
    if path.is_empty() || path.contains(['\0', '"']) {
        return Err(format!("invalid autostart executable path {path:?}"));
    }
    Ok(format!("\"{path}\""))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn platform_autolaunch(executable: &Path) -> Result<auto_launch::AutoLaunch, String> {
    let path = executable
        .to_str()
        .ok_or_else(|| format!("autostart path is not UTF-8: {}", executable.display()))?;
    let mut builder = auto_launch::AutoLaunchBuilder::new();
    builder.set_app_name(APP_ID).set_app_path(path);
    #[cfg(target_os = "macos")]
    {
        builder
            .set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent)
            .set_bundle_identifiers(&[APP_ID]);
    }
    #[cfg(target_os = "windows")]
    {
        builder.set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser);
    }
    builder
        .build()
        .map_err(|error| format!("autostart: {error}"))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn enable_platform(store: &Config, enabled: bool) -> Result<(), String> {
    let _guard = AUTOSTART_LOCK.lock().await;
    let executable = std::env::current_exe()
        .map_err(|error| format!("could not find this app's executable: {error}"))?;
    #[cfg(target_os = "windows")]
    windows_run_command(&executable)?;
    let auto = platform_autolaunch(&executable)?;
    let previous = auto
        .is_enabled()
        .map_err(|error| format!("autostart: {error}"))?;
    let apply = |on: bool| -> Result<(), String> {
        let result = if on { auto.enable() } else { auto.disable() };
        result.map_err(|error| format!("autostart: {error}"))
    };
    apply(enabled)?;
    let patch = IVerge {
        enable_auto_launch: Some(enabled),
        ..Default::default()
    };
    if let Err(error) = store.patch_verge(&patch).await {
        let _ = apply(previous);
        return Err(error);
    }
    Ok(())
}

pub async fn enable(store: &Config, enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let path = desktop_path()?;
        let executable = std::env::current_exe()
            .map_err(|error| format!("could not find this app's executable: {error}"))?;
        set_enabled_at(store, &path, &executable, enabled).await
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        enable_platform(store, enabled).await
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (store, enabled);
        Err("auto launch is not implemented on this platform".into())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        APP_ID, WINDOWS_RUN_KEY, desktop_entry, desktop_path_in, macos_launch_agent_path,
        macos_launch_agent_plist, set_enabled_at, windows_run_command, windows_run_value_name,
    };
    use crate::store::{Config, Paths, ensure_defaults, io, verge::IVerge};

    fn store_at(tmp: &Path) -> Config {
        let paths = Paths::at(tmp);
        ensure_defaults(&paths).expect("the first launch creates its files");
        Config::at(paths)
    }

    #[test]
    fn the_desktop_path_follows_xdg_config_home_then_home() {
        let xdg: Option<std::ffi::OsString> = Some("/tmp/xdg".into());
        let home: Option<std::ffi::OsString> = Some("/home/user".into());
        assert_eq!(
            desktop_path_in(xdg.clone(), home.clone()).unwrap(),
            Path::new(&format!("/tmp/xdg/autostart/{APP_ID}.desktop"))
        );
        assert_eq!(
            desktop_path_in(None, home.clone()).unwrap(),
            Path::new(&format!("/home/user/.config/autostart/{APP_ID}.desktop"))
        );
        assert_eq!(
            desktop_path_in(Some("".into()), home).unwrap(),
            Path::new(&format!("/home/user/.config/autostart/{APP_ID}.desktop"))
        );
        assert!(desktop_path_in(None, None).is_err());
    }

    #[test]
    fn the_desktop_entry_quotes_a_path_with_spaces() {
        let entry = desktop_entry(Path::new("/opt/Clash Verge/clash-verge-nsh"));
        assert!(entry.contains("Type=Application"), "{entry}");
        assert!(entry.contains("Name=Clash Verge"), "{entry}");
        assert!(
            entry.contains("Exec=\"/opt/Clash Verge/clash-verge-nsh\""),
            "{entry}"
        );
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"), "{entry}");
        assert!(
            desktop_entry(Path::new("/usr/bin/clash-verge"))
                .contains("Exec=/usr/bin/clash-verge\n"),
            "a path without spaces stays unquoted"
        );
    }

    #[test]
    fn macos_launch_agent_path_and_plist_match_launch_agent_semantics() {
        let home = Path::new("/Users/Clash User");
        assert_eq!(
            macos_launch_agent_path(home),
            Path::new(&format!(
                "/Users/Clash User/Library/LaunchAgents/{APP_ID}.plist"
            ))
        );
        let executable = Path::new("/Applications/Clash Verge.app/Contents/MacOS/ClashVerge");
        let plist = macos_launch_agent_plist(executable);
        assert!(plist.contains(&format!("<key>Label</key>\n    <string>{APP_ID}</string>")), "{plist}");
        assert!(
            plist.contains(&format!(
                "<key>AssociatedBundleIdentifiers</key>\n    <array><string>{APP_ID}</string></array>"
            )),
            "{plist}"
        );
        assert!(
            plist.contains(
                "<key>ProgramArguments</key>\n    <array><string>/Applications/Clash Verge.app/Contents/MacOS/ClashVerge</string></array>"
            ),
            "{plist}"
        );
        assert!(plist.contains("<key>RunAtLoad</key>\n    <true/>"), "{plist}");
        let escaped = macos_launch_agent_plist(Path::new("/Apps/A&B <Test>.app/ClashVerge"));
        assert!(escaped.contains("/Apps/A&amp;B &lt;Test&gt;.app/ClashVerge"), "{escaped}");
    }

    #[test]
    fn windows_run_command_quotes_the_executable() {
        assert_eq!(windows_run_value_name(), APP_ID);
        assert!(WINDOWS_RUN_KEY.ends_with(r"\Run"), "{WINDOWS_RUN_KEY}");
        assert_eq!(
            windows_run_command(Path::new(r"C:\Users\John Doe\Clash Verge\ClashVerge.exe"))
                .unwrap(),
            r#""C:\Users\John Doe\Clash Verge\ClashVerge.exe""#
        );
        assert!(windows_run_command(Path::new("")).is_err());
        assert!(windows_run_command(Path::new(r#"C:\bad"quote.exe"#)).is_err());
    }

    #[tokio::test]
    async fn enabling_writes_the_entry_and_verge_and_disabling_removes_it() {
        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        let config = tempfile::tempdir().expect("a temporary config directory");
        let path = config.path().join(format!("autostart/{APP_ID}.desktop"));
        let executable = Path::new("/opt/Clash Verge/clash-verge-nsh");

        set_enabled_at(&store, &path, executable, true)
            .await
            .expect("autostart turns on");
        let text = std::fs::read_to_string(&path).expect("the desktop entry exists");
        assert!(
            text.contains("Exec=\"/opt/Clash Verge/clash-verge-nsh\""),
            "{text}"
        );
        assert!(text.contains("X-GNOME-Autostart-enabled=true"), "{text}");
        let verge: IVerge = io::read_yaml(&store.paths().verge()).expect("verge.yaml parses");
        assert_eq!(verge.enable_auto_launch, Some(true));

        set_enabled_at(&store, &path, executable, false)
            .await
            .expect("autostart turns off");
        assert!(!path.exists(), "the desktop entry is removed");
        let verge: IVerge = io::read_yaml(&store.paths().verge()).expect("verge.yaml parses");
        assert_eq!(verge.enable_auto_launch, Some(false));
    }

    #[tokio::test]
    async fn the_production_switch_resolves_the_app_id_under_xdg_config_home() {
        let _env_lock = crate::env_lock();
        let config = tempfile::tempdir().expect("a temporary config directory");
        let previous = std::env::var_os("XDG_CONFIG_HOME");
        unsafe { std::env::set_var("XDG_CONFIG_HOME", config.path()) };

        let app = tempfile::tempdir().expect("a temporary app directory");
        let store = store_at(app.path());
        let result = async {
            super::enable(&store, true).await?;
            let path = config.path().join(format!("autostart/{APP_ID}.desktop"));
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let executable = std::env::current_exe().expect("the test executable");
            if !text.contains(&format!("Exec={}\n", executable.display())) {
                return Err(format!("Exec does not name the current executable: {text}"));
            }
            super::enable(&store, false).await?;
            if path.exists() {
                return Err("disabling did not remove the desktop entry".into());
            }
            Ok::<(), String>(())
        }
        .await;

        unsafe {
            match previous {
                Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
        result.expect("the production autostart switch works");
        let verge: IVerge = io::read_yaml(&store.paths().verge()).expect("verge.yaml parses");
        assert_eq!(verge.enable_auto_launch, Some(false));
    }
}
