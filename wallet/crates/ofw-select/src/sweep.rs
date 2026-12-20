//! Sweep all economically spendable inputs to one output.

use crate::automatic::{eligible, total_value};
use crate::selection::Target;
use crate::{
    dust_limit, Coin, Error, FeeRate, Flags, Method, Output, Policy, Recipient, Script, Selection,
};

/// Pays one recipient the total eligible value less the exact one-output fee.
/// Applies the same freeze, confirmation and positive-effective-value rules as
/// [`crate::automatic`]. A shortfall includes the recipient's dust minimum.
pub fn send_max(
    coins: &[Coin],
    script: Script,
    rate: FeeRate,
    policy: Policy,
) -> Result<Selection, Error> {
    let pool = eligible(coins, rate, policy)?;
    let total = total_value(&pool)?;
    let (weight, fee) = quote(script, rate, pool.len(), total)?;
    let sent = total.checked_sub(fee).ok_or(Error::Overflow)?;
    let output = Recipient {
        script,
        value: sent,
    };
    Ok(Selection {
        coins: pool,
        method: Method::SendMax,
        search_steps: 0,
        weight,
        sent,
        fee,
        outputs: Output::list(&[output], None),
        flags: Flags::new(fee, 0, sent)?,
        extra_fee: 0,
    })
}

fn quote(script: Script, rate: FeeRate, count: usize, total: u64) -> Result<(u64, u64), Error> {
    let floor = [Recipient {
        script,
        value: dust_limit(script)?,
    }];
    let target = Target::new(&floor, rate)?;
    target.ensure_funded(count, total)?;
    target.quote(count, false)
}
