//! Nostr coordination wire formats for the wallet.
//!
//! [`channel::Channel::receive`] checks the envelope and signed inner event.
//! NIP-01 uses libsecp256k1's BIP-340 implementation under the wallet's
//! crypto exception. The wallet hasn't vendored `schnorr_fun`.
//! All entropy comes from a fallible caller, such as `ofw_os::random_bytes`.
#![forbid(unsafe_code)]

use std::{fmt, io};

/// Supply a CSPRNG that fills the entire slice on success.
pub type Random<'a> = dyn FnMut(&mut [u8]) -> io::Result<()> + 'a;
pub type Result<T> = std::result::Result<T, Error>;

/// Errors carry no message text or key material.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Error {
    Entropy,
    Key,
    Limit,
    Payload,
    UnsupportedVersion,
    Ignored,
    Event,
    Link,
    Message,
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
pub mod inner;
pub mod message;
pub mod nip44;
pub mod profile;
pub mod wire;

#[cfg(test)]
mod creation_tests;
#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod inner_tests;
#[cfg(test)]
mod message_tests;
#[cfg(test)]
mod vectors;
#[cfg(test)]
mod wire_tests;

#[cfg(test)]
mod wipe_tests;
