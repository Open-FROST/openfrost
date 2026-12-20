//! Bounded WSS transport for the wallet's Nostr relay sessions.
//! Resolve the validated server name before starting the connection clock.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod connection;
mod error;
mod pump;
mod transport;
mod url;
mod worker;

pub use connection::{connect, Connection, CONNECT_LIMIT};
pub use error::Error;
pub use pump::MAX_PENDING;
pub use url::{Endpoint, RelayUrl, MAX_URL_BYTES};
pub use worker::{Link, Update, Worker, QUEUE_SIZE};
