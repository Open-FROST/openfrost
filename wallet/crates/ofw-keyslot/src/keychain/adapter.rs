//! The desktop platform adapter. OS calls stay with the caller.

use super::KeychainNames;
use crate::{FactorEntry, KeyError, Keystore, StoreId};
use ofw_secret::Secret;

/// The caller's desktop factor store. Operations use the unlock service only.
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

    /// Reads this item into a fresh wiping buffer, preserving the actual byte length.
    fn read(&mut self, names: &KeychainNames) -> Result<Secret, KeyError>;

    /// Deletes only this item. A missing item already satisfies the request.
    fn delete(&mut self, names: &KeychainNames) -> Result<(), KeyError>;

    /// Lists public account names for cleanup of one store. Refuse incomplete listings
    /// and services with more than 4,096 accounts. Never read secret data to list names.
    fn accounts(&mut self, store: StoreId) -> Result<Vec<String>, KeyError>;
}

/// Pass this wrapper in [`crate::Env::keystore`] to enable the native desktop factor.
pub struct DesktopKeystore<'a>(pub &'a mut dyn Keychain);

impl Keystore for DesktopKeystore<'_> {
    fn keychain(&mut self) -> Option<&mut dyn Keychain> {
        Some(self.0)
    }
}
