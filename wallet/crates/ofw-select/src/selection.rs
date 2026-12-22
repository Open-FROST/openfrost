//! All selection methods share the funding and settlement checks.

use std::collections::BTreeSet;

use crate::weight::Payments;
use crate::{add_money, money, Coin, Error, FeeRate, Flags, Method, Output, Recipient, Selection};

/// Manual selection uses the picks in order, including small or unconfirmed coins.
/// The caller must unfreeze each frozen pick. The error lists all frozen outpoints.
pub fn manual(
    picked: &[Coin],
    recipients: &[Recipient],
    rate: FeeRate,
) -> Result<Selection, Error> {
    let total = validate(picked)?;
    let target = Target::new(recipients, rate)?;
    let frozen: Vec<_> = picked
        .iter()
        .filter(|coin| coin.frozen)
        .map(|coin| coin.outpoint)
        .collect();
    if !frozen.is_empty() {
        // A valid shortfall still needs the frozen list. Invalid totals and
        // invalid transaction sizes must never offer an unfreeze action.
        let count = picked.len();
        if total >= target.needed(count)? && target.change(count, total)?.is_some() {
            target.quote(count, true)?;
        }
        return Err(Error::Frozen(frozen));
    }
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

pub(crate) struct Target<'a> {
    recipients: &'a [Recipient],
    pub(crate) payments: Payments,
    pub(crate) rate: FeeRate,
}

impl<'a> Target<'a> {
    pub(crate) fn new(recipients: &'a [Recipient], rate: FeeRate) -> Result<Self, Error> {
        if recipients.is_empty() {
            return Err(Error::NoRecipients);
        }
        let payments = Payments::new(recipients)?;
        crate::dust::check(recipients)?;
        Ok(Self {
            payments,
            rate,
            recipients,
        })
    }

    fn weight(&self, count: usize, change: bool) -> Result<u64, Error> {
        let inputs = u64::try_from(count.max(1)).map_err(|_| Error::Overflow)?;
        self.payments.weight(inputs, change)
    }

    pub(crate) fn quote(&self, count: usize, change: bool) -> Result<(u64, u64), Error> {
        let weight = self.weight(count, change)?;
        if weight > crate::MAX_STANDARD_TX_WEIGHT {
            return Err(Error::TooLarge);
        }
        Ok((weight, self.rate.fee_for_weight(weight)?))
    }

    pub(crate) fn needed(&self, count: usize) -> Result<u64, Error> {
        add_money(self.payments.amount, self.quote(count, false)?.1)
    }

    // An overweight prefix explains failure only if the coins could pay its full fee.
    pub(crate) fn covers_cost(&self, count: usize, total: u64) -> Result<bool, Error> {
        let Some(budget) = total.checked_sub(self.payments.amount) else {
            return Ok(false);
        };
        match self.rate.fee_for_weight(self.weight(count, false)?) {
            Ok(fee) => Ok(budget >= fee),
            Err(Error::AmountOutOfRange) => Ok(false),
            Err(err) => Err(err),
        }
    }

    pub(crate) fn search_floor(&self, count: usize) -> Result<Option<u64>, Error> {
        // Fees cannot fall as the count increases. Drop only this branch.
        match self.needed(count) {
            Err(Error::AmountOutOfRange | Error::TooLarge) => Ok(None),
            result => result.map(Some),
        }
    }

    pub(crate) fn ensure_funded(&self, count: usize, total: u64) -> Result<(), Error> {
        let required = self.needed(count)?;
        if total < required {
            let shortfall = required.checked_sub(total).ok_or(Error::Overflow)?;
            return Err(Error::Insufficient { shortfall });
        }
        Ok(())
    }

    pub(crate) fn change_cost(&self) -> Result<u64, Error> {
        // The output count can widen. Price only the extra bytes and a future input.
        let change_weight = self
            .payments
            .weight(1, true)?
            .checked_sub(self.payments.weight(1, false)?)
            .ok_or(Error::Overflow)?;
        add_money(
            self.rate.fee_for_weight(change_weight)?,
            self.rate.fee_for_weight(crate::KEY_PATH_INPUT_WEIGHT)?,
        )
    }

    pub(crate) fn change(&self, count: usize, total: u64) -> Result<Option<u64>, Error> {
        self.ensure_funded(count, total)?;
        let budget = total
            .checked_sub(self.payments.amount)
            .ok_or(Error::Overflow)?;
        // Price the optional output first. Settlement must refuse overweight
        // spendable change instead of converting its value into a fee.
        let change = match self.rate.fee_for_weight(self.weight(count, true)?) {
            Ok(fee) => budget
                .checked_sub(fee)
                .filter(|&amount| amount >= crate::P2TR_DUST),
            // No valid input total could cover this optional output.
            Err(Error::AmountOutOfRange) => None,
            Err(err) => return Err(err),
        };
        // A change output can bring a short payment up to the relay minimum.
        crate::weight::check_minimum(count, self.weight(count, change.is_some())?)?;
        Ok(change)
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
            skipped_inputs: 0,
            coins: coins.to_vec(),
            weight,
            fee,
            extra_fee,
            outputs: Output::list(self.recipients, change),
            flags: Flags::new(fee, extra_fee, self.payments.amount)?,
        })
    }
}
