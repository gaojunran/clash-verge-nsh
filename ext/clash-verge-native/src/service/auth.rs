//! Authentication rules ported from upstream `clash_verge_service_ipc` 2.8.2
//! (`src/core/auth.rs`): kernel peer credentials must match the declared owner
//! identity, `app_data_dir` must be a canonical directory owned by that uid, and
//! session tokens are 64 lowercase hex characters whose SHA-256 is compared in
//! constant time.

use std::path::PathBuf;

use clash_verge_service_ipc::{OwnerCredentials, OwnerIdentity, SESSION_TOKEN_HEX_LEN, ServiceErrorCode};
use kode_bridge::RequestContext;
use sha2::{Digest as _, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceError {
    pub code: ServiceErrorCode,
    pub message: String,
}

impl ServiceError {
    pub fn new(code: ServiceErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(ServiceErrorCode::UnauthorizedOwner, message)
    }

    pub fn not_active() -> Self {
        Self::new(
            ServiceErrorCode::NotActive,
            "owner is authenticated but is not active",
        )
    }

    pub fn invalid_asset(message: impl Into<String>) -> Self {
        Self::new(ServiceErrorCode::InvalidRuntimeAsset, message)
    }

    pub fn invalid_location(message: impl Into<String>) -> Self {
        Self::new(ServiceErrorCode::InvalidInstallLocation, message)
    }

    pub fn owner_switch_failed(message: impl Into<String>) -> Self {
        Self::new(ServiceErrorCode::OwnerSwitchFailed, message)
    }

    pub fn protocol_mismatch() -> Self {
        Self::new(
            ServiceErrorCode::ProtocolMismatch,
            "service protocol version does not match",
        )
    }

    pub fn stale_owner_session() -> Self {
        Self::new(
            ServiceErrorCode::StaleOwnerSession,
            "owner session is stale or invalid",
        )
    }

    pub fn invalid_proxy_config(message: impl Into<String>) -> Self {
        Self::new(ServiceErrorCode::InvalidProxyConfig, message)
    }
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ServiceError {}

/// An owner that passed peer-credential and app-root checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedOwner {
    /// Decimal uid on Unix (the per-user state directory name).
    pub key: String,
    pub identity: OwnerIdentity,
    pub app_data_root: PathBuf,
}

/// Hashes a validated 64-character lowercase hex session token.
pub fn hash_session_token(token: &str) -> Result<String, String> {
    if token.len() != SESSION_TOKEN_HEX_LEN
        || !token
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("owner session token must be 64 lowercase hexadecimal characters".into());
    }
    Ok(Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

/// Checks the shared magic header (`X-IPC-Magic`): wrong or missing is 401.
pub fn check_magic(ctx: &RequestContext) -> Result<(), ()> {
    match ctx.headers.get(super::protocol::MAGIC_HEADER) {
        Some(value) if value == super::protocol::MAGIC_VALUE => Ok(()),
        _ => Err(()),
    }
}

/// The declared Unix identity must equal the kernel-reported peer credentials.
#[cfg(unix)]
pub fn validate_unix_identity(
    declared: &OwnerIdentity,
    peer: Option<(u32, u32)>,
) -> Result<(), ServiceError> {
    let OwnerIdentity::Unix { uid, gid } = declared else {
        return Err(ServiceError::unauthorized(
            "owner identity does not match the Unix transport",
        ));
    };
    let Some((peer_uid, peer_gid)) = peer else {
        return Err(ServiceError::unauthorized(
            "kernel peer credentials are unavailable",
        ));
    };
    if *uid != peer_uid || *gid != peer_gid {
        return Err(ServiceError::unauthorized(
            "declared owner does not match kernel peer credentials",
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn validate_owner_metadata(is_dir: bool, owner_uid: u32, expected_uid: u32) -> Result<(), ServiceError> {
    if !is_dir {
        return Err(ServiceError::unauthorized(
            "application data root is not a directory",
        ));
    }
    if owner_uid != expected_uid {
        return Err(ServiceError::new(
            ServiceErrorCode::AppDataRootNotOwned,
            format!(
                "application data root is owned by uid {owner_uid}, not {expected_uid}"
            ),
        ));
    }
    Ok(())
}

/// Canonicalizes `app_data_dir`, requires a directory owned by `expected_uid`.
#[cfg(unix)]
pub fn validate_owner_root(app_data_dir: &str, expected_uid: u32) -> Result<PathBuf, ServiceError> {
    use std::os::unix::fs::MetadataExt as _;
    let root = std::fs::canonicalize(app_data_dir)
        .map_err(|_| ServiceError::unauthorized("application data root is unavailable"))?;
    let metadata = std::fs::metadata(&root)
        .map_err(|_| ServiceError::unauthorized("application data root metadata is unavailable"))?;
    validate_owner_metadata(metadata.is_dir(), metadata.uid(), expected_uid)?;
    Ok(root)
}

#[cfg(unix)]
pub fn authenticate_owner(
    ctx: &RequestContext,
    credentials: &OwnerCredentials,
) -> Result<AuthenticatedOwner, ServiceError> {
    let peer = ctx
        .client_info
        .peer_credentials
        .uid
        .zip(ctx.client_info.peer_credentials.gid);
    validate_unix_identity(&credentials.identity, peer)?;
    let OwnerIdentity::Unix { uid, .. } = credentials.identity else {
        return Err(ServiceError::unauthorized(
            "owner identity does not match the Unix transport",
        ));
    };
    let app_data_root = validate_owner_root(&credentials.app_data_dir, uid)?;
    Ok(AuthenticatedOwner {
        key: uid.to_string(),
        identity: credentials.identity.clone(),
        app_data_root,
    })
}

#[cfg(windows)]
pub fn authenticate_owner(
    _ctx: &RequestContext,
    credentials: &OwnerCredentials,
) -> Result<AuthenticatedOwner, ServiceError> {
    let clash_verge_service_ipc::OwnerIdentity::Windows { sid } = &credentials.identity else {
        return Err(ServiceError::unauthorized(
            "owner identity does not match the Windows transport",
        ));
    };
    let app_data_root = super::windows::validate_app_root(&credentials.app_data_dir, sid).map_err(
        |message| {
            if message.contains("owned by another account") {
                ServiceError::new(ServiceErrorCode::AppDataRootNotOwned, message)
            } else {
                ServiceError::unauthorized(message)
            }
        },
    )?;
    super::windows::validate_owner_token(&app_data_root, sid, credentials.token.as_deref())
        .map_err(ServiceError::unauthorized)?;
    Ok(AuthenticatedOwner {
        key: clash_verge_service_ipc::owner_key(&credentials.identity),
        identity: credentials.identity.clone(),
        app_data_root,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn forged_or_missing_peer_identity_is_unauthorized() {
        let real = OwnerIdentity::Unix {
            uid: 1001,
            gid: 1001,
        };
        assert!(validate_unix_identity(&real, Some((1001, 1001))).is_ok());

        let forged = OwnerIdentity::Unix { uid: 0, gid: 0 };
        assert_eq!(
            validate_unix_identity(&forged, Some((1001, 1001)))
                .unwrap_err()
                .code,
            ServiceErrorCode::UnauthorizedOwner
        );
        assert_eq!(
            validate_unix_identity(
                &OwnerIdentity::Unix {
                    uid: 1001,
                    gid: 0
                },
                Some((1001, 1001))
            )
            .unwrap_err()
            .code,
            ServiceErrorCode::UnauthorizedOwner
        );
        assert_eq!(
            validate_unix_identity(&real, None).unwrap_err().code,
            ServiceErrorCode::UnauthorizedOwner
        );
        assert_eq!(
            validate_unix_identity(&OwnerIdentity::Windows { sid: "S-1".into() }, Some((0, 0)))
                .unwrap_err()
                .code,
            ServiceErrorCode::UnauthorizedOwner
        );
    }

    #[test]
    fn session_token_is_hashed_not_stored_in_the_clear() {
        let token = "ab".repeat(32);
        let hash = hash_session_token(&token).expect("valid token");
        assert_eq!(hash.len(), 64);
        assert_ne!(hash, token);
        assert!(hash_session_token(&"AB".repeat(32)).is_err());
        assert!(hash_session_token(&"a".repeat(63)).is_err());
        assert!(hash_session_token(&"zz".repeat(32)).is_err());
        assert!(constant_time_eq(hash.as_bytes(), hash.as_bytes()));
        assert!(!constant_time_eq(hash.as_bytes(), token.as_bytes()));
    }

    #[test]
    fn owner_root_requires_a_directory_owned_by_the_declared_uid() {
        let temp = tempfile::tempdir().expect("tempdir");
        let uid = unsafe { libc::geteuid() };
        let root = validate_owner_root(temp.path().to_str().unwrap(), uid).expect("owned");
        assert_eq!(root, std::fs::canonicalize(temp.path()).unwrap());

        // The declaration says uid 1000 owns a directory that is not theirs.
        let other = uid.wrapping_add(1);
        assert_eq!(
            validate_owner_root(temp.path().to_str().unwrap(), other)
                .unwrap_err()
                .code,
            ServiceErrorCode::AppDataRootNotOwned
        );
        assert_eq!(
            validate_owner_metadata(false, uid, uid).unwrap_err().code,
            ServiceErrorCode::UnauthorizedOwner
        );
        assert_eq!(
            validate_owner_metadata(true, other, uid).unwrap_err().code,
            ServiceErrorCode::AppDataRootNotOwned
        );
        assert_eq!(
            validate_owner_root("/nonexistent/\u{0}bad", uid).unwrap_err().code,
            ServiceErrorCode::UnauthorizedOwner
        );
    }
}
