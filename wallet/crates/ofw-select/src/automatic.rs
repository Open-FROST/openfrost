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
    let mut pool: Vec<_> = coins
        .iter()
        .copied()
        .filter(|c| !c.frozen && c.value > fee)
        .filter(|c| c.confirmed || policy == Policy::IncludeUnconfirmed)
        .collect();
    // Every key-path input costs the same. Face and effective value order coincide.
    pool.sort_unstable_by_key(|c| (Reverse(c.value), c.outpoint));
    Ok(pool)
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
            Err(Error::TooLarge | Error::AmountOutOfRange) if rejected.is_some() => break,
            result => result?,
        };
        let Some(extra_fee) = total.checked_sub(required) else {
            // A wider input count can raise the fee by more than the last coin adds.
            shortfall = shortfall.min(required.checked_sub(total).ok_or(Error::Overflow)?);
            continue;
        };
        match target.change(count, total) {
            Err(Error::TooSmall) if count < pool.len() => continue,
            Err(err) => return Err(err),
            Ok(None) if extra_fee > change_cost => (),
            Ok(_) => return target.settle(&pool[..count], total, Method::LargestFirst),
        }
        rejected.get_or_insert(Error::ExcessFee {
            extra_fee,
            change_cost,
        });
    }
    Err(rejected.unwrap_or(Error::Insufficient { shortfall }))
}
