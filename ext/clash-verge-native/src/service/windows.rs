//! Windows-only identity, token and named-pipe security helpers used by both the
//! app client and the privileged service binary.
//!
//! The owner is identified by the current user's SID; the app keeps a random
//! 32-byte token in `<app data>/.clash-verge-service-owner-token` with a
//! protected DACL (current SID, SYSTEM, Administrators). The service only trusts
//! a request whose declared SID owns the canonical app root and whose presented
//! token matches that protected file.

use std::{
    ffi::{OsStr, c_void},
    fs::{File, OpenOptions},
    io::{Read as _, Write as _},
    os::windows::{
        ffi::OsStrExt as _,
        io::{AsRawHandle as _, FromRawHandle as _},
    },
    path::{Path, PathBuf},
};

use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, INVALID_HANDLE_VALUE, LocalFree,
        ERROR_FILE_EXISTS, ERROR_INSUFFICIENT_BUFFER,
    },
    Security::{
        ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
        GetSecurityDescriptorControl, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
        GetTokenInformation, IsValidSid, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
        SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
        WinBuiltinAdministratorsSid, WinLocalSystemSid,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            ConvertStringSidToSidW,
            GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_KERNEL_OBJECT, SetSecurityInfo,
        },
    },
    System::Pipes::GetNamedPipeServerProcessId,
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateFileW, FILE_ALL_ACCESS, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FILE_TYPE_DISK, GetFileInformationByHandle, GetFileType, OPEN_EXISTING,
        READ_CONTROL, WRITE_DAC, WRITE_OWNER,
    },
    System::{
        Services::{
            CloseServiceHandle, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT,
            SERVICE_QUERY_STATUS,
        },
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

use clash_verge_service_ipc::OWNER_TOKEN_FILE_NAME;

use super::paths::SERVICE_SLUG;

const TOKEN_BYTES: usize = 32;
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

/// Removes the Win32 verbatim prefix `\\?\` so paths compare the same way as
/// the user-facing paths sent in runtime bundles.
pub fn canonical_path(path: &Path) -> Result<PathBuf, String> {
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| format!("could not canonicalize {}: {error}", path.display()))?;
    let text = canonical.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\")
        && rest.len() >= 2
        && rest.as_bytes()[1] == b':'
    {
        return Ok(PathBuf::from(rest));
    }
    Ok(canonical)
}

pub fn is_elevated() -> bool {
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
    let handle = Handle(token);
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned = 0u32;
    let ok = unsafe {
        GetTokenInformation(
            handle.0,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    ok != 0 && elevation.TokenIsElevated != 0
}

pub fn current_sid() -> Result<String, String> {
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(format!(
            "failed to open process token: {}",
            std::io::Error::last_os_error()
        ));
    }
    let token_handle = OwnedHandle(token);
    let mut required = 0u32;
    unsafe {
        GetTokenInformation(
            token_handle.0,
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut required,
        );
    }
    if required == 0 {
        return Err(format!(
            "failed to size process SID buffer: {}",
            std::io::Error::last_os_error()
        ));
    }
    let words = (required as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buffer = vec![0usize; words];
    if unsafe {
        GetTokenInformation(
            token_handle.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            required,
            &mut required,
        )
    } == 0
    {
        return Err(format!(
            "failed to read process SID: {}",
            std::io::Error::last_os_error()
        ));
    }
    let token_user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    sid_to_string(token_user.User.Sid)
}

fn sid_to_string(sid: PSID) -> Result<String, String> {
    let mut value = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid.cast(), &mut value) } == 0 || value.is_null() {
        return Err(format!(
            "failed to format process SID: {}",
            std::io::Error::last_os_error()
        ));
    }
    let value = LocalWideString(value);
    Ok(local_wide_to_string(value.0))
}

fn local_wide_to_string(value: *const u16) -> String {
    let length = (0..)
        .take_while(|index| unsafe { *value.add(*index) } != 0)
        .count();
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(value, length) })
}

/// Whether the SCM has our service registered (readable by a normal user, unlike
/// the private ProgramData state directory).
pub fn is_service_registered() -> bool {
    let manager = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return false;
    }
    let name: Vec<u16> = super::paths::WINDOWS_SERVICE_NAME
        .encode_utf16()
        .chain([0])
        .collect();
    let service = unsafe { OpenServiceW(manager, name.as_ptr(), SERVICE_QUERY_STATUS) };
    let exists = !service.is_null();
    if exists {
        unsafe { CloseServiceHandle(service) };
    }
    unsafe { CloseServiceHandle(manager) };
    exists
}

