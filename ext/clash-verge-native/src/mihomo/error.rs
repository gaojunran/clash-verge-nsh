// Forked from `tauri-plugin-mihomo` 0.7.1, commit 7e4fa86 (`src/error.rs`),
// GPL-3.0-only like this repository. The only change is the path of the module
// it names, which is no longer the crate root.
use serde::{Serialize, ser::Serializer};

use super::models::WsConnectionId;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Missing {0} parameter")]
    MissingPathParameter(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Reqwest(#[from] reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("Websocket error: {0}")]
    Websocket(String),
    #[error("Connection not found for the given id: {0}")]
    ConnectionNotFound(WsConnectionId),
    #[error(transparent)]
    InvalidHeaderValue(#[from] tokio_tungstenite::tungstenite::http::header::InvalidHeaderValue),
    #[error(transparent)]
    InvalidHeaderName(#[from] tokio_tungstenite::tungstenite::http::header::InvalidHeaderName),
    #[error("IPC send timeout")]
    Timeout(#[from] tokio::time::error::Elapsed),
    #[error("The {0} method not supported")]
    MethodNotSupported(String),
    #[error("Failed Response, {0}")]
    FailedResponse(String),
    #[error(transparent)]
    HttpError(#[from] http::Error),
    #[error("Parse error, {0}")]
    ParseError(String),
}

impl Serialize for Error {
    #[inline]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.to_string().as_ref())
    }
}

impl From<tokio_tungstenite::tungstenite::Error> for Error {
    #[inline]
    fn from(e: tokio_tungstenite::tungstenite::Error) -> Self {
        Error::Websocket(e.to_string())
    }
}

impl From<std::string::FromUtf8Error> for Error {
    #[inline]
    fn from(e: std::string::FromUtf8Error) -> Self {
        Error::ParseError(e.to_string())
    }
}

impl From<std::num::ParseIntError> for Error {
    #[inline]
    fn from(e: std::num::ParseIntError) -> Self {
        Error::ParseError(e.to_string())
    }
}

// `#[macro_export]` becomes a re-export: the macros belong to this module now, not
// to the crate root the plugin put them on (`$crate` is the defining crate).
macro_rules! failed_resp {
    ($($arg: tt)*) => {
        $crate::mihomo::error::Error::FailedResponse(format!($($arg)*))
    };
}
pub(crate) use failed_resp;

macro_rules! ret_failed_resp {
    ($($arg: tt)*) => {
        return Err($crate::mihomo::failed_resp!($($arg)*))
    };
}
pub(crate) use ret_failed_resp;
