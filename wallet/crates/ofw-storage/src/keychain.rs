//! Injectable keychain trait, account naming helpers, `NoKeychain` and `MemoryKeychain`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use ofw_keyslot::{SlotId, StoreId};
use ofw_secret::Secret;

use crate::KeychainError;

/// Default reverse-DNS service prefix used by the desktop wallet's keychain items.
pub const DEFAULT_SERVICE_PREFIX: &str = "org.openfrost.wallet";

/// Maximum byte length accepted for a single keychain item payload.
pub const MAX_KEYCHAIN_ITEM_BYTES: usize = 4096;

/// Maximum byte length accepted for a keychain account name or service prefix.
pub const MAX_KEYCHAIN_NAME_LEN: usize = 128;

/// Logical keychain domain that separates unlock secrets and version floors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeychainDomain {
    /// Holds 32-byte random unlock secrets (`pwslot.*` and `staging.*`).
    UnlockSecret,
    /// Holds 8-byte little-endian monotone generation floors (`floor.*`).
    VersionFloor,
}

impl KeychainDomain {
    /// Returns the default service string for this domain.
    pub const fn default_service(self) -> &'static str {
        match self {
            Self::UnlockSecret => "org.openfrost.wallet.unlock",
            Self::VersionFloor => "org.openfrost.wallet.floor",
        }
    }

    /// Formats the service string for `prefix` (`<prefix>.unlock` or `<prefix>.floor`).
    pub fn service_name(self, prefix: &str) -> String {
        let suffix = match self {
            Self::UnlockSecret => "unlock",
            Self::VersionFloor => "floor",
        };
        format!("{prefix}.{suffix}")
    }
}

/// Validates a keychain account identifier (1 to 128 printable non-space ASCII bytes).
pub(crate) fn validate_account(account: &str) -> Result<(), KeychainError> {
    let bytes = account.as_bytes();
    if bytes.is_empty()
        || bytes.len() > MAX_KEYCHAIN_NAME_LEN
        || !bytes.iter().all(|b| (0x21..=0x7E).contains(b))
    {
        return Err(KeychainError::InvalidInput);
    }
    Ok(())
}

/// Validates a keychain service prefix (`[A-Za-z0-9._-]`, 1 to 128 bytes).
#[cfg(target_os = "macos")]
pub(crate) fn validate_service_prefix(prefix: &str) -> Result<(), KeychainError> {
    let bytes = prefix.as_bytes();
    if bytes.is_empty()
        || bytes.len() > MAX_KEYCHAIN_NAME_LEN
        || !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(KeychainError::InvalidInput);
    }
    Ok(())
}

/// Formats the keychain account for a keyslot unlock secret (`pwslot.<store_id>.<slot_id>`).
pub fn pwslot_account(store_id: StoreId, slot_id: SlotId) -> String {
    format!("pwslot.{}.{}", store_id.to_hex(), slot_id.to_hex())
}

/// Formats the prefix matching every unlock secret belonging to `store_id`.
pub(crate) fn pwslot_prefix(store_id: StoreId) -> String {
    format!("pwslot.{}.", store_id.to_hex())
}

/// Formats the keychain account for a store's desktop version floor (`floor.<store_id>`).
pub fn floor_account(store_id: StoreId) -> String {
    format!("floor.{}", store_id.to_hex())
}

/// Injectable platform keychain backend storing small secrets and version floors by domain.
///
/// The power-loss protocol requires successful writes and deletions to survive a restart.
/// Read-back checks visibility only. The macOS adapter cannot establish this persistence
/// condition, so the guarantee across power loss is conditional.
pub trait KeychainBackend {
    /// Reads the item for `(domain, account)` directly into a wiping [`Secret`], or `Ok(None)`.
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError>;

    /// Creates or replaces the item for `(domain, account)` with `value`.
    fn set(
        &mut self,
        domain: KeychainDomain,
        account: &str,
        value: &[u8],
    ) -> Result<(), KeychainError>;

    /// Deletes every matching `(domain, account)` item, returning `Ok(())` when the item is already absent.
    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError>;

    /// Reports whether the item for `(domain, account)` exists, without reading the item's value.
    fn contains(&self, domain: KeychainDomain, account: &str) -> Result<bool, KeychainError>;