/// Appends a line to the service log under ProgramData (the Windows SCM has no
/// stdout/stderr stream for the service process).
pub fn append_service_log(message: &str) {
    let dir = Path::new(super::paths::STATE_DIR).join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("service.log"))
    {
        let _ = writeln!(file, "{message}");
    }
}

/// Ensures the canonical app data root is owned by the declared user SID (an
/// elevated process can otherwise leave a directory owned by Administrators).
pub fn ensure_app_root_owned(app_data_root: &Path, sid: &str) -> Result<(), String> {
    let declared = LocalSid::from_string(sid)?;
    let wide = wide_path(app_data_root)?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            WRITE_OWNER | READ_CONTROL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!(
            "failed to open application data root {}: {}",
            app_data_root.display(),
            std::io::Error::last_os_error()
        ));
    }
    let handle = OwnedHandle(handle);
    let security = SecurityInfo::read(handle.0, OWNER_SECURITY_INFORMATION)?;
    if !security.owner.is_null() && unsafe { EqualSid(security.owner, declared.0) } != 0 {
        return Ok(());
    }
    let status = unsafe {
        SetSecurityInfo(
            handle.0,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            declared.0,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if status != 0 {
        return Err(format!(
            "failed to take ownership of application data root {}: Windows error {status}",
            app_data_root.display()
        ));
    }
    Ok(())
}

/// Reads or creates the protected owner token file and returns its hex string.
pub fn load_or_create_token(app_data_root: &Path, sid: &str) -> Result<String, String> {
    ensure_app_root_owned(app_data_root, sid)?;
    let token_path = app_data_root.join(OWNER_TOKEN_FILE_NAME);
    let descriptor = LocalSecurityDescriptor::from_sid(sid)?;
    let attributes = descriptor.security_attributes();
    let wide = wide_path(&token_path)?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE | READ_CONTROL | WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_HIDDEN | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle != INVALID_HANDLE_VALUE {
        let mut file = unsafe { File::from_raw_handle(handle) };
        let mut token = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut token).map_err(|error| format!("failed to generate owner token: {error}"))?;
        file.write_all(&token)
            .map_err(|error| format!("failed to write owner token: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("failed to flush owner token: {error}"))?;
        return Ok(encode_token(&token));
    }
    if unsafe { GetLastError() } != ERROR_FILE_EXISTS {
        return Err(format!(
            "failed to create owner token {}: {}",
            token_path.display(),
            std::io::Error::last_os_error()
        ));
    }

    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | READ_CONTROL | WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!(
            "failed to open owner token {}: {}",
            token_path.display(),
            std::io::Error::last_os_error()
        ));
    }
    let mut file = unsafe { File::from_raw_handle(handle) };
    audit_token_file(&file, sid)?;
    descriptor.apply_dacl(file.as_raw_handle())?;
    let mut token = [0u8; TOKEN_BYTES];
    file.read_exact(&mut token)
        .map_err(|error| format!("failed to read owner token: {error}"))?;
    Ok(encode_token(&token))
}

pub fn validate_app_root(app_data_dir: &str, sid: &str) -> Result<PathBuf, String> {
    let root = canonical_path(Path::new(app_data_dir))?;
    let metadata = std::fs::symlink_metadata(&root)
        .map_err(|_| "application data root is unavailable".to_owned())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("application data root is not an ordinary directory".to_owned());
    }
    let wide = wide_path(&root)?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            READ_CONTROL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err("application data root could not be opened".to_owned());
    }
    let handle = OwnedHandle(handle);
    let declared = LocalSid::from_string(sid)?;
    let security = SecurityInfo::read(handle.0, OWNER_SECURITY_INFORMATION)?;
    if security.owner.is_null() || unsafe { EqualSid(security.owner, declared.0) } == 0 {
        return Err("application data root is owned by another account".to_owned());
    }
    Ok(root)
}

