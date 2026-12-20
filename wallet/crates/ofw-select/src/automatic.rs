//! Deterministic automatic selection and largest-first fallback.

use crate::selection::{validate, Target};
use crate::{
    add_money, search, Coin, Error, FeeRate, Method, Recipient, Selection, KEY_PATH_INPUT_WEIGHT,
};
use std::cmp::Reverse;

/// Which confirmation states may participate in automatic selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Ignore coins with no confirmations.
    ConfirmedOnly,
    /// Also consider unconfirmed outputs.
    IncludeUnconfirmed,
}

/// Searches for a changeless match, falling back to the first funded largest-first prefix.
/// Excludes frozen coins and inputs worth at most their own fee.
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
    let mut total = 0;
    for (index, coin) in pool.iter().enumerate() {
        total = add_money(total, coin.value)?;
        let count = index.checked_add(1).ok_or(Error::Overflow)?;
        if total >= target.needed(count)? {
            return target.settle(&pool[..count], total, Method::LargestFirst);
        }
    }
    target.settle(pool, total, Method::LargestFirst)
}
