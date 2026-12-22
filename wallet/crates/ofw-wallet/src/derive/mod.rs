//! This module derives bounded watch-only scripts and addresses with gap-limit lookahead.

mod check;

use std::collections::BTreeMap;
use std::fmt;

use bitcoin::secp256k1::{Secp256k1, VerifyOnly};
use bitcoin::{Address, Script, ScriptBuf};

use crate::descriptor::BranchKey;
use crate::{KeychainKind, WalletDescriptor, WalletError};

pub use check::AddressOwnership;

/// Default BIP-44 and BIP-86 lookahead window.
pub const DEFAULT_GAP_LIMIT: u32 = 20;

/// Maximum permitted gap limit for bounded derivation.
pub const MAX_GAP_LIMIT: u32 = 1_000;

/// Hard per-keychain derivation cap blocking unbounded growth under hostile sync replies.
pub const MAX_DERIVED_PER_KEYCHAIN: u32 = 65_536;

#[derive(Clone)]
struct KeychainTrack {
    branch: BranchKey,
    derived_count: u32,
    highest_used: Option<u32>,
    highest_revealed: Option<u32>,
}

/// This caches derived scripts and gap-limit cursors for a [`WalletDescriptor`].
///
/// Its [`fmt::Debug`] omits descriptors and addresses so wallet metadata never enters logs.
#[derive(Clone)]
pub struct DerivationState {
    descriptor: WalletDescriptor,
    secp: Secp256k1<VerifyOnly>,
    gap_limit: u32,
    external: KeychainTrack,
    internal: Option<KeychainTrack>,
    loc_to_script: BTreeMap<(KeychainKind, u32), ScriptBuf>,
    script_to_loc: BTreeMap<ScriptBuf, (KeychainKind, u32)>,
}

impl fmt::Debug for DerivationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DerivationState")
            .field("network", &self.descriptor.network())
            .field("gap_limit", &self.gap_limit)
            .field("external_derived", &self.external.derived_count)
            .field(
                "internal_derived",
                &self.internal.as_ref().map_or(0, |t| t.derived_count),
            )
            .finish()
    }
}

impl DerivationState {
    /// `new` builds initial lookahead caches for `descriptor` with `gap_limit` in `1..=1_000`.
    pub fn new(descriptor: WalletDescriptor, gap_limit: u32) -> Result<Self, WalletError> {
        if gap_limit == 0 || gap_limit > MAX_GAP_LIMIT {
            return Err(WalletError::InvalidGapLimit);
        }
        let secp = Secp256k1::verification_only();
        let ext = KeychainTrack::new(descriptor.derive_branch_key(&secp, KeychainKind::External)?);
        let int = descriptor
            .has_internal()
            .then(|| descriptor.derive_branch_key(&secp, KeychainKind::Internal))
            .transpose()?
            .map(KeychainTrack::new);
        let mut state = Self {
            descriptor,
            secp,
            gap_limit,
            external: ext,
            internal: int,
            loc_to_script: BTreeMap::new(),
            script_to_loc: BTreeMap::new(),
        };
        state.ensure_lookahead(KeychainKind::External)?;
        if state.internal.is_some() {
            state.ensure_lookahead(KeychainKind::Internal)?;
        }
        Ok(state)
    }

    /// `descriptor` borrows the wallet's watch-only descriptor.
    pub fn descriptor(&self) -> &WalletDescriptor {
        &self.descriptor
    }

    /// `gap_limit` returns the configured lookahead window size.
    pub const fn gap_limit(&self) -> u32 {
        self.gap_limit
    }

    /// `derived_count` returns how many indices are cached for `keychain`.
    pub fn derived_count(&self, keychain: KeychainKind) -> u32 {
        self.track(keychain).map_or(0, |t| t.derived_count)
    }

    /// `highest_used` returns the highest index observed in wallet transactions on `keychain`.
    pub fn highest_used(&self, keychain: KeychainKind) -> Option<u32> {
        self.track(keychain).and_then(|t| t.highest_used)
    }

    /// `highest_revealed` returns the highest index revealed to the user on `keychain`.
    pub fn highest_revealed(&self, keychain: KeychainKind) -> Option<u32> {
        self.track(keychain).and_then(|t| t.highest_revealed)
    }

    /// `all_derived_scripts` borrows the deterministic map of every derived script.
    pub fn all_derived_scripts(&self) -> &BTreeMap<(KeychainKind, u32), ScriptBuf> {
        &self.loc_to_script
    }

    /// `locate_script` looks up whether `script` belongs to the derived cache.
    pub fn locate_script(&self, script: &Script) -> Option<(KeychainKind, u32)> {
        self.script_to_loc.get(script).copied()
    }

    /// `script_at` returns the locking script at `(keychain, index)` within the derivation cap.
    pub fn script_at(&self, keychain: KeychainKind, index: u32) -> Result<ScriptBuf, WalletError> {
        if let Some(cached) = self.loc_to_script.get(&(keychain, index)) {
            return Ok(cached.clone());
        }
        let branch = self
            .track(keychain)
            .ok_or(WalletError::NoInternalKeychain)?
            .branch;
        branch.derive_script(&self.secp, self.descriptor.script_kind(), index)
    }

