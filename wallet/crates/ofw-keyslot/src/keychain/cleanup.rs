//! Only canonical native accounts of absent slots in this authenticated store may go.

use super::{Keychain, KeychainNames};
use crate::keys::{ID_LEN, SALT_PREFIX_LEN};
use crate::{CleanupError, KeyError, Keyring, Keystore, Platform, StoreId};
use std::collections::BTreeSet;

const MAX_ACCOUNTS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeychainCleanup {
    store: StoreId,
    items: Vec<KeychainNames>,
}

impl KeychainCleanup {
    pub(crate) fn list(
        kr: &Keyring,
        keys: &mut dyn Keystore,
    ) -> Result<Option<Self>, CleanupError> {
        if kr.header().platform != Platform::Desktop {
            return Ok(None);
        }
        let Some(adapter) = keys.keychain() else {
            return Ok(None);
        };
        let store = kr.header().store_id;
        let prefix = format!("ks.{}.", store.to_hex());
        let live = kr.slots().iter().map(|slot| slot.id.to_hex()).collect();
        let items: Vec<_> = accounts(adapter, store)?
            .into_iter()
            .filter(|account| obsolete(account, &prefix, &live))
            .map(KeychainNames::from_account)
            .collect();
        Ok((!items.is_empty()).then_some(Self { store, items }))
    }

    pub(crate) fn delete(&self, keys: &mut dyn Keystore) -> Result<(), CleanupError> {
        let adapter = keys
            .keychain()
            .ok_or(CleanupError::Keystore(KeyError::Unavailable))?;
        let mut first = None;
        for item in &self.items {
            match adapter.delete(item) {
                Ok(()) | Err(KeyError::NotFound) => {}
                Err(e) => {
                    first.get_or_insert(CleanupError::Keystore(e));
                }
            }
        }
        first.map_or(Ok(()), Err)
    }

    pub(crate) fn verify(&self, keys: &mut dyn Keystore) -> Result<(), CleanupError> {
        let adapter = keys
            .keychain()
            .ok_or(CleanupError::Keystore(KeyError::Unavailable))?;
        let remaining = accounts(adapter, self.store)?;
        if self
            .items
            .iter()
            .any(|item| remaining.contains(item.account()))
        {
            return Err(CleanupError::AliasStillPresent);
        }
        Ok(())
    }
}

fn accounts(adapter: &mut dyn Keychain, store: StoreId) -> Result<BTreeSet<String>, CleanupError> {
    let names = adapter.accounts(store).map_err(CleanupError::Keystore)?;
    if names.len() > MAX_ACCOUNTS {
        return Err(CleanupError::Keystore(KeyError::Unavailable));
    }
    Ok(names.into_iter().collect())
}

fn obsolete(account: &str, prefix: &str, live: &BTreeSet<String>) -> bool {
    let Some((slot, salt)) = account
        .strip_prefix(prefix)
        .and_then(|rest| rest.split_once('.'))
    else {
        return false;
    };
    lower_hex(slot, ID_LEN) && lower_hex(salt, SALT_PREFIX_LEN) && !live.contains(slot)
}

fn lower_hex(value: &str, bytes: usize) -> bool {
    value.len() == 2 * bytes
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
