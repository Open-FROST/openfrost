use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Address, Script, ScriptBuf, Transaction, Txid};
use ofw_wallet::{DerivationState, KeychainKind};

use crate::{Error, Import, Result, WalletCoin, Warning};

/// Trusted issuance and payment records for one draft, independent of labels.
/// Supply the complete sets for this draft, including spent and evicted payments.
#[derive(Clone, Default)]
pub struct AddressHistory {
    /// Wallet addresses that have received a payment.
    pub retired: BTreeSet<ScriptBuf>,
    /// Wallet addresses reserved by open payment requests.
    pub open_requests: BTreeSet<ScriptBuf>,
    /// The change index still reserved for this payment in the issuance record.
    pub reserved_change: Option<u32>,
    /// For a payment with live versions, the intersection of their input sets.
    /// Include every version that could still confirm. An empty intersection
    /// requires fresh addresses. Use None only for a new draft without live versions.
    pub common_inputs: Option<BTreeSet<bitcoin::OutPoint>>,
    /// Active receive indexes reserved for this draft's self-payments only.
    pub reserved_receives: BTreeSet<u32>,
    /// Recipients of earlier payments by this wallet.
    pub paid_before: BTreeSet<ScriptBuf>,
    /// Recipients of other open drafts.
    pub other_drafts: BTreeSet<ScriptBuf>,
}

/// A fresh change child reserved for one draft in the wallet's issuance record.
pub struct ChangeReservation {
    index: u32,
    script: ScriptBuf,
}

impl ChangeReservation {
    /// Advance the issuing wallet once. Persist this advance before using the
    /// draft. Set [`AddressHistory::reserved_change`] to the returned index.
    /// Clear the active record on cancellation and keep the cursor advanced.
    pub fn reserve(wallet: &mut DerivationState) -> Result<Self> {
        let (index, _, script) = wallet
            .reveal_next(KeychainKind::Internal)
            .map_err(|_| Error::Change)?;
        Ok(Self { index, script })
    }

    /// Recover the active reservation from this wallet's durable issuance record.
    /// Never take the index from a packet. Restore the issuance cursors first.
    pub fn restore(wallet: &DerivationState, history: &AddressHistory) -> Result<Self> {
        let index = history.reserved_change.ok_or(Error::Change)?;
        let kind = KeychainKind::Internal;
        if !history.active(wallet, kind, index) {
            return Err(Error::Change);
        }
        let script = wallet.script_at(kind, index).map_err(|_| Error::Change)?;
        if wallet.locate_script(&script) != Some((kind, index))
            || history.retired.contains(&script)
            || history.open_requests.contains(&script)
            || history.paid_before.contains(&script)
            || history.other_drafts.contains(&script)
        {
            return Err(Error::Change);
        }
        Ok(Self { index, script })
    }

    /// Pass this index to [`crate::build`] for the same draft.
    pub fn index(&self) -> u32 {
        self.index
    }
}

impl Import<'_> {
    /// Recheck the address rules with current records before raw broadcast.
    /// Before signing, parse the PSBT again. Show the returned warnings. Input
    /// outpoints are used for replacement conflicts and address reuse. This does
    /// not verify spends.
    pub fn check_outputs(&self, tx: &Transaction) -> Result<Vec<Warning>> {
        let own = self.check_binding(tx)?;
        let retired = snapshot_scripts(self.wallet, self.coins, own)?;
        let mut counts = BTreeMap::new();
        for out in &tx.output {
            *counts.entry(&out.script_pubkey).or_insert(0usize) += 1;
        }
        let mut warnings = Vec::new();
        let mut found_change = false;
        for (vout, out) in tx.output.iter().enumerate() {
            let script = &out.script_pubkey;
            self.history.check_address(script, vout, &retired)?;
            self.history.warn(script, vout, &mut warnings);
            let duplicate = counts.get(script).is_some_and(|&n| n > 1);
            if let Some(location) = self.wallet.locate_script(script) {
                self.check_wallet_output(location, script, vout, duplicate, &mut found_change)?;
            } else if duplicate && self.is_address(script) {
                warnings.push(Warning::DuplicatePayment(vout));
            }
        }
        if self.change.is_some() != found_change {
            return Err(Error::Change);
        }
        Ok(warnings)
    }

    // Only a verified conflict can keep this live payment's reservations.
    fn check_binding(&self, tx: &Transaction) -> Result<Option<Txid>> {
        if self.change.map(ChangeReservation::index) != self.history.reserved_change {
            return Err(Error::Change);
        }
        if let Some(shared) = &self.history.common_inputs {
            if !tx.input.iter().any(|i| shared.contains(&i.previous_output)) {
                return Err(Error::Change);
            }
            return Ok(Some(tx.compute_txid()));
        }
        Ok(None)
    }

    fn check_wallet_output(
        &self,
        (kind, index): (KeychainKind, u32),
        script: &Script,
        vout: usize,
        duplicate: bool,
        found_change: &mut bool,
    ) -> Result<()> {
        if self.history.paid_before.contains(script) || self.history.other_drafts.contains(script) {
            return Err(Error::ReusedAddress(vout));
        }
        match kind {
            KeychainKind::Internal => {
                if *found_change || !self.reserved(index, script) {
                    return Err(Error::Change);
                }
                *found_change = true;
            }
            KeychainKind::External => {
                let reserved = self.history.reserved_receives.contains(&index)
                    && self.history.active(self.wallet, kind, index);
                if duplicate || !reserved {
                    return Err(Error::ReusedAddress(vout));
                }
            }
        }
        Ok(())
    }

    fn is_address(&self, script: &Script) -> bool {
        let network = self.wallet.descriptor().network().to_bitcoin_network();
        Address::from_script(script, network).is_ok()
    }

    fn reserved(&self, index: u32, script: &Script) -> bool {
        self.change
            .is_some_and(|r| r.index == index && r.script == *script)
            && self
                .history
                .active(self.wallet, KeychainKind::Internal, index)
    }
}

