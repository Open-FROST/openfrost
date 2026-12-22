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
        let mut warnings = Vec::new();
        let mut found_change = false;
        for (vout, out) in tx.output.iter().enumerate() {
            let script = &out.script_pubkey;
            self.history.check(script, vout, &mut warnings)?;
            if let Some((KeychainKind::Internal, index)) = self.wallet.locate_script(script) {
                if found_change || !self.reserved(index, script) {
                    return Err(Error::Change);
                }
                found_change = true;
            }
            if counts.get(script).is_some_and(|&n| n > 1) && self.is_address(script) {
                warnings.push(Warning::DuplicatePayment(vout));
            }
        }
        if self.change.is_some() != found_change {
            return Err(Error::Change);
        }
        Ok(warnings)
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
