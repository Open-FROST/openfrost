//! Send max chooses the input count that maximizes one payment.

use crate::automatic::eligible;
use crate::selection::Target;
use crate::{
    add_money, dust_limit, Coin, Error, FeeRate, Flags, Method, Output, Policy, Recipient, Script,
    Selection,
};

/// The recipient gets the highest net amount after the one-output fee.
/// The same freeze, confirmation and effective value rules apply as in [`crate::automatic`].
/// A shortfall includes the recipient's dust minimum.
pub fn send_max(
    coins: &[Coin],
    script: Script,
    rate: FeeRate,
    policy: Policy,
) -> Result<Selection, Error> {
    let mut pool = eligible(coins, rate, policy)?;
    let floor = [Recipient {
        script,
        value: dust_limit(script)?,
    }];
    let target = Target::new(&floor, rate)?;
    let (count, total) = best_prefix(&pool, &target)?;
    target.ensure_funded(count, total)?;
    let (weight, fee) = target.quote(count, false)?;
    crate::weight::check_minimum(count, weight)?;
    let sent = total.checked_sub(fee).ok_or(Error::Overflow)?;
    let skipped = pool.len().checked_sub(count).ok_or(Error::Overflow)?;
    pool.truncate(count);
    payment(pool, script, weight, fee, sent, skipped)
}

fn payment(
    pool: Vec<Coin>,
    script: Script,
    weight: u64,
    fee: u64,
    sent: u64,
    skipped_inputs: usize,
) -> Result<Selection, Error> {
    Ok(Selection {
        coins: pool,
        skipped_inputs,
        method: Method::SendMax,
        search_steps: 0,
        weight,
        sent,
        fee,
        outputs: Output::list(
            &[Recipient {
                script,
                value: sent,
            }],
            None,
        ),
        flags: Flags::new(fee, 0, sent)?,
        extra_fee: 0,
    })
}

fn best_prefix(pool: &[Coin], target: &Target) -> Result<(usize, u64), Error> {
    // For each count the largest coins yield the highest payout. A wider
    // CompactSize can reduce it temporarily, so check later prefixes too.
    let mut best = None;
    let mut total = 0;
    for (index, coin) in pool.iter().enumerate() {
        let count = index.checked_add(1).ok_or(Error::Overflow)?;
        total = add_money(total, coin.value)?;
        let (_, fee) = match target.quote(count, false) {
            Err(Error::TooLarge) => break,
            result => result?,
        };
        let net = i128::from(total)
            .checked_sub(i128::from(fee))
            .ok_or(Error::Overflow)?;
        if best.is_none_or(|(amount, _, _)| net > amount) {
            best = Some((net, count, total));
        }
    }
    Ok(best.map_or((0, 0), |(_, count, sum)| (count, sum)))
}
