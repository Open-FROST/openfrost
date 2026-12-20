mod inputs;
mod outputs;

use bitcoin::absolute::LockTime;
use bitcoin::{transaction::Version, Psbt, Sequence};

use crate::{add, inventory, keys::Keys, wire, Error, Import, Result, Review, Reviewed, Warning};
use ofw_select::HIGH_FEE_PERCENT;

impl Import<'_> {
    /// Read a binary PSBT with no trailing data and check it for review.
    pub fn parse(&self, bytes: &[u8]) -> Result<Reviewed> {
        let psbt = wire::decode(bytes)?;
        let network = self.wallet.network().to_network_kind();
        if psbt.xpub.keys().any(|xpub| xpub.network != network) {
            return Err(Error::Network);
        }
        let spent = crate::output_total(&psbt.unsigned_tx)?;
        let keys = Keys::new(self.wallet)?;
        let mut review = Review::default();
        review.settings(&psbt, self.lock_time);
        let prevouts = review.inputs(&psbt, &keys, &inventory(self.coins)?)?;
        let total = prevouts
            .iter()
            .try_fold(0, |sum, prev| add(sum, prev.value.to_sat()))?;
        review.fee = total.checked_sub(spent).ok_or(Error::Amount)?;
        review.outputs(&psbt, &keys, self.change_index)?;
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
        let mut estimate = false;
        for (vin, ((txin, map), prev)) in
            tx.input.iter_mut().zip(&p.inputs).zip(prevouts).enumerate()
        {
            if crate::spending::complete(map, prev) {
                txin.script_sig = map.final_script_sig.clone().unwrap_or_default();
                txin.witness = map.final_script_witness.clone().unwrap_or_default();
            } else {
                txin.witness.push([0; crate::SIGNATURE_BYTES]);
                estimate |= self.owned_inputs.binary_search(&vin).is_err();
            }
        }
        if estimate {
            self.warnings.push(Warning::EstimatedRate);
        }
        // Catch forbidden base sizes and excess weight before signing.
        self.vbytes = ofw_wallet::verify_raw_tx(&bitcoin::consensus::serialize(&tx), None)
            .map_err(|_| Error::Transaction)?
            .vsize();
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