pub fn validate_owner_token(root: &Path, sid: &str, supplied: Option<&str>) -> Result<(), String> {
    let supplied = supplied.ok_or_else(|| "owner token is missing".to_owned())?;
    let expected = decode_token(supplied).ok_or_else(|| "owner token is malformed".to_owned())?;
    let token_path = root.join(OWNER_TOKEN_FILE_NAME);
    let wide = wide_path(&token_path)?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | READ_CONTROL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err("owner token file could not be opened".to_owned());
    }
    let mut file = unsafe { File::from_raw_handle(handle) };
    audit_token_file(&file, sid)?;
    let mut stored = [0u8; TOKEN_BYTES];
    file.read_exact(&mut stored)
        .map_err(|_| "owner token file could not be read".to_owned())?;
    if !constant_time_eq(&stored, &expected) {
        return Err("owner token does not match".to_owned());
    }
    Ok(())
}

fn audit_token_file(file: &File, sid: &str) -> Result<(), String> {
    let declared = LocalSid::from_string(sid)?;
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
        || unsafe { GetFileType(handle) } != FILE_TYPE_DISK
        || info.nFileSizeHigh != 0
        || info.nFileSizeLow != TOKEN_BYTES as u32
    {
        return Err("owner token file has an invalid type or size".to_owned());
    }
    let security =
        SecurityInfo::read(handle, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION)?;
    if security.owner.is_null() || unsafe { EqualSid(security.owner, declared.0) } == 0 {
        return Err("owner token file has an unexpected owner".to_owned());
    }
    if security.dacl.is_null() {
        return Err("owner token file has no restrictive DACL".to_owned());
    }
    let mut control = 0u16;
    let mut revision = 0u32;
    if unsafe { GetSecurityDescriptorControl(security.descriptor.0, &mut control, &mut revision) } == 0
        || control & SE_DACL_PROTECTED == 0
    {
        return Err("owner token DACL is not protected".to_owned());
    }
    let mut owner_ace = false;
    let mut system_ace = false;
    let mut administrators_ace = false;
    for index in 0..unsafe { (*security.dacl).AceCount } as u32 {
        let mut ace = std::ptr::null_mut();
        if unsafe { GetAce(security.dacl, index, &mut ace) } == 0 || ace.is_null() {
            return Err("owner token DACL could not be inspected".to_owned());
        }
        let header = unsafe { &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE
            || usize::from(header.AceSize) < std::mem::size_of::<ACCESS_ALLOWED_ACE>()
        {
            return Err("owner token DACL contains an unexpected ACE".to_owned());
        }
        let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
        if allowed.Mask & FILE_ALL_ACCESS != FILE_ALL_ACCESS {
            return Err("owner token DACL contains a partial ACE".to_owned());
        }
        let ace_sid = std::ptr::addr_of!(allowed.SidStart).cast_mut().cast::<c_void>();
        if unsafe { IsValidSid(ace_sid) } == 0 {
            return Err("owner token DACL contains an invalid SID".to_owned());
        }
        if unsafe { EqualSid(ace_sid, declared.0) } != 0 {
            owner_ace = true;
        } else if unsafe { IsWellKnownSid(ace_sid, WinLocalSystemSid) } != 0 {
            system_ace = true;
        } else if unsafe { IsWellKnownSid(ace_sid, WinBuiltinAdministratorsSid) } != 0 {
            administrators_ace = true;
        } else {
            return Err("owner token DACL grants access to another SID".to_owned());
        }
    }
    if !owner_ace || !system_ace || !administrators_ace {
        return Err("owner token DACL is missing a required principal".to_owned());
    }
    Ok(())
}

/// Opens a runtime asset after validation, refusing reparse points and checking
/// the caller SID controls the file (owner or full-control ACE).
pub fn open_asset_file(path: &Path, sid: &str) -> Result<File, String> {
    let wide = wide_path(path)?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | READ_CONTROL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!(
            "failed to open runtime asset: {}",
            std::io::Error::last_os_error()
        ));
    }
    let file = unsafe { File::from_raw_handle(handle) };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
        || unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK
    {
        return Err("opened runtime asset is not an ordinary file".to_owned());
    }
    let declared = LocalSid::from_string(sid)?;
    let security = SecurityInfo::read(
        file.as_raw_handle(),
        OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
    )?;
    if !security.owner.is_null() && unsafe { EqualSid(security.owner, declared.0) } != 0 {
        return Ok(file);
    }
    if security.dacl.is_null() {
        return Err("runtime asset is not controlled by the authenticated SID".to_owned());
    }
    for index in 0..unsafe { (*security.dacl).AceCount } as u32 {
        let mut ace = std::ptr::null_mut();
        if unsafe { GetAce(security.dacl, index, &mut ace) } == 0 || ace.is_null() {
            continue;
        }
        let header = unsafe { &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE {
            continue;
        }
        let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
        let ace_sid = std::ptr::addr_of!(allowed.SidStart).cast_mut().cast::<c_void>();
        if allowed.Mask & FILE_ALL_ACCESS == FILE_ALL_ACCESS
            && unsafe { EqualSid(ace_sid, declared.0) } != 0
        {
            return Ok(file);
        }
    }
    Err("runtime asset is not controlled by the authenticated SID".to_owned())
}

