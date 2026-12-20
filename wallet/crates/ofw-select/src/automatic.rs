//! Automatic selection tries branch-and-bound before taking the largest coins first.

use crate::selection::{validate, Target};
use crate::{
    add_money, search, Coin, Error, FeeRate, Method, Recipient, Selection, KEY_PATH_INPUT_WEIGHT,
};
use std::cmp::Reverse;

/// The policy controls which confirmation states the selector accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// The selector skips coins without confirmations.
    ConfirmedOnly,
    /// The selector also considers unconfirmed outputs.
    IncludeUnconfirmed,
}

/// The selector tries a changeless match before looking for spendable change.
/// The selector excludes frozen coins and inputs worth at most their own fee.
pub fn automatic(
    coins: &[Coin],
    recipients: &[Recipient],
    rate: FeeRate,
    policy: Policy,
) -> Result<Selection, Error> {
    let target = Target::new(recipients, rate)?;
    let pool = eligible(coins, rate, policy)?;
    let (matched, steps) = search::find(&pool, &target)?;
    let mut result = if let Some(picks) = matched {
        let total = total_value(&picks)?;
        target.settle(&picks, total, Method::BranchAndBound)?
    } else {
        largest_first(&pool, &target, 0, target.needed(1)?)?
    };
    result.search_steps = steps;
    Ok(result)
}

pub(crate) fn eligible(coins: &[Coin], rate: FeeRate, policy: Policy) -> Result<Vec<Coin>, Error> {
    validate(coins)?;
    let fee = rate.fee_for_weight(KEY_PATH_INPUT_WEIGHT)?;
    Ok(eligible_above(coins, fee, policy))
}

pub(crate) fn eligible_above(coins: &[Coin], fee: u64, policy: Policy) -> Vec<Coin> {
    let mut pool: Vec<_> = coins
        .iter()
        .copied()
        .filter(|c| !c.frozen && c.value > fee)
        .filter(|c| c.confirmed || policy == Policy::IncludeUnconfirmed)
        .collect();
    // Every key-path input costs the same. Face and effective value order coincide.
    pool.sort_unstable_by_key(|c| (Reverse(c.value), c.outpoint));
    pool
}

pub(crate) fn total_value(coins: &[Coin]) -> Result<u64, Error> {
    coins
        .iter()
        .try_fold(0, |total, c| add_money(total, c.value))
}

pub(crate) trait PrefixGoal {
    type Output;

    fn needed(&self, count: usize) -> Result<u64, Error>;
    fn covers_cost(&self, count: usize, total: u64) -> Result<bool, Error>;
    fn accept(
        &self,
        pool: &[Coin],
        count: usize,
        total: u64,
        required: u64,
    ) -> Result<Self::Output, Error>;
}

// Only a funded prefix can explain a size failure. Preserve earlier fee
// rejections and the best in-bounds gap across speculative additions.
pub(crate) fn largest_first<G: PrefixGoal>(
    pool: &[Coin],
    target: &G,
    mut total: u64,
    mut shortfall: u64,
) -> Result<G::Output, Error> {
    let mut rejected = None;
    for (index, coin) in pool.iter().enumerate() {
        total = add_money(total, coin.value)?;
        let count = index.checked_add(1).ok_or(Error::Overflow)?;
        let required = match target.needed(count) {
            Err(Error::AmountOutOfRange) => break,
            Err(Error::TooLarge) if rejected.is_some() => break,
            Err(Error::TooLarge) if !target.covers_cost(count, total)? => continue,
            result => result?,
        };
        if total < required {
            shortfall = shortfall.min(required.checked_sub(total).ok_or(Error::Overflow)?);
            continue;
        }
        match target.accept(pool, count, total, required) {
            Err(Error::TooLarge) if rejected.is_some() => break,
            Err(Error::TooSmall) if count < pool.len() => continue,
            Err(err @ Error::ExcessFee { .. }) => rejected.get_or_insert(err),
            result => return result,
        };
    }
    Err(rejected.unwrap_or(Error::Insufficient { shortfall }))
}

impl PrefixGoal for Target<'_> {
    type Output = Selection;

    fn needed(&self, count: usize) -> Result<u64, Error> {
        self.needed(count)
    }

    fn covers_cost(&self, count: usize, total: u64) -> Result<bool, Error> {
        self.covers_cost(count, total)
    }

    fn accept(
        &self,
        pool: &[Coin],
        count: usize,
        total: u64,
        required: u64,
    ) -> Result<Selection, Error> {
        let extra_fee = total.checked_sub(required).ok_or(Error::Overflow)?;
        let change_cost = self.change_cost()?;
        if self.change(count, total)?.is_none() && extra_fee > change_cost {
            return Err(Error::ExcessFee {
                extra_fee,
                change_cost,
            });
        }
        self.settle(&pool[..count], total, Method::LargestFirst)
    }
}
