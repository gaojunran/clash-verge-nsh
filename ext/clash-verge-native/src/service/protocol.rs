//! Wire shapes shared by the service and the app client.
//!
//! `clash_verge_service_ipc` exports the data types and protocol constants but keeps
//! `Response<T>` private, so the same envelope is defined here. The protocol
//! constants stay upstream's (`epoch 2, revision 6, min client revision 5`) so
//! `supports_client` judges compatibility the same way upstream does.

use serde::{Deserialize, Serialize};

pub use clash_verge_service_ipc::{
    MIN_REQUIRED_SERVICE_REVISION, MIN_SUPPORTED_CLIENT_REVISION, PROTOCOL_EPOCH,
    PROTOCOL_REVISION, ProtocolInfo, ProtocolVersion, SERVICE_PROTOCOL_HEADER,
};

/// Header carrying the shared magic sentence.
pub const MAGIC_HEADER: &str = "X-IPC-Magic";
/// Header the installation route reads for opting into hashing the service binary.
pub const DIGEST_HEADER: &str = "X-Service-Digest";
/// The magic sentence both sides send (`IPC_AUTH_EXPECT` in upstream).
pub const MAGIC_VALUE: &str = clash_verge_service_ipc::IPC_AUTH_EXPECT;

/// Build version this app and its service report.
pub const BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The protocol this service and client speak: upstream's current revision.
pub fn protocol_info() -> ProtocolInfo {
    ProtocolInfo {
        build_version: BUILD_VERSION.to_owned(),
        protocol: ProtocolVersion::current(),
        min_client_revision: MIN_SUPPORTED_CLIENT_REVISION,
    }
}

/// The JSON envelope every route answers with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response<T> {
    pub code: u16,
    pub message: String,
    pub data: Option<T>,
}

/// Owner session tokens are 64 lowercase hexadecimal characters (upstream rule).
pub fn validate_session_token(token: &str) -> Result<(), String> {
    if token.len() != clash_verge_service_ipc::SESSION_TOKEN_HEX_LEN
        || !token
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("owner session token must be 64 lowercase hexadecimal characters".into());
    }
    Ok(())
}

/// What a failed service response carries after the client layer unwrapped it.
#[derive(Debug, Clone)]
pub struct ServiceCallError {
    pub code: u16,
    pub message: String,
}

impl std::fmt::Display for ServiceCallError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.code == 0 {
            formatter.write_str(&self.message)
        } else {
            write!(formatter, "{} ({})", self.message, self.code)
        }
    }
}

impl std::error::Error for ServiceCallError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_constants_match_upstream_2_6_5() {
        assert_eq!(PROTOCOL_EPOCH, 2);
        assert_eq!(PROTOCOL_REVISION, 6);
        assert_eq!(MIN_SUPPORTED_CLIENT_REVISION, 5);
        assert_eq!(MIN_REQUIRED_SERVICE_REVISION, 5);
        let info = protocol_info();
        assert_eq!(info.protocol, ProtocolVersion { epoch: 2, revision: 6 });
        assert!(info.supports_client(ProtocolVersion::current(), MIN_REQUIRED_SERVICE_REVISION));
        assert!(!info.supports_client(
            ProtocolVersion { epoch: 3, revision: 6 },
            MIN_REQUIRED_SERVICE_REVISION
        ));
        assert!(!info.supports_client(
            ProtocolVersion { epoch: 2, revision: 4 },
            MIN_REQUIRED_SERVICE_REVISION
        ));
    }

    #[test]
    fn session_tokens_must_be_64_lowercase_hex() {
        assert!(validate_session_token(&"ab".repeat(32)).is_ok());
        assert!(validate_session_token(&"AB".repeat(32)).is_err());
        assert!(validate_session_token(&"a".repeat(63)).is_err());
        assert!(validate_session_token(&"g".repeat(64)).is_err());
    }

    #[test]
    fn response_round_trips() {
        let response: Response<u32> = Response {
            code: 0,
            message: "Success".into(),
            data: Some(7),
        };
        let text = serde_json::to_string(&response).unwrap();
        let parsed: Response<u32> = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.code, 0);
        assert_eq!(parsed.data, Some(7));
    }
}
