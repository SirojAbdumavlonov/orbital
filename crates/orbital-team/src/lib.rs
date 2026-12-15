//! Orbital teams. See docs/TEAMS.md for the design.
//!
//! `crypto` and `proto` are always built (the app uses them); `client` talks to a team
//! server; `store` and `server` are the self-hosted team server.

pub mod crypto;
pub mod proto;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;
#[cfg(feature = "server")]
pub mod store;

use proto::Record;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Something could not be decrypted, verified or parsed as a key.
    #[error("{0}")]
    Crypto(String),
    /// A value that is not allowed (a bad link, a name, an address).
    #[error("{0}")]
    Invalid(String),
    /// The team server answered with a refusal.
    #[error("{message}")]
    Server {
        status: u16,
        code: String,
        message: String,
        current: Option<Box<Record>>,
    },
    /// The team server could not be reached.
    #[error("{0}")]
    Network(String),
}
