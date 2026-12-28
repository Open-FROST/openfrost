mod inputs;
mod outputs;
mod weight;

use bitcoin::absolute::LockTime;
use bitcoin::{transaction::Version, Psbt, Sequence, Transaction};

use crate::{add, keys::Keys, wire, Error, Import, Result, Review, Reviewed, Warning};
use ofw_select::HIGH_FEE_PERCENT;

impl Import<'_> {
    /// Read a binary PSBT with no trailing data and check it for review.
    pub fn parse(&self, bytes: &[u8]) -> Result<Reviewed> {
        self.review(wire::decode(bytes)?)
    }

    pub(crate) fn review(&self, psbt: Psbt) -> Result<Reviewed> {
        let network = self.wallet.descriptor().network().to_network_kind();
        if psbt.xpub.keys().any(|xpub| xpub.network != network) {
            return Err(Error::Network);
        }
        let spent = crate::output_total(&psbt.unsigned_tx)?;
        let keys = Keys::new(self.wallet.descriptor())?;
        let mut review = Review::default();
        review.settings(&psbt, self.lock_time);
        crate::inventory(self.coins)?;
        crate::addresses::check_lookahead(self.wallet, self.coins)?;
        let prevouts = review.inputs(&psbt, &keys, self)?;
        let total = prevouts
            .iter()
            .try_fold(0, |sum, prev| add(sum, prev.value.to_sat()))?;
        review.fee = total.checked_sub(spent).ok_or(Error::Amount)?;
        let tx = tx_with_final_script_sigs(&psbt);
        review.warnings.extend(self.check_outputs(&tx)?);
        review.outputs(&psbt, &keys, self)?;
        review.rate(&psbt, &prevouts)?;
        let reviewed = Reviewed {
            psbt,
            review,
            prevouts,
        };
        reviewed.verify_signatures(&reviewed.psbt.inputs)?;
        Ok(reviewed)
    }

    /// Read strict padded base64 with no whitespace.
    pub fn parse_base64(&self, text: &str) -> Result<Reviewed> {
        self.parse(&wire::clipboard(text)?)
    }
}

fn tx_with_final_script_sigs(psbt: &Psbt) -> Transaction {
    let mut tx = psbt.unsigned_tx.clone();
    for (input, map) in tx.input.iter_mut().zip(&psbt.inputs) {
        if let Some(script_sig) = &map.final_script_sig {
            input.script_sig = script_sig.clone();
        }
    }
    tx
}

impl Review {
    fn settings(&mut self, p: &Psbt, expected: LockTime) {
        let tx = &p.unsigned_tx;
        let count = p.unknown.len() + p.proprietary.len() + p.xpub.len();
        if count > 0 {
            self.warnings.push(Warning::ExtraGlobals(count));
        }
        if tx.version != Version::TWO {
            self.warnings.push(Warning::Version(tx.version.0));
        }
        if tx.lock_time != expected {
            self.warnings.push(Warning::LockTime(tx.lock_time));
        }
        for (vin, input) in tx.input.iter().enumerate() {
            if input.sequence != Sequence::ENABLE_RBF_NO_LOCKTIME {
                self.warnings.push(Warning::Sequence(vin, input.sequence));
            }
        }
    }

    fn rate(&mut self, p: &Psbt, prevouts: &[bitcoin::TxOut]) -> Result<()> {
        let mut tx = p.unsigned_tx.clone();
        for (input, map) in tx.input.iter_mut().zip(&p.inputs) {
            input.script_sig = map.final_script_sig.clone().unwrap_or_default();
            input.witness = map.final_script_witness.clone().unwrap_or_default();
        }
        for &vin in &self.owned_inputs {
            let input = tx.input.get_mut(vin).ok_or(Error::WalletInput(vin))?;
            input.witness.push([0; crate::SIGNATURE_BYTES]);
        }
        // Include final fields in structural checks only. Their size is untrusted.
        let signed = ofw_wallet::verify_raw_tx(&bitcoin::consensus::serialize(&tx), None)
            .map_err(|_| Error::Transaction)?;
        self.vbytes = if self.owned_inputs.len() == p.inputs.len() {
            signed.vsize()
        } else {
            if self.owned_inputs.is_empty() {
                self.warnings.push(Warning::UnverifiedFee);
            }
            self.warnings.push(Warning::OtherInputsNotChecked);
            self.warnings.push(Warning::EstimatedRate);
            weight::estimated_vbytes(&p.unsigned_tx, prevouts)?
        };
        self.check_fee()
    }

    fn check_fee(&mut self) -> Result<()> {
        const VBYTES_PER_KVB: u64 = 1000;
        const PERCENT: u64 = 100;
        self.fee_rate_sat_per_kvb = self
            .fee
            .checked_mul(VBYTES_PER_KVB)
            .and_then(|amount| amount.checked_div(self.vbytes))
            .ok_or(Error::Amount)?;
        let sent = match (self.recipients.as_slice(), &self.change) {
            ([], Some(change)) => change.payment.output.value.to_sat(),
            (payments, _) => payments
                .iter()
                .try_fold(0, |sum, p| add(sum, p.output.value.to_sat()))?,
        };
        if self.fee * PERCENT > sent * HIGH_FEE_PERCENT {
            self.warnings.push(Warning::HighFee);
        }
        Ok(())
    }
}