    /// `address_at` returns the network-checked Bitcoin address at `(keychain, index)`.
    pub fn address_at(&self, keychain: KeychainKind, index: u32) -> Result<Address, WalletError> {
        let script = self.script_at(keychain, index)?;
        Address::from_script(&script, self.descriptor.network().to_bitcoin_network())
            .map_err(|_| WalletError::InvalidAddress)
    }

    /// `mark_used` records activity at `(keychain, index)` and returns newly derived pairs.
    pub fn mark_used(
        &mut self,
        keychain: KeychainKind,
        index: u32,
    ) -> Result<Vec<(KeychainKind, u32)>, WalletError> {
        if index >= self.max_index_for(keychain)? {
            return Err(WalletError::DerivationLimitReached);
        }
        let track = self
            .track_mut(keychain)
            .ok_or(WalletError::NoInternalKeychain)?;
        track.highest_used = Some(track.highest_used.map_or(index, |cur| cur.max(index)));
        self.ensure_lookahead(keychain)
    }

    /// `reveal_next` advances past revealed and used indices and returns `(index, address, script)`.
    pub fn reveal_next(
        &mut self,
        keychain: KeychainKind,
    ) -> Result<(u32, Address, ScriptBuf), WalletError> {
        let max_idx = self.max_index_for(keychain)?;
        let next = self.next_unused_index(keychain)?;
        if next >= max_idx {
            return Err(WalletError::DerivationLimitReached);
        }
        let track = self
            .track_mut(keychain)
            .ok_or(WalletError::NoInternalKeychain)?;
        track.highest_revealed = Some(track.highest_revealed.map_or(next, |cur| cur.max(next)));
        self.ensure_lookahead(keychain)?;
        Ok((
            next,
            self.address_at(keychain, next)?,
            self.script_at(keychain, next)?,
        ))
    }

    pub(super) fn secp_ref(&self) -> &Secp256k1<VerifyOnly> {
        &self.secp
    }

    pub(super) fn branch_and_derived(&self, keychain: KeychainKind) -> Option<(BranchKey, u32)> {
        self.track(keychain).map(|t| (t.branch, t.derived_count))
    }

    pub(super) fn cache_derived_script(
        &mut self,
        keychain: KeychainKind,
        index: u32,
        script: ScriptBuf,
    ) {
        self.loc_to_script.insert((keychain, index), script.clone());
        self.script_to_loc.insert(script, (keychain, index));
    }

    pub(super) fn set_derived_count(&mut self, keychain: KeychainKind, count: u32) {
        if let Some(t) = self.track_mut(keychain) {
            t.derived_count = count;
        }
    }

    pub(super) fn max_index_for(&self, keychain: KeychainKind) -> Result<u32, WalletError> {
        if keychain == KeychainKind::Internal && self.internal.is_none() {
            return Err(WalletError::NoInternalKeychain);
        }
        Ok(if self.descriptor.is_ranged() {
            MAX_DERIVED_PER_KEYCHAIN
        } else {
            1
        })
    }

    fn next_unused_index(&self, keychain: KeychainKind) -> Result<u32, WalletError> {
        let track = self
            .track(keychain)
            .ok_or(WalletError::NoInternalKeychain)?;
        if !self.descriptor.is_ranged() {
            if track.highest_revealed.is_some() || track.highest_used.is_some() {
                return Err(WalletError::DerivationLimitReached);
            }
            return Ok(0);
        }
        let next_rev = track.highest_revealed.map_or(0, |i| i.saturating_add(1));
        let next_used = track.highest_used.map_or(0, |i| i.saturating_add(1));
        Ok(next_rev.max(next_used))
    }

    fn track(&self, keychain: KeychainKind) -> Option<&KeychainTrack> {
        match keychain {
            KeychainKind::External => Some(&self.external),
            KeychainKind::Internal => self.internal.as_ref(),
        }
    }

    fn track_mut(&mut self, keychain: KeychainKind) -> Option<&mut KeychainTrack> {
        match keychain {
            KeychainKind::External => Some(&mut self.external),
            KeychainKind::Internal => self.internal.as_mut(),
        }
    }
}

impl KeychainTrack {
    fn new(branch: BranchKey) -> Self {
        Self {
            branch,
            derived_count: 0,
            highest_used: None,
            highest_revealed: None,
        }
    }
}

impl DerivationState {
    /// A reveal or a past use can outlive the transaction that first advanced the cursor.
    pub(crate) fn restore_cursors(
        &mut self,
        keychain: KeychainKind,
        revealed: Option<u32>,
        used: Option<u32>,
    ) -> Result<(), WalletError> {
        let Some(highest) = revealed.max(used) else {
            return Ok(());
        };
        if highest >= self.max_index_for(keychain)? {
            return Err(WalletError::DerivationLimitReached);
        }
        let track = self
            .track_mut(keychain)
            .ok_or(WalletError::NoInternalKeychain)?;
        track.highest_revealed = revealed;
        track.highest_used = used;
        self.ensure_lookahead(keychain)?;
        Ok(())
    }
}
