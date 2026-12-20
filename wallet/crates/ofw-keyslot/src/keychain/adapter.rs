//! The desktop platform adapter. OS calls stay with the caller.

use super::KeychainNames;
use crate::{FactorEntry, KeyError, KeyRole, Keystore, NoKeystore};
use ofw_secret::Secret;

/// The caller's desktop factor store. Operations use the unlock service only.
/// The crate builds each 85-byte account and 106-byte tag from fixed-width fields.
/// Look up those names directly. Never enumerate or copy names from the service.
pub trait Keychain {
    /// Inserts a new item. Never replace an existing item. An error leaves no new item.
    ///
    /// Only this call may pass a newly generated factor secret out to the OS. Do not
    /// retain a copy. Enrollment reads the item back separately before committing.
    fn deposit(
        &mut self,
        names: &KeychainNames,
        entry: &FactorEntry,
        secret: &Secret,
    ) -> Result<(), KeyError>;

    /// Reads one binary item into the supplied 32-byte wiping buffer.
    ///
    /// Check the actual length before allocating or copying. Return that length or
    /// [`KeyError::InvalidSecretLength`] for any other size. Never truncate or pad.
    fn read(&mut self, names: &KeychainNames, out: &mut [u8]) -> Result<usize, KeyError>;

    /// Deletes only this item. A missing item already satisfies the request.
    fn delete(&mut self, names: &KeychainNames) -> Result<(), KeyError>;

    /// Checks for this exact item without fetching its secret or listing the service.
    fn contains(&mut self, names: &KeychainNames) -> Result<bool, KeyError>;
}

/// Pass this wrapper in [`crate::Env::keystore`] to enable the native desktop factor.
pub struct DesktopKeystore<'a>(pub &'a mut dyn Keychain);

impl Keystore for DesktopKeystore<'_> {
    fn keychain(&mut self) -> Option<&mut dyn Keychain> {
        Some(self.0)
    }

    fn create(&mut self, alias: &str, role: KeyRole) -> Result<(), KeyError> {
        NoKeystore.create(alias, role)
    }

    fn answer(&mut self, alias: &str, message: &[u8], out: &mut [u8]) -> Result<(), KeyError> {
        NoKeystore.answer(alias, message, out)
    }

    fn delete(&mut self, alias: &str) -> Result<(), KeyError> {
        NoKeystore.delete(alias)
    }

    fn aliases(&mut self) -> Result<Vec<String>, KeyError> {
        NoKeystore.aliases()
    }
}
