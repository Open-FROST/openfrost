//! Both funding paths must retain the required outpoints, including their order.

use super::BumpError;
use crate::automatic::{eligible_above, total_value};
use crate::selection::validate;
use crate::{add_money, Coin, Error, Policy};
use std::collections::BTreeSet;

pub(super) struct Funding {
    pub inputs: Vec<Coin>,
    pub total: u64,
    remaining: std::vec::IntoIter<Coin>,
    required_count: usize,
}

impl Funding {
    pub fn new(
        required: &[Coin],
        available: &[Coin],
        input_fee: u64,
        parent_fee: u64,
    ) -> Result<Self, BumpError> {
        let total = validate(required)?;
        let available_total = validate(available)?;
        let taken: BTreeSet<_> = required.iter().map(|c| c.outpoint).collect();
        if let Some(coin) = available.iter().find(|coin| taken.contains(&coin.outpoint)) {
            return Err(Error::Duplicate(coin.outpoint).into());
        }
        // The parent's fee is outside the spendable pool. A replacement's
        // original fee is already part of its required inputs.
        add_money(parent_fee, add_money(total, available_total)?)?;
        let pool = eligible_above(available, input_fee, Policy::ConfirmedOnly);
        Ok(Self {
            inputs: required.to_vec(),
            required_count: required.len(),
            total,
            remaining: pool.into_iter(),
        })
    }

    // Only offer to unfreeze a valid payment or a recoverable shortfall.
    pub fn check_frozen(&self) -> Result<(), Error> {
        let frozen: Vec<_> = self
            .inputs
            .iter()
            .filter(|coin| coin.frozen)
            .map(|coin| coin.outpoint)
            .collect();
        if frozen.is_empty() {
            Ok(())
        } else {
            Err(Error::Frozen(frozen))
        }
    }

    pub fn added_inputs(&self) -> Result<usize, Error> {
        self.inputs
            .len()
            .checked_sub(self.required_count)
            .ok_or(Error::Overflow)
    }

    pub fn add_picks(&mut self, picks: &[Coin]) -> Result<(), Error> {
        self.total = add_money(self.total, total_value(picks)?)?;
        self.inputs.extend_from_slice(picks);
        Ok(())
    }

    pub fn remaining(&self) -> &[Coin] {
        self.remaining.as_slice()
    }

    // When only the changeless form fits, use the smallest sufficient last coin.
    // Keep the first outpoint among equal values even at the end of a long pool.
    pub fn fit_last(&mut self, required: u64) -> Result<(), Error> {
        if self.added_inputs()? == 0 {
            return Ok(());
        }
        let last = self.inputs.last_mut().ok_or(Error::Overflow)?;
        let prefix = self.total.checked_sub(last.value).ok_or(Error::Overflow)?;
        let needed = required.saturating_sub(prefix);
        let pool = self.remaining.as_slice();
        let end = pool.partition_point(|coin| coin.value >= needed);
        if let Some(best) = pool[..end].last().filter(|coin| coin.value < last.value) {
            let first = pool.partition_point(|coin| coin.value > best.value);
            *last = pool[first];
            self.total = add_money(prefix, last.value)?;
        }
        Ok(())
    }

    // Each added input changes the policy fee. Reprice the whole candidate
    // after each largest-first pick, including any wider CompactSize count.
    pub fn extend(&mut self) -> Result<bool, Error> {
        let Some(coin) = self.remaining.next() else {
            return Ok(false);
        };
        self.total = add_money(self.total, coin.value)?;
        self.inputs.push(coin);
        Ok(true)
    }
}