/// SDDL for the core's per-owner named pipe: owner SID, SYSTEM and Administrators.
pub fn owner_pipe_sddl(sid: &str) -> String {
    format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;BA)")
}

/// SDDL for the service IPC pipe: authenticated users can connect, but every
/// owner operation still requires SID + token authentication.
/// 0x0012019b = FILE_GENERIC_READ | FILE_GENERIC_WRITE | WRITE_DAC? Kept equal to
/// upstream's control-pipe mask: connect/read/write/read attributes.
pub const CONTROL_PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x0012019b;;;AU)";

/// SDDL used for the private ProgramData state directory.
pub const SERVICE_DIR_SDDL: &str = "O:SYD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Waits for the core's named pipe and restricts its DACL to the owner SID.
pub async fn secure_core_pipe(pipe_path: &Path, sid: &str, expected_pid: u32) -> Result<(), String> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    let mut pipe: Vec<u16> = pipe_path.as_os_str().encode_wide().collect();
    pipe.push(0);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    let raw = loop {
        let handle = unsafe {
            CreateFileW(
                pipe.as_ptr(),
                READ_CONTROL | WRITE_DAC,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            break handle;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "core IPC pipe {} did not become ready: {}",
                pipe_path.display(),
                std::io::Error::last_os_error()
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    };
    let handle = OwnedHandle(raw);
    let mut server_pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(handle.0, &mut server_pid) } == 0 {
        return Err(format!(
            "failed to identify the core IPC pipe server: {}",
            std::io::Error::last_os_error()
        ));
    }
    if server_pid != expected_pid {
        return Err(format!(
            "core IPC pipe server PID {server_pid} did not match spawned core PID {expected_pid}"
        ));
    }
    let sddl = owner_pipe_sddl(sid);
    let descriptor = LocalSecurityDescriptor::from_sddl(&sddl)?;
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl = std::ptr::null_mut();
    if unsafe { GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted) } == 0
        || present == 0
        || dacl.is_null()
    {
        return Err("failed to read owner core IPC DACL".to_owned());
    }
    let status = unsafe {
        SetSecurityInfo(
            handle.0,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if status != 0 {
        return Err(format!("failed to secure core IPC pipe: Windows error {status}"));
    }
    Ok(())
}

/// Applies a protected DACL/owner SDDL to an existing path (directory or file).
pub fn apply_path_sddl(path: &Path, sddl: &str) -> Result<(), String> {
    let descriptor = LocalSecurityDescriptor::from_sddl(sddl)?;
    let wide = wide_path(path)?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            READ_CONTROL | WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!(
            "failed to open {} to apply its security descriptor: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    let handle = OwnedHandle(handle);
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl = std::ptr::null_mut();
    if unsafe { GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted) } == 0
        || present == 0
        || dacl.is_null()
    {
        return Err("failed to read the requested DACL".to_owned());
    }
    let status = unsafe {
        SetSecurityInfo(
            handle.0,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        )
    };
    if status != 0 {
        return Err(format!("failed to set the DACL: Windows error {status}"));
    }
    Ok(())
}

/// Creates a directory and marks it private to SYSTEM and Administrators.
pub fn ensure_private_directory(path: &Path) -> Result<(), String> {
    if let Err(error) = std::fs::create_dir_all(path)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("failed to create {}: {error}", path.display()));
    }
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("{} is not a real directory", path.display()));
    }
    apply_path_sddl(path, SERVICE_DIR_SDDL)
}

pub fn wide_path(path: &Path) -> Result<Vec<u16>, String> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err("path contains NUL".to_owned());
    }
    wide.push(0);
    Ok(wide)
}

