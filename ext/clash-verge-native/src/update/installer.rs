//! Replacing the installed app with a verified update (`docs/p5-packaging.md`
//! §3.4): directory installs swap the unpacked app directory, AppImages replace
//! the file `$APPIMAGE` names, and .deb packages go through `pkexec`/`sudo
//! dpkg -i`. The UI never collects a password.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use flate2::read::GzDecoder;

/// How this copy of the app was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InstallKind {
    Directory,
    AppImage,
    Deb,
}

impl InstallKind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            InstallKind::Directory => "directory",
            InstallKind::AppImage => "appimage",
            InstallKind::Deb => "deb",
        }
    }
}

/// The running app on disk, and how its update must be installed.
#[derive(Debug, Clone)]
pub(super) struct InstallTarget {
    pub(super) kind: InstallKind,
    pub(super) app_id: String,
    pub(super) executable: PathBuf,
    pub(super) root: PathBuf,
    pub(super) appimage: Option<PathBuf>,
}

/// What the restart action has to launch after the files were replaced.
#[derive(Debug, Clone)]
pub(super) enum RestartPlan {
    /// The same executable path (directory install or .deb) starts the new
    /// version; `nsh_core::restart::remember_program` took it before the swap.
    Standard,
    /// The replaced AppImage itself, started once this process exits.
    AppImage(PathBuf),
}

/// Detects the running installation from the process environment.
pub(super) fn detect_target(expected_id: &str) -> Result<InstallTarget, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("update install: cannot locate the running app: {error}"))?;
    let appimage = std::env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    detect_target_from(&executable, appimage.as_deref(), expected_id)
}

pub(super) fn detect_target_from(
    executable: &Path,
    appimage: Option<&Path>,
    expected_id: &str,
) -> Result<InstallTarget, String> {
    if !cfg!(target_os = "linux") {
        return Err(
            "update install: in-place replacement is only implemented for Linux builds; download the new package from the release page"
                .into(),
        );
    }
    let executable = strip_deleted(executable);
    if let Some(path) = appimage.filter(|path| !path.as_os_str().is_empty()) {
        if !path.is_file() {
            return Err(format!(
                "APPIMAGE points to {}, which is not a file; update manually from the release page",
                path.display()
            ));
        }
        return Ok(InstallTarget {
            kind: InstallKind::AppImage,
            app_id: expected_id.to_owned(),
            executable,
            root: path
                .parent()
                .unwrap_or_else(|| Path::new("/"))
                .to_path_buf(),
            appimage: Some(path.to_path_buf()),
        });
    }
    let deb_root = PathBuf::from("/usr/lib").join(expected_id);
    if executable.starts_with(&deb_root) {
        return Ok(InstallTarget {
            kind: InstallKind::Deb,
            app_id: expected_id.to_owned(),
            executable,
            root: PathBuf::from("/"),
            appimage: None,
        });
    }
    let root = executable
        .parent()
        .ok_or_else(|| "update install: the app has no directory".to_owned())?
        .to_path_buf();
    ensure_packaged(&root, expected_id)?;
    Ok(InstallTarget {
        kind: InstallKind::Directory,
        app_id: expected_id.to_owned(),
        executable,
        root,
        appimage: None,
    })
}

/// The uninstalled development host has no `nsh/app.json` of this app id and
/// must not be replaced by a release archive.
fn ensure_packaged(root: &Path, expected_id: &str) -> Result<(), String> {
    let text = fs::read_to_string(root.join("nsh/app.json"))
        .map_err(|_| "update install: this build is not an installed copy of the app".to_owned())?;
    let info: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("update install: invalid nsh/app.json: {error}"))?;
    let id = info
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    if id != expected_id {
        return Err(format!(
            "update install: nsh/app.json belongs to {id:?}, expected {expected_id:?}"
        ));
    }
    Ok(())
}

