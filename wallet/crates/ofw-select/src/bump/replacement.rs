//! Replacement fees cover every eviction and strictly beat each fee rate.

use super::funding::Funding;
use super::{Bump, BumpError, TxFee};
use crate::selection::Target;
use crate::weight::{Payments, VBYTES_PER_KVB, WU_PER_BYTE};
use crate::{
    add_money, Coin, Error, FeeRate, Output, Recipient, KEY_PATH_INPUT_WEIGHT, MAX_MONEY,
    MAX_STANDARD_TX_WEIGHT, P2TR_DUST,
};

/// Bitcoin Core 30.0 sets the default incremental relay rate in satoshis per 1,000 vB.
pub const DEFAULT_INCREMENTAL_RELAY_SAT_PER_KVB: u64 = 100;
/// This limit counts the original payment and all descendants that the replacement evicts.
pub const MAX_EVICTIONS: usize = 100;

/// The wallet supplies its original unconfirmed payment without the optional change output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Original<'a> {
    /// The replacement retains every original input in order.
    pub inputs: &'a [Coin],
    /// These payments exclude the wallet's own change.
    pub recipients: &'a [Recipient],
    /// The original fee and weight include any change output.
    pub tx: TxFee,
}

impl Original<'_> {
    fn check(&self, payments: &Payments, total: u64) -> Result<(), BumpError> {
        let change = total
            .checked_sub(payments.amount)
            .and_then(|budget| budget.checked_sub(self.tx.fee))
            .ok_or(BumpError::InvalidOriginal)?;
        let count = u64::try_from(self.inputs.len()).map_err(|_| Error::Overflow)?;
        if self.inputs.is_empty()
            || (change != 0 && change < P2TR_DUST)
            || self.tx.weight != payments.weight(count, change != 0)?
        {
            return Err(BumpError::InvalidOriginal);
        }
        Ok(())
    }
}

/// This function replaces the wallet's payment and draws on its change first.
/// Supply each evicted descendant once. Additional inputs must have confirmations.
/// The caller supplies the node's incremental relay rate and checks live policy separately.
pub fn rbf(
    original: Original<'_>,
    descendants: &[TxFee],
    available: &[Coin],
    target: FeeRate,
    incremental: FeeRate,
) -> Result<Bump, BumpError> {
    let policy = Replacement::new(original.tx, descendants, target, incremental)?;
    let payment = Target::new(original.recipients, target)?;
    payment.quote(original.inputs.len(), false)?;
    let cost = policy.cost(KEY_PATH_INPUT_WEIGHT)?;
    let mut funds = Funding::new(original.inputs, available, cost)?;
    original.check(&payment.payments, funds.total)?;
    loop {
        let (weight, _) = payment.quote(funds.inputs.len(), false)?;
        let minimum = TxFee {
            fee: policy.fee(weight)?,
            weight,
        };
        let required = add_money(payment.payments.amount, minimum.fee)?;
        if funds.total >= required {
            return policy.finish(original.recipients, &payment.payments, funds, minimum);
        }
        let shortfall = required.checked_sub(funds.total).ok_or(Error::Overflow)?;
        if !funds.extend()? {
            return Err(BumpError::NoCoins { shortfall });
        }
    }
}

struct Replacement {
    evicted: u64,
    original: TxFee,
    rate: u64,
    incremental: FeeRate,
}

impl Replacement {
    fn new(
        original: TxFee,
        descendants: &[TxFee],
        target: FeeRate,
        incremental: FeeRate,
    ) -> Result<Self, BumpError> {
        let count = descendants.len().checked_add(1).ok_or(Error::Overflow)?;
        if count > MAX_EVICTIONS {
            return Err(BumpError::TooManyEvictions { count });
        }
        let mut evicted = 0;
        let mut highest = 0;
        for tx in std::iter::once(&original).chain(descendants) {
            tx.validate()?;
            evicted = add_money(evicted, tx.fee)?;
            highest = highest.max(super::result::sat_per_kvb(tx.fee, tx.vbytes())?);
        }
        // The next whole sat/kvB also beats every exact fee/vsize ratio.
        let strict = highest.checked_add(1).ok_or(Error::Overflow)?;
        let rate = strict
            .max(target.sat_per_kvb())
            .max(incremental.sat_per_kvb());
        Ok(Self {
            evicted,
            original,
            rate,
            incremental,
        })
    }

    fn rate_fee(&self, weight: u64) -> Result<u128, Error> {
        let size = weight.div_ceil(WU_PER_BYTE);
        Ok(product(self.rate, size)?.div_ceil(VBYTES_PER_KVB))
    }

    // Fixed eviction fees are paid once. Only rate-dependent charges scale with an input.
    fn cost(&self, weight: u64) -> Result<u64, Error> {
        let direct = product(self.original.fee, weight)?.div_ceil(self.original.weight.into());
        u64::try_from(self.rate_fee(weight)?.max(direct)).map_err(|_| Error::Overflow)
    }

    fn fee(&self, weight: u64) -> Result<u64, Error> {
        let absolute = add_money(self.evicted, self.incremental.fee_for_weight(weight)?)?;
        // For the direct key-path conflict, also compare unrounded weights.
        let direct = product(self.original.fee, weight)?
            .checked_div(self.original.weight.into())
            .and_then(|matched| matched.checked_add(1))
            .ok_or(Error::Overflow)?;
        let floor = self.rate_fee(weight)?.max(direct);
        if floor > u128::from(MAX_MONEY) {
            return Err(Error::AmountOutOfRange);
        }
        Ok(absolute.max(u64::try_from(floor).map_err(|_| Error::Overflow)?))
    }

    fn change(&self, budget: u64, weight: u64) -> Result<Option<u64>, Error> {
        let change = match self.fee(weight) {
            Ok(fee) => budget.checked_sub(fee).filter(|&value| value >= P2TR_DUST),
            Err(Error::AmountOutOfRange) => None,
            Err(err) => return Err(err),
        };
        // A hypothetical output cannot make a changeless replacement too big.
        // If the change is spendable, never silently pay it to miners.
        if change.is_some() && weight > MAX_STANDARD_TX_WEIGHT {
            return Err(Error::TooLarge);
        }
        Ok(change)
    }

    fn finish(
        &self,
        recipients: &[Recipient],
        payments: &Payments,
        mut funds: Funding,
        minimum: TxFee,
    ) -> Result<Bump, BumpError> {
        let count = u64::try_from(funds.inputs.len()).map_err(|_| Error::Overflow)?;
        let full = payments.weight(count, true)?;
        if full > MAX_STANDARD_TX_WEIGHT {
            funds.fit_last(add_money(payments.amount, minimum.fee)?)?;
        }
        let budget = funds
            .total
            .checked_sub(payments.amount)
            .ok_or(Error::Overflow)?;
        let change = self.change(budget, full)?;
        let (weight, fee, extra_fee) = match change {
            Some(value) => (full, budget.checked_sub(value).ok_or(Error::Overflow)?, 0),
            None => {
                let extra = budget.checked_sub(minimum.fee).ok_or(Error::Overflow)?;
                (minimum.weight, budget, extra)
            }
        };
        let outputs = Output::list(recipients, change);
        funds.finish(outputs, TxFee { fee, weight }, extra_fee, None)
    }
}

fn product(fee: u64, size: u64) -> Result<u128, Error> {
    u128::from(fee)
        .checked_mul(size.into())
        .ok_or(Error::Overflow)
}
