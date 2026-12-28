//! This module defines public input types for new slots and re-key reasons.

use core::fmt;

use crate::password::Password;
use crate::store::Fresh;

/// This enum names the reason for a standalone [`crate::Store::rekey`] operation.
#[derive(Debug)]
pub enum Rekey {
    /// Automatic monthly re-key takes no [`Fresh`], so callers run this variant only right after
    /// an unlock under design 21's due rule.
    Monthly,
    /// Automatic backup-confirmation re-key takes no [`Fresh`], so callers run this variant only
    /// at backup-word confirmation.
    BackupConfirmed,
    /// User-requested re-key consumes a fresh unlock proof.
    Requested(Fresh),
    /// Confirmed-date recovery re-key consumes a fresh unlock proof.
    DateRecovery(Fresh),
}

/// This enum names one factor to enroll inside a [`NewSlot`].
#[non_exhaustive]
pub enum NewFactor<'a> {
    /// This variant enrolls a phone PIN StrongBox key and is allowed only on the phone.
    PhonePin,
    /// This variant enrolls a Class 3 biometric StrongBox key and is allowed only on the phone.
    Fingerprint,
    /// Make a CTAP 2.1 credential and confirm it with two independent assertions.
    SecurityKey {
        /// Require user verification unless the user explicitly opted out.
        require_uv: bool,
    },
    /// Make a Secure Enclave key bound to the current biometric set.
    TouchId,
    /// Draw a native desktop factor and deposit it through [`crate::DesktopKeystore`].
    Keychain,
    /// This variant enrolls an app or wallet password from two separate user entries.
    Password {
        /// This field holds the user's first password entry used to derive the new key pair.
        typed: &'a Password,
        /// This field holds the user's separate confirmation entry used in enrollment's round
        /// trip.
        retyped: &'a Password,
    },
}

impl fmt::Debug for NewFactor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NewFactor::SecurityKey { .. } => f.write_str("NewFactor::SecurityKey(..)"),
            NewFactor::TouchId => f.write_str("NewFactor::TouchId"),
            NewFactor::Keychain => f.write_str("NewFactor::Keychain"),
            NewFactor::PhonePin => f.write_str("NewFactor::PhonePin"),
            NewFactor::Fingerprint => f.write_str("NewFactor::Fingerprint"),
            NewFactor::Password { .. } => f.write_str("NewFactor::Password(..)"),
        }
    }
}

/// This struct specifies a new slot to enroll in a store.
pub struct NewSlot<'a> {
    /// This slice lists 1 to 7 factors (up to four security keys) that must all be provided to open this slot.
    pub factors: &'a [NewFactor<'a>],
}

impl fmt::Debug for NewSlot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NewSlot(..)")
    }
}
