//! Nostr coordination wire formats and relay state for the wallet.
//!
//! [`channel::Channel::receive`] checks the envelope and signed inner event.
//! [`session`] tracks a single connection. [`history`] and [`send`] coordinate
//! reads and publications across relays. The caller owns transport and time.
//! NIP-01 uses libsecp256k1's BIP-340 implementation under the wallet's
//! crypto exception. The wallet hasn't vendored `schnorr_fun`.
//! All entropy comes from a fallible caller, such as `ofw_os::random_bytes`.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::{fmt, io};

/// Supply a CSPRNG that fills the entire slice on success.
pub type Random<'a> = dyn FnMut(&mut [u8]) -> io::Result<()> + 'a;
/// The result of one wire operation.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors carry no message text or key material.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Error {
    /// The caller could not supply randomness.
    Entropy,
    /// A key or a trusted wallet binding failed validation.
    Key,
    /// The size, depth or count lies outside a protocol or local bound.
    Limit,
    /// NIP-44 framing, authentication, padding or text decoding failed.
    Payload,
    /// A reserved prefix or version selects unsupported encryption.
    UnsupportedVersion,
    /// The verified event is outside this scope or creation binding. Skip it during replay.
    Ignored,
    /// Invalid event, signature, tag or author, or a signing creation without a wallet or pin.
    Event,
    /// A link has an unknown scheme, invalid binding or unexpected flow.
    Link,
    /// The wire value has an invalid encoding or field.
    Message,
    /// The request or relay reply conflicts with the current session.
    Unexpected,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Nostr wire error ({self:?})")
    }
}

impl std::error::Error for Error {}

macro_rules! redact {
    ($name:ident) => {
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    };
}
use redact;

mod buffer;
pub use buffer::{Encoded, Text};
pub mod channel;
pub mod creation;
pub mod event;
pub mod history;
pub mod inner;
pub mod message;
pub mod nip44;
pub mod profile;
pub mod relay;
pub mod send;
pub mod session;
pub mod wire;

#[cfg(test)]
mod creation_tests;
#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod inner_tests;
#[cfg(test)]
mod message_tests;
#[cfg(test)]
mod relay_tests;
#[cfg(test)]
mod send_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod vectors;
#[cfg(test)]
mod wipe_tests;
#[cfg(test)]
mod wire_tests;
