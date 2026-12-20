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
        largest_first(&pool, &target)?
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

fn largest_first(pool: &[Coin], target: &Target) -> Result<Selection, Error> {
    let change_cost = target.change_cost()?;
    let mut shortfall = target.needed(1)?;
    let mut total = 0;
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
        let Some(extra_fee) = total.checked_sub(required) else {
            // A wider input count can raise the fee by more than the last coin adds.
            shortfall = shortfall.min(required.checked_sub(total).ok_or(Error::Overflow)?);
            continue;
        };
        match try_prefix(&pool[..count], target, total, extra_fee, change_cost) {
            Err(Error::TooLarge) if rejected.is_some() => break,
            Err(Error::TooSmall) if count < pool.len() => continue,
            Err(err @ Error::ExcessFee { .. }) => rejected.get_or_insert(err),
            result => return result,
        };
    }
    Err(rejected.unwrap_or(Error::Insufficient { shortfall }))
}

fn try_prefix(
    coins: &[Coin],
    target: &Target,
    total: u64,
    extra_fee: u64,
    change_cost: u64,
) -> Result<Selection, Error> {
    if target.change(coins.len(), total)?.is_none() && extra_fee > change_cost {
        return Err(Error::ExcessFee {
            extra_fee,
            change_cost,
        });
    }
    target.settle(coins, total, Method::LargestFirst)
}
