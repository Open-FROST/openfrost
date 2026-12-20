//! A bump reports the new transaction separately from the package rate.

use super::funding::Funding;
use super::{BumpError, Parent, TxFee};
use crate::weight::VBYTES_PER_KVB;
use crate::{add_money, Coin, Error, Flags, Output};

/// The caller can distinguish a replacement from a new child transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BumpKind {
    /// The new transaction replaces the original payment.
    Replacement,
    /// The new transaction spends a wallet output from the parent.
    Child,
}

/// The exact fee and virtual size describe the achieved rate without rounding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectiveRate {
    /// This fee covers the replacement alone or both members of the package.
    pub fee: u64,
    /// This size sums the virtual bytes of the same transactions.
    pub vbytes: u64,
    /// This display value rounds the rate down to whole satoshis per 1,000 virtual bytes.
    pub sat_per_kvb: u64,
}

pub(super) fn sat_per_kvb(fee: u64, vbytes: u64) -> Result<u64, Error> {
    let rate = u128::from(fee)
        .checked_mul(VBYTES_PER_KVB)
        .and_then(|scaled| scaled.checked_div(u128::from(vbytes)))
        .ok_or(Error::Overflow)?;
    u64::try_from(rate).map_err(|_| Error::Overflow)
}

impl EffectiveRate {
    fn new(tx: TxFee, parent: Option<Parent>) -> Result<Self, BumpError> {
        let (fee, vbytes) = match parent {
            Some(parent) => (
                add_money(tx.fee, parent.tx.fee)?,
                parent.package_vbytes(tx.weight)?,
            ),
            None => (tx.fee, tx.vbytes()),
        };
        Ok(Self {
            fee,
            vbytes,
            sat_per_kvb: sat_per_kvb(fee, vbytes)?,
        })
    }
}

/// The caller builds the new transaction from these inputs and ordered outputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bump {
    /// This field identifies which transaction the wallet must build.
    pub kind: BumpKind,
    /// Required inputs precede additional wallet coins.
    pub inputs: Vec<Coin>,
    /// This count excludes the original inputs or the required parent coin.
    pub added_inputs: usize,
    /// The transaction keeps recipient order and places any change last.
    pub outputs: Vec<Output>,
    /// The new transaction alone pays this many satoshis in fees.
    pub fee: u64,
    /// The new transaction alone weighs this many weight units.
    pub weight: u64,
    /// Dropping change adds this many satoshis above the required fee.
    pub extra_fee: u64,
    /// The rate covers the replacement alone or the parent and child together.
    pub rate: EffectiveRate,
    /// The warnings compare the new fee with the payment or the child's wallet output.
    pub flags: Flags,
}

impl Funding {
    pub(super) fn finish(
        self,
        outputs: Vec<Output>,
        tx: TxFee,
        extra_fee: u64,
        parent: Option<Parent>,
    ) -> Result<Bump, BumpError> {
        self.check_frozen()?;
        let amount = outputs
            .iter()
            .filter(|out| !out.is_change)
            .try_fold(0, |total, out| add_money(total, out.value))?;
        let kind = if parent.is_some() {
            BumpKind::Child
        } else {
            BumpKind::Replacement
        };
        Ok(Bump {
            kind,
            added_inputs: self.added_inputs()?,
            inputs: self.inputs,
            outputs,
            fee: tx.fee,
            weight: tx.weight,
            extra_fee,
            rate: EffectiveRate::new(tx, parent)?,
            flags: Flags::new(tx.fee, extra_fee, amount)?,
        })
    }
}