/// Replaces the installed app with the verified download, returning how to
/// restart it. Blocking: callers run this off the UI thread.
pub(super) fn install_downloaded(
    target: &InstallTarget,
    downloaded: &Path,
) -> Result<RestartPlan, String> {
    match target.kind {
        InstallKind::Directory => {
            nsh_core::restart::remember_program();
            install_directory(target, downloaded)?;
            Ok(RestartPlan::Standard)
        }
        InstallKind::AppImage => {
            let path = target
                .appimage
                .clone()
                .ok_or_else(|| "update install: no AppImage path was detected".to_owned())?;
            install_appimage(&path, downloaded)?;
            Ok(RestartPlan::AppImage(path))
        }
        InstallKind::Deb => {
            nsh_core::restart::remember_program();
            install_deb(downloaded)?;
            Ok(RestartPlan::Standard)
        }
    }
}

/// Unpacks the tar.gz next to the installed directory, checks the new app and
/// swaps the two directories by rename (undoing the first rename on failure).
fn install_directory(target: &InstallTarget, archive: &Path) -> Result<(), String> {
    let root = &target.root;
    ensure_packaged(root, &target.app_id)?;
    let executable_rel = target.executable.strip_prefix(root).map_err(|_| {
        format!(
            "update install: executable {} is not inside {}",
            target.executable.display(),
            root.display()
        )
    })?;
    let parent = root
        .parent()
        .ok_or_else(|| "update install: the app directory has no parent".to_owned())?;
    let staging = unique_dir(parent, ".nsh-update-staged-")?;

    let result = (|| {
        unpack_tar_gz(archive, &staging)?;
        let new_app = single_directory(&staging)?;
        ensure_packaged(&new_app, &target.app_id)?;
        let new_executable = new_app.join(executable_rel);
        if !new_executable.is_file() {
            return Err(format!(
                "update install: the archive has no executable at {}",
                executable_rel.display()
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&new_executable)
                .map_err(|error| format!("{}: {error}", new_executable.display()))?
                .permissions()
                .mode();
            if mode & 0o111 == 0 {
                return Err("update install: the new app is not executable".into());
            }
        }
        swap_directory(root, &new_app)?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&staging);
    if result.is_ok() {
        log::info!(
            "update: replaced app directory {} with the downloaded archive",
            root.display()
        );
    }
    result
}

fn unpack_tar_gz(archive: &Path, into: &Path) -> Result<(), String> {
    let file =
        fs::File::open(archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    let mut tar = tar::Archive::new(GzDecoder::new(file));
    tar.set_preserve_permissions(true);
    let mut directories = Vec::new();
    for entry in tar
        .entries()
        .map_err(|error| format!("{}: {error}", archive.display()))?
    {
        let mut entry = entry.map_err(|error| format!("{}: {error}", archive.display()))?;
        let path = entry
            .path()
            .map_err(|error| format!("{}: {error}", archive.display()))?
            .into_owned();
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("._"))
        {
            continue;
        }
        if entry.header().entry_type().is_dir() {
            directories.push(entry);
        } else {
            entry
                .unpack_in(into)
                .map_err(|error| format!("{}: {error}", archive.display()))?;
        }
    }
    directories.sort_by(|a, b| b.path_bytes().cmp(&a.path_bytes()));
    for mut directory in directories {
        directory
            .unpack_in(into)
            .map_err(|error| format!("{}: {error}", archive.display()))?;
    }
    log::info!("update: unpacked {}", archive.display());
    Ok(())
}

fn single_directory(dir: &Path) -> Result<PathBuf, String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|error| format!("{}: {error}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    match (entries.pop(), entries.is_empty()) {
        (Some(entry), true) if entry.path().is_dir() => Ok(entry.path()),
        _ => Err("update install: the archive must hold one directory, the app".into()),
    }
}

fn swap_directory(root: &Path, new_app: &Path) -> Result<(), String> {
    let name = root
        .file_name()
        .ok_or_else(|| "update install: the app has no directory name".to_owned())?;
    let old = root.with_file_name(format!(
        ".nsh-update-old-{}-{}",
        std::process::id(),
        name.to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&old);
    fs::rename(root, &old)
        .map_err(|error| format!("update install: cannot move {}: {error}", root.display()))?;
    if let Err(error) = fs::rename(new_app, root) {
        let _ = fs::rename(&old, root);
        return Err(format!(
            "update install: cannot move the new app into {}: {error}",
            root.display()
        ));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

/// Replaces the AppImage file atomically from a temporary file in the same
/// directory; fails with a manual-replacement hint when that directory is not
/// writable.
fn install_appimage(target: &Path, downloaded: &Path) -> Result<(), String> {
    let parent = target.parent().unwrap_or_else(|| Path::new("/"));
    let staged = parent.join(format!(
        ".{}.update-{}.part",
        target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "app.AppImage".into()),
        std::process::id()
    ));
    let _ = fs::remove_file(&staged);
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)
        .map_err(|error| {
            format!(
                "update install: cannot write to {} ({error}); download the new AppImage from the release page and replace it manually",
                parent.display()
            )
        })?;
    let result = (|| {
        let mut input = fs::File::open(downloaded)
            .map_err(|error| format!("{}: {error}", downloaded.display()))?;
        io::copy(&mut input, &mut output)
            .map_err(|error| format!("{}: {error}", staged.display()))?;
        output
            .sync_all()
            .map_err(|error| format!("{}: {error}", staged.display()))?;
        drop(output);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
                .map_err(|error| format!("{}: {error}", staged.display()))?;
        }
        fs::rename(&staged, target).map_err(|error| {
            format!(
                "update install: cannot replace {} ({error}); replace it manually from the release page",
                target.display()
            )
        })?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    if result.is_ok() {
        log::info!("update: replaced AppImage {}", target.display());
    }
    result
}

/// Installs the downloaded .deb through `pkexec` with a `sudo -n` fallback.
/// The UI never prompts for or collects a password.
fn install_deb(downloaded: &Path) -> Result<(), String> {
    let path = fs::canonicalize(downloaded).unwrap_or_else(|_| downloaded.to_path_buf());
    let args = vec![OsString::from("-i"), path.as_os_str().to_os_string()];
    let euid = {
        #[cfg(unix)]
        unsafe {
            libc::geteuid()
        }
        #[cfg(not(unix))]
        {
            0
        }
    };
    let result = install_deb_with(euid, &args, |program, args| run_elevated(program, args));
    match &result {
        Ok(()) => log::info!("update: installed deb package {}", path.display()),
        Err(error) => log::warn!("update: deb installation failed: {error}"),
    }
    result
}

fn install_deb_with(
    euid: u32,
    args: &[OsString],
    mut runner: impl FnMut(&str, &[OsString]) -> Result<(), String>,
) -> Result<(), String> {
    if euid == 0 {
        return runner("dpkg", args);
    }
    let pkexec = match runner("pkexec", &prepend("dpkg", args)) {
        Ok(()) => return Ok(()),
        Err(error) => error,
    };
    match runner("sudo", &prepend("-n", &prepend("dpkg", args))) {
        Ok(()) => Ok(()),
        Err(sudo) => Err(format!(
            "update install: installing the deb package needs administrator approval (pkexec: {pkexec}; sudo: {sudo}); run `sudo dpkg -i {}` in a terminal or install it from the release page",
            args.get(1)
                .map(|arg| arg.to_string_lossy().into_owned())
                .unwrap_or_default()
        )),
    }
}

fn prepend(prefix: &str, args: &[OsString]) -> Vec<OsString> {
    std::iter::once(OsString::from(prefix))
        .chain(args.iter().cloned())
        .collect()
}

fn run_elevated(program: &str, args: &[OsString]) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    if program == "pkexec" {
        #[cfg(unix)]
        unsafe {
            use std::os::unix::process::CommandExt as _;
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    let output = command
        .output()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reason = stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("elevation was not granted");
    Err(format!("{program} failed ({reason})"))
}

/// Starts `path` after the current process exits; used for AppImage restarts
/// because the running executable lives in the old mount that goes away with
/// this process.
pub(super) fn spawn_relaunch(path: &Path) -> Result<(), String> {
    let pid = std::process::id().to_string();
    let script = "i=0; while kill -0 \"$0\" 2>/dev/null && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done; exec \"$@\"";
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(script)
        .arg(pid)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    command
        .spawn()
        .map(drop)
        .map_err(|error| format!("update: cannot restart {}: {error}", path.display()))
}

fn unique_dir(parent: &Path, prefix: &str) -> Result<PathBuf, String> {
    for seq in 0..100u64 {
        let path = parent.join(format!("{prefix}{}-{seq}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    Err("update install: no free staging directory".into())
}

fn strip_deleted(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_suffix(" (deleted)") {
        Some(path) => PathBuf::from(path),
        None => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(root: &Path) -> InstallTarget {
        InstallTarget {
            kind: InstallKind::Directory,
            app_id: "io.github.clash-verge-rev.clash-verge-nsh".into(),
            executable: root.join("ClashVerge"),
            root: root.to_path_buf(),
            appimage: None,
        }
    }

    fn make_app(root: &Path, version: &str) {
        fs::create_dir_all(root.join("nsh")).expect("app dir");
        fs::write(
            root.join("ClashVerge"),
            format!("#!/bin/sh\necho {version}\n"),
        )
        .expect("exe");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(root.join("ClashVerge"), fs::Permissions::from_mode(0o755))
                .expect("mode");
        }
        fs::write(
            root.join("nsh/app.json"),
            format!(
                r#"{{"id":"io.github.clash-verge-rev.clash-verge-nsh","version":"{version}"}}"#
            ),
        )
        .expect("app.json");
    }

    fn make_archive(parent: &Path, name: &str, root_name: &str, version: &str) -> PathBuf {
        use flate2::{Compression, write::GzEncoder};
        let archive = parent.join(name);
        let encoder = GzEncoder::new(
            fs::File::create(&archive).expect("archive"),
            Compression::default(),
        );
        let mut builder = tar::Builder::new(encoder);
        let base = parent.join(format!("src-{version}"));
        let app = base.join(root_name);
        make_app(&app, version);
        fs::write(app.join("new.txt"), version).expect("new file");
        builder
            .append_dir_all(root_name, &app)
            .expect("append archive");
        builder
            .into_inner()
            .expect("tar builder")
            .finish()
            .expect("gzip");
        archive
    }

    #[test]
    fn directory_replacement_swaps_files_and_removes_leftovers() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("Clash Verge");
        make_app(&root, "0.1.0");
        fs::write(root.join("old.txt"), "old").expect("old");
        let archive = make_archive(temp.path(), "new.tar.gz", "Clash Verge", "0.2.0");

        let plan = install_downloaded(&target(&root), &archive).expect("install");
        assert!(matches!(plan, RestartPlan::Standard));
        let exe = fs::read_to_string(root.join("ClashVerge")).expect("new exe");
        assert!(exe.contains("0.2.0"), "{exe}");
        assert_eq!(
            fs::read_to_string(root.join("new.txt")).expect("new file"),
            "0.2.0"
        );
        assert!(!root.join("old.txt").exists());
        assert!(
            fs::read_dir(temp.path())
                .expect("parent")
                .filter_map(Result::ok)
                .all(|entry| !entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".nsh-update-"))
        );
    }

    #[test]
    fn a_bad_archive_leaves_the_installed_app_untouched() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("Clash Verge");
        make_app(&root, "0.1.0");
        let wrong_id = temp.path().join("wrong");
        fs::create_dir_all(wrong_id.join("nsh")).expect("dir");
        fs::write(wrong_id.join("ClashVerge"), "#!/bin/sh\n").expect("exe");
        fs::write(wrong_id.join("nsh/app.json"), r#"{"id":"another.app"}"#).expect("json");
        let archive = temp.path().join("bad.tar.gz");
        {
            use flate2::{Compression, write::GzEncoder};
            let encoder = GzEncoder::new(
                fs::File::create(&archive).expect("archive"),
                Compression::default(),
            );
            let mut builder = tar::Builder::new(encoder);
            builder
                .append_dir_all("Clash Verge", &wrong_id)
                .expect("append");
            builder.into_inner().expect("tar").finish().expect("gzip");
        }
        let error = install_downloaded(&target(&root), &archive).expect_err("refused");
        assert!(error.contains("expected"), "{error}");
        assert!(
            fs::read_to_string(root.join("ClashVerge"))
                .expect("old exe")
                .contains("0.1.0")
        );
    }

    #[test]
    fn appimage_replacement_is_atomic_and_keeps_executable_mode() {
        let temp = tempfile::tempdir().expect("tempdir");
        let target_path = temp.path().join("Clash Verge-x86_64.AppImage");
        fs::write(&target_path, b"old appimage").expect("old");
        let downloaded = temp.path().join("downloaded.AppImage");
        fs::write(&downloaded, b"new appimage").expect("new");
        install_appimage(&target_path, &downloaded).expect("replace");
        assert_eq!(fs::read(&target_path).expect("read"), b"new appimage");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&target_path)
                .expect("meta")
                .permissions()
                .mode();
            assert_ne!(mode & 0o111, 0);
        }
        assert!(
            fs::read_dir(temp.path())
                .expect("dir")
                .filter_map(Result::ok)
                .all(|entry| entry.file_name()
                    == std::ffi::OsStr::new("Clash Verge-x86_64.AppImage")
                    || entry.file_name() == std::ffi::OsStr::new("downloaded.AppImage"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn appimage_into_a_readonly_directory_asks_for_manual_replacement() {
        use std::os::unix::fs::PermissionsExt as _;
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path().join("readonly");
        fs::create_dir(&directory).expect("dir");
        let target_path = directory.join("Clash Verge-x86_64.AppImage");
        fs::write(&target_path, b"old").expect("old");
        let downloaded = temp.path().join("downloaded.AppImage");
        fs::write(&downloaded, b"new").expect("new");
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).expect("readonly");
        let result = install_appimage(&target_path, &downloaded);
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).expect("restore");
        let error = result.expect_err("readonly fails");
        assert!(error.contains("manually"), "{error}");
        assert_eq!(fs::read(&target_path).expect("old"), b"old");
    }

    #[test]
    fn deb_installation_tries_pkexec_then_sudo_without_a_password_prompt() {
        let args = vec![OsString::from("-i"), OsString::from("/tmp/update.deb")];
        let mut calls = Vec::new();
        let result = install_deb_with(1000, &args, |program, args| {
            calls.push((program.to_owned(), args.to_vec()));
            if program == "pkexec" {
                Err("no agent".into())
            } else {
                Ok(())
            }
        });
        assert!(result.is_ok());
        assert_eq!(
            calls,
            vec![
                (
                    "pkexec".to_owned(),
                    vec![
                        OsString::from("dpkg"),
                        OsString::from("-i"),
                        OsString::from("/tmp/update.deb")
                    ]
                ),
                (
                    "sudo".to_owned(),
                    vec![
                        OsString::from("-n"),
                        OsString::from("dpkg"),
                        OsString::from("-i"),
                        OsString::from("/tmp/update.deb")
                    ]
                ),
            ]
        );
    }

    #[test]
    fn deb_installation_failure_names_the_manual_command() {
        let args = vec![OsString::from("-i"), OsString::from("/tmp/update.deb")];
        let error =
            install_deb_with(1000, &args, |_, _| Err("denied".into())).expect_err("both fail");
        assert!(error.contains("pkexec"), "{error}");
        assert!(error.contains("sudo"), "{error}");
        assert!(error.contains("sudo dpkg -i /tmp/update.deb"), "{error}");
    }

    #[test]
    fn detection_recognises_packaged_directory_appimage_and_deb() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("Clash Verge");
        make_app(&root, "0.1.0");
        let id = "io.github.clash-verge-rev.clash-verge-nsh";
        let found = detect_target_from(&root.join("ClashVerge"), None, id).expect("directory");
        assert_eq!(found.kind, InstallKind::Directory);
        assert_eq!(found.root, root);

        let appimage = temp.path().join("Clash Verge-x86_64.AppImage");
        fs::write(&appimage, b"appimage").expect("appimage");
        let found =
            detect_target_from(&root.join("ClashVerge"), Some(&appimage), id).expect("appimage");
        assert_eq!(found.kind, InstallKind::AppImage);
        assert_eq!(found.appimage.as_deref(), Some(appimage.as_path()));

        let found = detect_target_from(
            Path::new("/usr/lib/io.github.clash-verge-rev.clash-verge-nsh/ClashVerge"),
            None,
            id,
        )
        .expect("deb");
        assert_eq!(found.kind, InstallKind::Deb);
        assert!(found.root == Path::new("/"));

        assert!(detect_target_from(&root.join("missing-dir/ClashVerge"), None, id).is_err());
    }
}