fn encode_token(token: &[u8; TOKEN_BYTES]) -> String {
    let mut encoded = String::with_capacity(TOKEN_BYTES * 2);
    for byte in token {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

fn decode_token(value: &str) -> Option<[u8; TOKEN_BYTES]> {
    if value.len() != TOKEN_BYTES * 2 {
        return None;
    }
    let mut token = [0u8; TOKEN_BYTES];
    for (index, output) in token.iter_mut().enumerate() {
        let offset = index * 2;
        let high = decode_nibble(*value.as_bytes().get(offset)?)?;
        let low = decode_nibble(*value.as_bytes().get(offset + 1)?)?;
        *output = high << 4 | low;
    }
    Some(token)
}

fn decode_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn constant_time_eq(left: &[u8; TOKEN_BYTES], right: &[u8; TOKEN_BYTES]) -> bool {
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (left, right)| difference | (left ^ right))
        == 0
}

struct OwnedHandle(*mut c_void);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct LocalWideString(*mut u16);

impl Drop for LocalWideString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0.cast()) };
        }
    }
}

struct LocalSid(*mut c_void);

impl LocalSid {
    fn from_string(value: &str) -> Result<Self, String> {
        let mut wide: Vec<u16> = value.encode_utf16().collect();
        wide.push(0);
        let mut sid = std::ptr::null_mut();
        if unsafe { ConvertStringSidToSidW(wide.as_ptr(), &mut sid) } == 0
            || unsafe { IsValidSid(sid) } == 0
        {
            return Err("declared Windows SID is invalid".to_owned());
        }
        Ok(Self(sid))
    }
}

impl Drop for LocalSid {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

struct SecurityInfo {
    owner: PSID,
    dacl: *mut ACL,
    descriptor: LocalSecurityDescriptor,
}

impl SecurityInfo {
    fn read(handle: *mut c_void, information: u32) -> Result<Self, String> {
        let mut owner = std::ptr::null_mut();
        let mut dacl = std::ptr::null_mut();
        let mut descriptor = std::ptr::null_mut();
        let status = unsafe {
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                information,
                &mut owner,
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 || descriptor.is_null() {
            return Err("security descriptor could not be inspected".to_owned());
        }
        Ok(Self {
            owner,
            dacl,
            descriptor: LocalSecurityDescriptor(descriptor),
        })
    }
}

struct LocalSecurityDescriptor(PSECURITY_DESCRIPTOR);

impl LocalSecurityDescriptor {
    fn from_sid(sid: &str) -> Result<Self, String> {
        let sddl = format!("O:{sid}D:P(A;;FA;;;{sid})(A;;FA;;;SY)(A;;FA;;;BA)");
        Self::from_sddl(&sddl)
    }

    fn from_sddl(sddl: &str) -> Result<Self, String> {
        let mut wide: Vec<u16> = sddl.encode_utf16().collect();
        wide.push(0);
        let mut descriptor = std::ptr::null_mut();
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        } == 0
            || descriptor.is_null()
        {
            return Err(format!(
                "failed to build security descriptor: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(descriptor))
    }

    fn security_attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }

    fn apply_dacl(&self, handle: *mut c_void) -> Result<(), String> {
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl = std::ptr::null_mut();
        if unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut dacl, &mut defaulted) } == 0
            || present == 0
            || dacl.is_null()
        {
            return Err("failed to read token descriptor DACL".to_owned());
        }
        let status = unsafe {
            SetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        };
        if status != 0 {
            return Err(format!("failed to restrict file DACL: Windows error {status}"));
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn owner(&self) -> Result<PSID, String> {
        let mut owner = std::ptr::null_mut();
        let mut defaulted = 0;
        if unsafe { GetSecurityDescriptorOwner(self.0, &mut owner, &mut defaulted) } == 0 || owner.is_null() {
            return Err("failed to read descriptor owner".to_owned());
        }
        Ok(owner)
    }
}

impl Drop for LocalSecurityDescriptor {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

// Keep the unused imports used by helper paths in different cfg combinations.
#[allow(dead_code)]
fn _assert_helpers(_: Option<&OsStr>, _: Option<&mut OpenOptions>) {
    let _ = SERVICE_SLUG;
    let _ = ERROR_INSUFFICIENT_BUFFER;
}
