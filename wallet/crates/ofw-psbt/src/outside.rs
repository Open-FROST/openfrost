use bitcoin::{absolute::LockTime, Transaction};
use ofw_wallet::{
    DerivationState, KeychainKind,
    KeychainKind::{External, Internal},
};

use crate::{
    addresses::{issued, snapshot_scripts},
    wire, AddressHistory, ChangeReservation, Error, Import, Result, Reviewed, WalletCoin, Warning,
};

/// First review of a new payment from another app. Persist the updated
/// issuance record before releasing the draft. Use [`Import`] for rechecks.
pub struct Outside<'a> {
    /// Current wallet with issuance cursors and gap lookahead restored.
    pub wallet: &'a mut DerivationState,
    /// Current history with no reservations for this new payment yet.
    pub history: &'a mut AddressHistory,
    /// Same snapshot as [`Import::coins`].
    pub coins: &'a [WalletCoin],
    /// Expected PSBT lock time.
    pub lock_time: LockTime,
}

impl Outside<'_> {
    /// Review a new binary PSBT and reserve its wallet outputs on success.
    pub fn parse(&mut self, bytes: &[u8]) -> Result<Reviewed> {
        let psbt = wire::decode(bytes)?;
        let pending = self.stage(&psbt.unsigned_tx)?;
        self.accept(pending, |reader| reader.review(psbt))
    }

    /// Review strict padded base64 and reserve the same outputs as [`Self::parse`].
    pub fn parse_base64(&mut self, text: &str) -> Result<Reviewed> {
        self.parse(&wire::clipboard(text)?)
    }

    /// Check the structure and addresses of a decoded raw transaction and
    /// reserve its wallet outputs. The caller verifies inputs and relay policy.
    pub fn check_outputs(&mut self, tx: &Transaction) -> Result<Vec<Warning>> {
        crate::output_total(tx)?;
        let pending = self.stage(tx)?;
        self.accept(pending, |reader| reader.check_outputs(tx))
    }

    fn stage(&self, tx: &Transaction) -> Result<Pending> {
        if self.history.reserved_change.is_some()
            || !self.history.reserved_receives.is_empty()
            || self.history.common_inputs.is_some()
        {
            return Err(Error::Change);
        }
        let retired = snapshot_scripts(self.wallet, self.coins, None)?;
        let mut history = self.history.clone();
        for (vout, out) in tx.output.iter().enumerate() {
            let Some((kind, index)) = self.wallet.locate_script(&out.script_pubkey) else {
                continue;
            };
            history.check_address(&out.script_pubkey, vout, &retired)?;
            if issued(self.wallet, kind, index) {
                return Err(Error::ReusedAddress(vout));
            }
            match kind {
                Internal if history.reserved_change.is_some() => return Err(Error::Change),
                Internal => history.reserved_change = Some(index),
                External => {
                    if !history.reserved_receives.insert(index) {
                        return Err(Error::ReusedAddress(vout));
                    }
                }
            }
        }
        Pending::new(self.wallet, history, tx)
    }

    // Publish both advances together only after all checks, including signatures.
    fn accept<T>(
        &mut self,
        pending: Pending,
        check: impl FnOnce(Import<'_>) -> Result<T>,
    ) -> Result<T> {
        let value = check(Import {
            wallet: &pending.wallet,
            history: &pending.history,
            change: pending.change.as_ref(),
            coins: self.coins,
            lock_time: self.lock_time,
        })?;
        *self.wallet = pending.wallet;
        *self.history = pending.history;
        Ok(value)
    }
}

struct Pending {
    wallet: DerivationState,
    history: AddressHistory,
    change: Option<ChangeReservation>,
}

impl Pending {
    fn new(original: &DerivationState, history: AddressHistory, tx: &Transaction) -> Result<Self> {
        let mut wallet = original.clone();
        if let Some(&last) = history.reserved_receives.last() {
            reveal_through(&mut wallet, External, last)?;
        }
        let change = if let Some(last) = history.reserved_change {
            reveal_through(&mut wallet, Internal, last)?;
            Some(ChangeReservation::restore(&wallet, &history)?)
        } else {
            None
        };
        // Extending a gap can uncover another output. Do not accept it without
        // a reservation or let one packet drive repeated lookahead extensions.
        for output in &tx.output {
            let script = &output.script_pubkey;
            if wallet.locate_script(script) != original.locate_script(script) {
                return Err(Error::Change);
            }
        }
        Ok(Self {
            wallet,
            history,
            change,
        })
    }
}

fn reveal_through(wallet: &mut DerivationState, kind: KeychainKind, last: u32) -> Result<()> {
    while wallet.highest_revealed(kind) < Some(last) {
        wallet.reveal_next(kind).map_err(|_| Error::Change)?;
    }
    Ok(())
}
