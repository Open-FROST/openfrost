//! A child pays the outstanding package fee and returns a single output to the wallet.

use super::funding::Funding;
use super::{Bump, BumpError, TxFee};
use crate::selection::Target;
use crate::weight::WU_PER_BYTE;
use crate::{add_money, money, Coin, Error, FeeRate, Output, Recipient, Script, P2TR_DUST};

/// Bitcoin Core 30.0 sets this default minimum relay rate in satoshis per 1,000 vB.
pub const DEFAULT_MIN_RELAY_SAT_PER_KVB: u64 = 100;

/// This function spends one unconfirmed wallet output to a new wallet P2TR address.
/// The child pays at least the minimum relay fee even when the parent covers the target.
/// Supply confirmed coins for a possible shortfall or an empty slice to use only the parent.
pub fn cpfp(
    parent: TxFee,
    output: Coin,
    available: &[Coin],
    target: FeeRate,
    minimum_relay: FeeRate,
) -> Result<Bump, BumpError> {
    validate_parent(parent, output)?;
    let mut funds = Funding::new(&[output], available, target)?;
    let floor = [Recipient {
        script: Script::P2TR,
        value: P2TR_DUST,
    }];
    let child = Target::new(&floor, minimum_relay)?;
    loop {
        let (weight, minimum) = child.quote(funds.inputs.len(), false)?;
        let fee = package_fee(parent, weight, target)?.max(minimum);
        let required = add_money(P2TR_DUST, fee)?;
        if funds.total >= required {
            add_money(parent.fee, fee)?;
            return payment(funds, weight, fee);
        }
        let shortfall = required.checked_sub(funds.total).ok_or(Error::Overflow)?;
        if !funds.extend()? {
            return Err(BumpError::OutputTooSmall { shortfall });
        }
    }
}

fn validate_parent(parent: TxFee, output: Coin) -> Result<(), BumpError> {
    parent.validate()?;
    add_money(parent.fee, money(output.value)?)?;
    if output.confirmed {
        return Err(BumpError::ConfirmedParent);
    }
    Ok(())
}

fn package_fee(parent: TxFee, child_weight: u64, target: FeeRate) -> Result<u64, Error> {
    // Each transaction rounds up independently before package accounting.
    let vbytes = parent
        .vbytes()
        .checked_add(child_weight.div_ceil(WU_PER_BYTE))
        .ok_or(Error::Overflow)?;
    let billed_weight = vbytes.checked_mul(WU_PER_BYTE).ok_or(Error::Overflow)?;
    let required = target.fee_for_weight(billed_weight)?;
    // A parent can already pay more than the entire package target.
    Ok(required.saturating_sub(parent.fee))
}

fn payment(funds: Funding, weight: u64, fee: u64) -> Result<Bump, BumpError> {
    let recipient = Recipient {
        script: Script::P2TR,
        value: funds.total.checked_sub(fee).ok_or(Error::Overflow)?,
    };
    Ok(Bump {
        inputs: funds.inputs,
        outputs: Output::list(&[recipient], None),
        weight,
        fee,
        extra_fee: 0,
    })
}
