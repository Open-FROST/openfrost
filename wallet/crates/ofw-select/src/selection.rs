//! Checked funding and settlement shared by the selection strategies.

use std::collections::BTreeSet;

use crate::weight::Payments;
use crate::{add_money, money, Coin, Error, FeeRate, Recipient};

/// A funded transaction in input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// Each input appears exactly once.
    pub coins: Vec<Coin>,
    /// Total satoshis paid to miners.
    pub fee: u64,
    /// Final transaction weight including change when present.
    pub weight: u64,
    change: Option<u64>,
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
    target.settle(picked, total)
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
        Ok(Self {
            payments: Payments::new(recipients)?,
            rate,
        })
    }

    pub(crate) fn quote(&self, count: usize, change: bool) -> Result<(u64, u64), Error> {
        let inputs = u64::try_from(count.max(1)).map_err(|_| Error::Overflow)?;
        let weight = self.payments.weight(inputs, change)?;
        Ok((weight, self.rate.fee_for_weight(weight)?))
    }

    pub(crate) fn needed(&self, count: usize) -> Result<u64, Error> {
        add_money(self.payments.amount, self.quote(count, false)?.1)
    }

    pub(crate) fn settle(&self, coins: &[Coin], total: u64) -> Result<Selection, Error> {
        let required = self.needed(coins.len())?;
        if total < required {
            let shortfall = required.checked_sub(total).ok_or(Error::Overflow)?;
            return Err(Error::Insufficient { shortfall });
        }
        let budget = total
            .checked_sub(self.payments.amount)
            .ok_or(Error::Overflow)?;
        let (weight, fee) = self.quote(coins.len(), true)?;
        let (weight, fee, change) = if budget > fee {
            (
                weight,
                fee,
                Some(budget.checked_sub(fee).ok_or(Error::Overflow)?),
            )
        } else {
            (self.quote(coins.len(), false)?.0, budget, None)
        };
        Ok(Selection {
            coins: coins.to_vec(),
            weight,
            fee,
            change,
        })
    }
}
