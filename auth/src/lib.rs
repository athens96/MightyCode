//! Web account service. The wire format is shared by the web and native clients.
pub mod admin;
pub mod api;
pub mod config;
pub mod devices;
pub mod google;
pub mod limits;
pub mod passkeys;
pub mod server;
pub mod snapshot;
pub mod store;

/// Only the status goes to the browser. Never put a request, a credential or a
/// database error in a response or a service log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Status(u16),
    Internal,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Internal
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status(code) => write!(f, "request refused ({code})"),
            Self::Internal => f.write_str("account service error"),
        }
    }
}
impl std::error::Error for Error {}
