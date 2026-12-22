use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Address, Script, ScriptBuf, Transaction};
use ofw_wallet::{DerivationState, KeychainKind};

use crate::{Error, Import, Result, Warning};

/// Current wallet records keyed by decoded scriptPubKey, independent of labels.
/// Supply the complete sets for this draft, including spent and evicted payments.
#[derive(Default)]
pub struct AddressHistory {
    /// Wallet addresses that have received a payment.
    pub retired: BTreeSet<ScriptBuf>,
    /// Wallet addresses reserved by open payment requests.
    pub open_requests: BTreeSet<ScriptBuf>,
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
    /// draft. Cancellation burns the index. Retain the reservation for rechecks.
    pub fn reserve(wallet: &mut DerivationState) -> Result<Self> {
        let (index, _, script) = wallet
            .reveal_next(KeychainKind::Internal)
            .map_err(|_| Error::Change)?;
        Ok(Self { index, script })
    }

    /// Pass this index to [`crate::build`] for the same draft.
    pub fn index(&self) -> u32 {
        self.index
    }
}

impl Import<'_> {
    /// Recheck the address rules with current records before signing or raw
    /// broadcast. Show the returned warnings. This checks only the outputs.
    pub fn check_outputs(&self, tx: &Transaction) -> Result<Vec<Warning>> {
        let mut counts = BTreeMap::new();
        for out in &tx.output {
            *counts.entry(&out.script_pubkey).or_insert(0usize) += 1;
        }
        let spent = self.spent_scripts(tx)?;
        let mut warnings = Vec::new();
        let mut found_change = false;
        for (vout, out) in tx.output.iter().enumerate() {
            let script = &out.script_pubkey;
            if spent.contains(script) {
                return Err(Error::RetiredAddress(vout));
            }
            self.history.check(script, vout, &mut warnings)?;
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

    // The spent coin itself proves prior use even before sync updates history.
    fn spent_scripts(&self, tx: &Transaction) -> Result<BTreeSet<ScriptBuf>> {
        let points: BTreeSet<_> = tx.input.iter().map(|i| i.previous_output).collect();
        self.coins
            .iter()
            .filter(|c| points.contains(&crate::outpoint(c.coin)))
            .map(|c| {
                self.wallet
                    .script_at(c.keychain, c.index)
                    .map_err(|_| Error::Descriptor)
            })
            .collect()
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
                let reserved = self.history.reserved_receives.contains(&index);
                if duplicate || (issued(self.wallet, kind, index) && !reserved) {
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
                .wallet
                .highest_revealed(KeychainKind::Internal)
                .is_some_and(|last| index <= last)
    }
}

impl AddressHistory {
    fn check(&self, script: &Script, vout: usize, warnings: &mut Vec<Warning>) -> Result<()> {
        if self.retired.contains(script) {
            return Err(Error::RetiredAddress(vout));
        }
        if self.open_requests.contains(script) {
            return Err(Error::OpenRequest(vout));
        }
        if self.paid_before.contains(script) {
            warnings.push(Warning::PaidBefore(vout));
        }
        if self.other_drafts.contains(script) {
            warnings.push(Warning::OtherDraft(vout));
        }
        Ok(())
    }
}

fn issued(wallet: &DerivationState, kind: KeychainKind, index: u32) -> bool {
    wallet.highest_revealed(kind).max(wallet.highest_used(kind)) >= Some(index)
}
