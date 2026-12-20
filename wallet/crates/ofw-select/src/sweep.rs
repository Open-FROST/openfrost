//! Sweep all economically spendable inputs to one output.

use crate::automatic::{eligible, total_value};
use crate::selection::Target;
use crate::{dust_limit, Coin, Error, FeeRate, Method, Policy, Recipient, Script, Selection};

/// Pays one recipient the total eligible value less the exact one-output fee.
/// Applies the same freeze, confirmation and positive-effective-value rules as
/// [`crate::automatic`]. A shortfall includes the recipient's dust minimum.
pub fn send_max(
    coins: &[Coin],
    script: Script,
    rate: FeeRate,
    policy: Policy,
) -> Result<Selection, Error> {
    let floor = Recipient {
        script,
        value: dust_limit(script)?,
    };
    let target = Target::new(&[floor], rate)?;
    let pool = eligible(coins, rate, policy)?;
    let total = total_value(&pool)?;
    target.ensure_funded(pool.len(), total)?;
    let (weight, fee) = target.quote(pool.len(), false)?;
    let sent = total.checked_sub(fee).ok_or(Error::Overflow)?;
    Ok(Selection {
        coins: pool,
        method: Method::SendMax,
        search_steps: 0,
        weight,
        sent,
        fee,
        change: None,
        extra_fee: 0,
    })
}
