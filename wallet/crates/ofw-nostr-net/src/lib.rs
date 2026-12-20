//! Bounded WSS transport for the wallet's Nostr relay sessions.
//! Resolve the validated server name before starting the connection clock.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod connection;
mod error;
mod transport;
mod url;

pub use connection::{connect, Connection, CONNECT_LIMIT};
pub use error::Error;
pub use url::{Endpoint, RelayUrl, MAX_URL_BYTES};
