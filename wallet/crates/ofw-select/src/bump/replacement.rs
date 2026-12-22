//! Replacement fees cover every eviction and strictly beat each fee rate.

mod top_up;

use super::funding::Funding;
use super::{Bump, BumpError, BumpKind, EffectiveRate, TxFee};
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

// Core 30.0 scales legacy operations by four before applying its size floor.
const BYTES_PER_SIGOP: u64 = 20;
const MAX_STANDARD_SIGOP_COST: u64 = 16_000;

/// Each evicted descendant carries the policy size from its mempool entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descendant {
    /// The signed weight and fee of this descendant.
    pub tx: TxFee,
    /// The node accounts for signature operations as well as serialized weight.
    pub vbytes: u64,
}

impl Descendant {
    fn rate(self) -> Result<u64, BumpError> {
        self.tx.validate()?;
        if !(self.tx.vbytes()..=MAX_STANDARD_TX_WEIGHT / WU_PER_BYTE).contains(&self.vbytes) {
            return Err(BumpError::InvalidDescendantSize);
        }
        Ok(super::result::sat_per_kvb(self.tx.fee, self.vbytes)?)
    }
}

/// The wallet supplies its original unconfirmed payment without the optional change output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Original<'a> {
    /// The replacement retains every original input in order.
    pub inputs: &'a [Coin],
    /// These payments exclude the wallet's own change.
    pub recipients: &'a [Recipient],
    /// Sum legacy sigops in the actual recipient scripts before witness scaling.
    /// Count CHECKMULTISIG as 20. Native witness outputs contribute zero.
    pub recipient_sigops: u64,
    /// The original fee and weight include any change output.
    pub tx: TxFee,
}

impl Original<'_> {
    fn sigop_weight(&self) -> Result<u64, BumpError> {
        // Key-path inputs have empty scriptSigs. Taproot change adds no legacy sigops.
        self.recipient_sigops
            .checked_mul(WU_PER_BYTE)
            .filter(|&cost| cost <= MAX_STANDARD_SIGOP_COST)
            .and_then(|cost| cost.checked_mul(BYTES_PER_SIGOP))
            .ok_or(BumpError::InvalidOriginal)
    }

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
        crate::weight::check_minimum(self.inputs.len(), self.tx.weight)?;
        Ok(())
    }
}

/// This function replaces the wallet's payment and draws on its change first.
/// Supply each evicted descendant once. Additional inputs must have confirmations.
/// The caller supplies the node's incremental relay rate and checks live policy separately.
pub fn rbf(
    original: Original<'_>,
    descendants: &[Descendant],
    available: &[Coin],
    target: FeeRate,
    incremental: FeeRate,
) -> Result<Bump, BumpError> {
    let policy = Replacement::new(original, descendants, target, incremental)?;
    let payment = Target::new(original.recipients, target)?;
    payment.quote(original.inputs.len(), false)?;
    let cost = policy.cost(KEY_PATH_INPUT_WEIGHT)?;
    let mut funds = Funding::new(original.inputs, available, cost, 0)?;
    original.check(&payment.payments, funds.total)?;
    let plan = top_up::choose(&policy, &payment, &mut funds, cost)?;
    let outputs = Output::list(original.recipients, plan.change);
    let size = policy.adjusted_weight(plan.tx.weight).div_ceil(WU_PER_BYTE);
    let rate = EffectiveRate::new(plan.tx.fee, size)?;
    funds.finish(
        outputs,
        plan.tx,
        plan.extra_fee,
        BumpKind::Replacement,
        rate,
    )
}

struct Replacement {
    evicted: u64,
    original_fee: u64,
    original_weight: u64,
    sigop_weight: u64,
    rate: u64,
    incremental: FeeRate,
}

impl Replacement {
    fn new(
        original: Original<'_>,
        descendants: &[Descendant],
        target: FeeRate,
        incremental: FeeRate,
    ) -> Result<Self, BumpError> {
        let count = descendants.len().checked_add(1).ok_or(Error::Overflow)?;
        if count > MAX_EVICTIONS {
            return Err(BumpError::TooManyEvictions { count });
        }
        original.tx.validate()?;
        let sigop_weight = original.sigop_weight()?;
        let original_weight = original.tx.weight.max(sigop_weight);
        let (evicted, highest) = eviction_rates(original.tx.fee, original_weight, descendants)?;
        // The next whole sat/kvB also beats every exact fee/vsize ratio.
        let strict = highest.checked_add(1).ok_or(Error::Overflow)?;
        let rate = strict
            .max(target.sat_per_kvb())
            .max(incremental.sat_per_kvb());
        Ok(Self {
            evicted,
            original_fee: original.tx.fee,
            original_weight,
            sigop_weight,
            rate,
            incremental,
        })
    }

    fn adjusted_weight(&self, weight: u64) -> u64 {
        weight.max(self.sigop_weight)
    }

    fn rate_fee(&self, weight: u64) -> Result<u128, Error> {
        let size = weight.div_ceil(WU_PER_BYTE);
        Ok(product(self.rate, size)?.div_ceil(VBYTES_PER_KVB))
    }

    // Fixed eviction fees are paid once. Only rate-dependent charges scale with an input.
    fn cost(&self, weight: u64) -> Result<u64, Error> {
        let direct = product(self.original_fee, weight)?.div_ceil(self.original_weight.into());
        u64::try_from(self.rate_fee(weight)?.max(direct)).map_err(|_| Error::Overflow)
    }

    fn fee(&self, weight: u64) -> Result<u64, Error> {
        let weight = self.adjusted_weight(weight);
        let absolute = add_money(self.evicted, self.incremental.fee_for_weight(weight)?)?;
        // For the direct key-path conflict, also compare unrounded weights.
        let direct = product(self.original_fee, weight)?
            .checked_div(self.original_weight.into())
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
}

fn eviction_rates(
    fee: u64,
    weight: u64,
    descendants: &[Descendant],
) -> Result<(u64, u64), BumpError> {
    let size = weight.div_ceil(WU_PER_BYTE);
    let mut highest = super::result::sat_per_kvb(fee, size)?;
    let mut evicted = fee;
    for descendant in descendants {
        highest = highest.max(descendant.rate()?);
        evicted = add_money(evicted, descendant.tx.fee)?;
    }
    Ok((evicted, highest))
}

fn product(fee: u64, size: u64) -> Result<u128, Error> {
    u128::from(fee)
        .checked_mul(size.into())
        .ok_or(Error::Overflow)
}
