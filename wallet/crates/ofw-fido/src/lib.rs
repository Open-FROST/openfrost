//! A CTAP 2.1 client for security keys, which makes a security key a keyslot factor (design 24).
//!
//! The crate speaks only FIDO 2.1 with PIN/UV auth protocol 2, and uses `hmac-secret` for the
//! factor output. It does no I/O. It builds each request as bytes for the caller's transport, NFC
//! or USB HID, and parses each answer the transport returns. Every random value comes from the
//! caller's entropy path through [`Entropy`].
//!
//! # Unlock
//!
//! 1. Send [`Info::request`], check the answer with [`Info::parse`], and check the entry against
//!    it with [`Info::check_entry`] using the RP id for this unlock.
//! 2. On the PIN path, send [`Info::pin_retries_request`] and read [`PinRetries::parse`].
//! 3. On the PIN path, check the typed PIN with [`FidoPin::validate`], because a PIN that fails
//!    inside [`Exchange::pin_token_request`] ends the exchange.
//! 4. Send [`Info::key_agreement_request`], and start the exchange with [`Exchange::begin`].
//! 5. With UV on, send [`Exchange::pin_token_request`] or [`Exchange::uv_token_request`] with
//!    [`Permission::GetAssertion`], and take the token with [`Exchange::accept_token`].
//! 6. Send the request from [`Exchange::assertion`], and get the factor output from
//!    [`Assertion::finish`].
//!
//! # Enrollment
//!
//! Call [`Info::check_enrollment`] after `getInfo` to check the assertion size and select the
//! token path for the chosen UV setting and RP id. With a path, an exchange gets a
//! [`Permission::MakeCredential`] token and [`Exchange::credential`] builds the request. Without
//! one, [`Creation::tokenless`] builds the request. [`Creation::finish`] returns the factor entry.
//! The keyslot round trip then runs two unlocks, each in its own exchange.

#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]
#![warn(missing_docs)]
#![warn(unused_crate_dependencies)]

mod assertion;
mod auth_data;
mod cbor;
mod client;
mod cose;
mod credential;
mod ctap;
mod entropy;
mod error;
mod exchange;
mod info;
mod pin;
mod proto;
mod salt;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod testkey;
#[cfg(test)]
mod tests_flows;
#[cfg(test)]
mod tests_parts;
#[cfg(test)]
mod vectors;
mod wipe;

pub use assertion::Assertion;
pub use cbor::CborError;
pub use client::{Authenticator, KeyslotClient, PinPrompt};
pub use credential::{Creation, UvSetting};
pub use ctap::{Permission, Request, RpId, DEFAULT_MAX_MSG_SIZE, MAX_RESPONSE_LEN};
pub use entropy::{Draw, Entropy};
pub use error::{FidoError, Status};
pub use exchange::Exchange;
pub use info::{Info, PinRetries, UvPath, AAGUID_LEN};
pub use pin::{FidoPin, PinError, MAX_PIN_BYTE, MAX_PIN_LEN, MIN_PIN_BYTE, MIN_PIN_LEN};
pub use salt::{Salt1, SALT1_LEN};

#[cfg(test)]
mod tests_client;
