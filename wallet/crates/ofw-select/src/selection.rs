//! Checked funding and settlement shared by the selection strategies.

use std::collections::BTreeSet;

use crate::weight::Payments;
use crate::{add_money, money, Coin, Error, FeeRate, Recipient};

/// How the selected inputs were found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// The user's explicit picks.
    Manual,
    /// A subset within the cost of making and spending change.
    BranchAndBound,
    /// The first funded prefix by descending effective value.
    LargestFirst,
    /// All eligible coins paid to one recipient.
    SendMax,
}

/// A funded transaction in input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The strategy that produced this selection.
    pub method: Method,
    /// Number of branch-and-bound candidates tested.
    pub search_steps: usize,
    /// Each input appears exactly once.
    pub coins: Vec<Coin>,
    /// Satoshis above the target fee because no change was returned.
    pub extra_fee: u64,
    /// Total sent to recipients, excluding fees and change.
    pub sent: u64,
    /// Total satoshis paid to miners.
    pub fee: u64,
    /// Final transaction weight including change when present.
    pub weight: u64,
    pub(crate) change: Option<u64>,
}

impl Selection {
    /// The P2TR change amount, if an output was added.
    pub fn change(&self) -> Option<u64> {
        self.change
    }
}

/// Spends exactly the selected inputs in order, including small or unconfirmed picks.
/// Frozen inputs require a separate user action. Returns every frozen outpoint together.
pub fn manual(
    picked: &[Coin],
    recipients: &[Recipient],
    rate: FeeRate,
) -> Result<Selection, Error> {
    let frozen: Vec<_> = picked
        .iter()
        .filter(|coin| coin.frozen)
        .map(|coin| coin.outpoint)
        .collect();
    if !frozen.is_empty() {
        return Err(Error::Frozen(frozen));
    }
    let total = validate(picked)?;
    let target = Target::new(recipients, rate)?;
    target.settle(picked, total, Method::Manual)
}

pub(crate) fn validate(coins: &[Coin]) -> Result<u64, Error> {
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for coin in coins {
        if !seen.insert(coin.outpoint) {
            return Err(Error::Duplicate(coin.outpoint));
        }
        total = add_money(total, money(coin.value)?)?;
    }
    Ok(total)
}

pub(crate) struct Target {
    pub(crate) payments: Payments,
    pub(crate) rate: FeeRate,
}

impl Target {
    pub(crate) fn new(recipients: &[Recipient], rate: FeeRate) -> Result<Self, Error> {
        if recipients.is_empty() {
            return Err(Error::NoRecipients);
        }
        let payments = Payments::new(recipients)?;
        crate::dust::check(recipients)?;
        Ok(Self { payments, rate })
    }

    pub(crate) fn quote(&self, count: usize, change: bool) -> Result<(u64, u64), Error> {
        let inputs = u64::try_from(count.max(1)).map_err(|_| Error::Overflow)?;
        let weight = self.payments.weight(inputs, change)?;
        Ok((weight, self.rate.fee_for_weight(weight)?))
    }

    pub(crate) fn needed(&self, count: usize) -> Result<u64, Error> {
        add_money(self.payments.amount, self.quote(count, false)?.1)
    }

    pub(crate) fn ensure_funded(&self, count: usize, total: u64) -> Result<(), Error> {
        let required = self.needed(count)?;
        if total < required {
            let shortfall = required.checked_sub(total).ok_or(Error::Overflow)?;
            return Err(Error::Insufficient { shortfall });
        }
        Ok(())
    }

    pub(crate) fn change(&self, count: usize, total: u64) -> Result<Option<u64>, Error> {
        self.ensure_funded(count, total)?;
        let budget = total
            .checked_sub(self.payments.amount)
            .ok_or(Error::Overflow)?;
        let change_fee = self.quote(count, true)?.1;
        // A failed subtraction here means the extra output itself is unaffordable.
        Ok(budget
            .checked_sub(change_fee)
            .filter(|&amount| amount >= crate::P2TR_DUST))
    }

    pub(crate) fn settle(
        &self,
        coins: &[Coin],
        total: u64,
        method: Method,
    ) -> Result<Selection, Error> {
        let change = self.change(coins.len(), total)?;
        let (weight, minimum) = self.quote(coins.len(), change.is_some())?;
        let fee = total
            .checked_sub(self.payments.amount)
            .and_then(|budget| budget.checked_sub(change.unwrap_or_default()))
            .ok_or(Error::Overflow)?;
        let extra_fee = fee.checked_sub(minimum).ok_or(Error::Overflow)?;
        Ok(Selection {
            sent: self.payments.amount,
            method,
            search_steps: 0,
            coins: coins.to_vec(),
            weight,
            fee,
            change,
            extra_fee,
        })
    }
}