    /// Lists every account name currently stored in `domain`, in sorted order. The macOS backend
    /// fails with [`KeychainError::InvalidData`] when the domain holds more than 4,096 accounts.
    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError>;

    /// Reports whether this backend provides desktop version-floor enforcement.
    ///
    /// Only [`NoKeychain`] returns `false`. Real OS keychains always return `true` so a locked or
    /// temporarily unavailable keychain fails closed instead of bypassing the floor check.
    fn supports_floor(&self) -> bool {
        true
    }
}

/// Explicit no-keychain backend for headless or password-only environments.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoKeychain;

impl KeychainBackend for NoKeychain {
    fn get(
        &self,
        _domain: KeychainDomain,
        _account: &str,
    ) -> Result<Option<Secret>, KeychainError> {
        Err(KeychainError::Unavailable)
    }

    fn set(
        &mut self,
        _domain: KeychainDomain,
        _account: &str,
        _value: &[u8],
    ) -> Result<(), KeychainError> {
        Err(KeychainError::Unavailable)
    }

    fn delete(&mut self, _domain: KeychainDomain, _account: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Unavailable)
    }

    fn contains(&self, _domain: KeychainDomain, _account: &str) -> Result<bool, KeychainError> {
        Err(KeychainError::Unavailable)
    }

    fn list_accounts(&self, _domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        Err(KeychainError::Unavailable)
    }

    fn supports_floor(&self) -> bool {
        false
    }
}

/// Deterministic in-memory [`KeychainBackend`] backed by a `BTreeMap` of wiping [`Secret`]s.
#[derive(Default)]
pub struct MemoryKeychain {
    items: BTreeMap<(KeychainDomain, String), Secret>,
}

impl fmt::Debug for MemoryKeychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryKeychain")
            .field("count", &self.items.len())
            .finish()
    }
}

impl MemoryKeychain {
    /// Creates an empty in-memory keychain backend.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the total number of stored items across all domains.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns whether zero items are stored.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Drops and wipes every stored item.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    #[cfg(test)]
    pub(crate) fn secret_mut(
        &mut self,
        domain: KeychainDomain,
        account: &str,
    ) -> Option<&mut Secret> {
        self.items.get_mut(&(domain, account.to_owned()))
    }
}

impl KeychainBackend for MemoryKeychain {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        validate_account(account)?;
        let Some(stored) = self.items.get(&(domain, account.to_owned())) else {
            return Ok(None);
        };
        let mut copy =
            Secret::try_with_capacity(stored.len()).map_err(|_| KeychainError::InvalidData)?;
        copy.push_bytes(stored.as_bytes())
            .map_err(|_| KeychainError::InvalidData)?;
        Ok(Some(copy))
    }

    fn set(
        &mut self,
        domain: KeychainDomain,
        account: &str,
        value: &[u8],
    ) -> Result<(), KeychainError> {
        validate_account(account)?;
        if value.len() > MAX_KEYCHAIN_ITEM_BYTES {
            return Err(KeychainError::InvalidInput);
        }
        let mut secret =
            Secret::try_with_capacity(value.len()).map_err(|_| KeychainError::InvalidData)?;
        secret
            .push_bytes(value)
            .map_err(|_| KeychainError::InvalidData)?;
        self.items.insert((domain, account.to_owned()), secret);
        Ok(())
    }

    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        validate_account(account)?;
        self.items.remove(&(domain, account.to_owned()));
        Ok(())
    }

    fn contains(&self, domain: KeychainDomain, account: &str) -> Result<bool, KeychainError> {
        validate_account(account)?;
        Ok(self.items.contains_key(&(domain, account.to_owned())))
    }

    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        Ok(self
            .items
            .keys()
            .filter(|(d, _)| *d == domain)
            .map(|(_, acct)| acct.clone())
            .collect())
    }
}

/// Several searchable keychains can hold the same account. A successful delete
/// alone does not establish that the last match is gone.
pub(crate) fn delete_unlock_verified(
    kc: &mut dyn KeychainBackend,
    account: &str,
) -> Result<(), KeychainError> {
    let domain = KeychainDomain::UnlockSecret;
    kc.delete(domain, account)?;
    if kc.contains(domain, account)? {
        return Err(KeychainError::DuplicateItem);
    }
    Ok(())
}