impl AddressHistory {
    // Later activity can hide an older pending reservation below either cursor.
    // The draft record and complete retirement history disambiguate those indexes.
    fn active(&self, wallet: &DerivationState, kind: KeychainKind, index: u32) -> bool {
        let eligible = match &self.common_inputs {
            Some(shared) => !shared.is_empty(),
            None => wallet.highest_used(kind) != Some(index),
        };
        eligible && issued(wallet, kind, index)
    }

    pub(crate) fn check_address(
        &self,
        script: &Script,
        vout: usize,
        snapshot: &BTreeSet<&Script>,
    ) -> Result<()> {
        if snapshot.contains(script) || self.retired.contains(script) {
            return Err(Error::RetiredAddress(vout));
        }
        if self.open_requests.contains(script) {
            return Err(Error::OpenRequest(vout));
        }
        Ok(())
    }

    fn warn(&self, script: &Script, vout: usize, warnings: &mut Vec<Warning>) {
        if self.paid_before.contains(script) {
            warnings.push(Warning::PaidBefore(vout));
        }
        if self.other_drafts.contains(script) {
            warnings.push(Warning::OtherDraft(vout));
        }
    }
}

pub(crate) fn issued(wallet: &DerivationState, kind: KeychainKind, index: u32) -> bool {
    wallet.highest_revealed(kind).max(wallet.highest_used(kind)) >= Some(index)
}

pub(crate) fn snapshot_scripts<'a>(
    wallet: &'a DerivationState,
    coins: &[WalletCoin],
    own: Option<Txid>,
) -> Result<BTreeSet<&'a Script>> {
    crate::inventory(coins)?;
    check_lookahead(wallet, coins)?;
    // Filter coins before collecting scripts. A second payment to the same
    // script still retires it when we recheck our own transaction.
    coins
        .iter()
        .filter(|coin| Some(crate::outpoint(coin.coin).txid) != own)
        .map(|coin| {
            wallet
                .all_derived_scripts()
                .get(&(coin.keychain, coin.index))
                .map(ScriptBuf::as_script)
                .ok_or(Error::Descriptor)
        })
        .collect()
}

// A coin can arrive before sync advances the used cursor on its branch.
pub(crate) fn check_lookahead(wallet: &DerivationState, coins: &[WalletCoin]) -> Result<()> {
    for keychain in [KeychainKind::External, KeychainKind::Internal] {
        let highest = coins
            .iter()
            .filter(|coin| coin.keychain == keychain)
            .map(|coin| coin.index)
            .max()
            .max(wallet.highest_revealed(keychain))
            .max(wallet.highest_used(keychain));
        let Some(index) = highest else { continue };
        let count = wallet.derived_count(keychain);
        if count == 0 || index >= ofw_wallet::MAX_DERIVED_PER_KEYCHAIN {
            return Err(Error::Descriptor);
        }
        if !wallet.descriptor().is_ranged() {
            if index != 0 {
                return Err(Error::Descriptor);
            }
            continue;
        }
        let through = index
            .saturating_add(wallet.gap_limit())
            .min(ofw_wallet::MAX_DERIVED_PER_KEYCHAIN - 1);
        if count <= through {
            return Err(Error::DeriveFurther { keychain, through });
        }
    }
    Ok(())
}
