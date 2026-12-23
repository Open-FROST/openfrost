//! This module checks address ownership and refills derivation lookahead caches.

use std::str::FromStr;

use bitcoin::{Address, Script};

use crate::derive::{DerivationState, MAX_DERIVED_PER_KEYCHAIN};
use crate::{KeychainKind, WalletError};

/// This reports whether an address belongs to this watch-only wallet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressOwnership {
    /// The address matches a script derived by this wallet on `keychain` at `index`.
    Owned {
        /// This is the keychain that produced the address.
        keychain: KeychainKind,
        /// This is the zero-based child derivation index.
        index: u32,
    },
    /// The address uses this wallet's network but was not found within the searched range.
    NotOwned,
    /// The address is valid Bitcoin syntax for a different network.
    WrongNetwork,
}

impl DerivationState {
    /// `check_address` reports whether `addr_text` belongs to this wallet without mutating caches.
    /// This ownership check grants no permission to pay the address.
    pub fn check_address(
        &self,
        addr_text: &str,
        extra_lookahead: u32,
    ) -> Result<AddressOwnership, WalletError> {
        let unchecked = Address::from_str(addr_text).map_err(|_| WalletError::InvalidAddress)?;
        let btc_net = self.descriptor().network().to_bitcoin_network();
        if !unchecked.is_valid_for_network(btc_net) {
            return Ok(AddressOwnership::WrongNetwork);
        }
        let target = unchecked
            .require_network(btc_net)
            .map_err(|_| WalletError::InvalidAddress)?
            .script_pubkey();
        if let Some((keychain, index)) = self.locate_script(&target) {
            return Ok(AddressOwnership::Owned { keychain, index });
        }
        for kc in [KeychainKind::External, KeychainKind::Internal] {
            if let Some(found) = self.scan_extra(kc, &target, extra_lookahead)? {
                return Ok(found);
            }
        }
        Ok(AddressOwnership::NotOwned)
    }

    /// Derives and caches any missing scripts required to keep `gap_limit` unused lookahead.
    pub(super) fn ensure_lookahead(
        &mut self,
        keychain: KeychainKind,
    ) -> Result<Vec<(KeychainKind, u32)>, WalletError> {
        let (branch, start, target) = self.lookahead_bounds(keychain)?;
        let kind = self.descriptor().script_kind();
        let mut added = Vec::new();
        for index in start..target {
            let script = branch.derive_script(self.secp_ref(), kind, index)?;
            self.cache_derived_script(keychain, index, script);
            added.push((keychain, index));
        }
        if target > start {
            self.set_derived_count(keychain, target);
        }
        Ok(added)
    }

    fn lookahead_bounds(
        &self,
        keychain: KeychainKind,
    ) -> Result<(crate::descriptor::BranchKey, u32, u32), WalletError> {
        let max_idx = self.max_index_for(keychain)?;
        let (branch, start) = self
            .branch_and_derived(keychain)
            .ok_or(WalletError::NoInternalKeychain)?;
        let cursor = self
            .highest_used(keychain)
            .into_iter()
            .chain(self.highest_revealed(keychain))
            .max()
            .map_or(0, |i| i.saturating_add(1));
        let target = cursor.saturating_add(self.gap_limit()).min(max_idx);
        Ok((branch, start, target))
    }

    /// Scans uncached indices past `derived_count` without mutating internal maps.
    fn scan_extra(
        &self,
        keychain: KeychainKind,
        target: &Script,
        extra: u32,
    ) -> Result<Option<AddressOwnership>, WalletError> {
        if !self.descriptor().is_ranged() || extra == 0 {
            return Ok(None);
        }
        let Some((branch, start)) = self.branch_and_derived(keychain) else {
            return Ok(None);
        };
        let end = start.saturating_add(extra).min(MAX_DERIVED_PER_KEYCHAIN);
        for index in start..end {
            let script =
                branch.derive_script(self.secp_ref(), self.descriptor().script_kind(), index)?;
            if script.as_script() == target {
                return Ok(Some(AddressOwnership::Owned { keychain, index }));
            }
        }
        Ok(None)
    }
}
