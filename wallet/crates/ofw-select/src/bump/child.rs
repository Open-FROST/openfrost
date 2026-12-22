//! A child pays the outstanding package fee and returns a single output to the wallet.

use super::funding::Funding;
use super::{
    Bump, BumpError, BumpKind, EffectiveRate, Parent, TxFee, TxVersion, MAX_PACKAGE_VBYTES,
};
use crate::selection::Target;
use crate::weight::WU_PER_BYTE;
use crate::{
    add_money, Coin, Error, FeeRate, Output, Recipient, Script, KEY_PATH_INPUT_WEIGHT, MAX_MONEY,
    MAX_STANDARD_TX_WEIGHT, P2TR_DUST,
};

/// Bitcoin Core 30.0 sets this default minimum relay rate in satoshis per 1,000 vB.
pub const DEFAULT_MIN_RELAY_SAT_PER_KVB: u64 = 100;

// Bitcoin Core 30.0 limits version 3 transactions and their children separately.
const TRUC_MAX_VBYTES: u64 = 10_000;
const TRUC_CHILD_MAX_VBYTES: u64 = 1_000;

const MINIMUM_RETURN: [Recipient; 1] = [Recipient {
    script: Script::P2TR,
    value: P2TR_DUST,
}];

/// This function spends one unconfirmed wallet output to a new wallet P2TR address.
/// The child pays at least the minimum relay fee even when the parent covers the target.
/// Use the transaction version returned in [BumpKind::Child].
/// Supply confirmed coins for a possible shortfall or an empty slice to use only the parent.
pub fn cpfp(
    parent: Parent,
    output: Coin,
    available: &[Coin],
    target: FeeRate,
    minimum_relay: FeeRate,
) -> Result<Bump, BumpError> {
    validate_parent(parent, output)?;
    let input_fee = minimum_relay.fee_for_weight(KEY_PATH_INPUT_WEIGHT)?;
    let funds = Funding::new(&[output], available, input_fee, parent.tx.fee)?;
    let child = Target::new(&MINIMUM_RETURN, minimum_relay)?;
    fund(parent, funds, &child, target)
}

fn fund(
    parent: Parent,
    mut funds: Funding,
    child: &Target<'_>,
    target: FeeRate,
) -> Result<Bump, BumpError> {
    let mut shortfall = MAX_MONEY;
    let mut limit = None;
    loop {
        let n = u64::try_from(funds.inputs.len()).map_err(|_| Error::Overflow)?;
        let (tx, size) = quote(n, child, parent, target)?;
        limit = limit.or_else(|| size_error(parent, tx, size));
        let required = add_money(P2TR_DUST, tx.fee)?;
        if let Some(error) = &limit {
            // The parent alone may leave no room for even a minimal child.
            if n == 1 || funds.total >= required {
                return Err(error.clone());
            }
        } else if funds.total >= required {
            return payment(funds, tx, parent);
        } else {
            shortfall = shortfall.min(required.checked_sub(funds.total).ok_or(Error::Overflow)?);
        }
        if !can_extend(&funds, child, parent, target)? || !funds.extend()? {
            funds.check_frozen()?;
            return Err(BumpError::OutputTooSmall { shortfall });
        }
    }
}

fn quote(
    n: u64,
    child: &Target<'_>,
    parent: Parent,
    target: FeeRate,
) -> Result<(TxFee, u64), BumpError> {
    let weight = child.payments.weight(n, false)?;
    let size = parent.package_vbytes(weight)?;
    let fee = package_fee(parent, size, target)?.max(child.rate.fee_for_weight(weight)?);
    Ok((TxFee { weight, fee }, size))
}

fn size_error(parent: Parent, tx: TxFee, size: u64) -> Option<BumpError> {
    if parent.version == TxVersion::V3 && tx.vbytes() > TRUC_CHILD_MAX_VBYTES {
        Some(BumpError::TrucChildTooLarge)
    } else if tx.weight > MAX_STANDARD_TX_WEIGHT {
        Some(Error::TooLarge.into())
    } else if size > MAX_PACKAGE_VBYTES {
        Some(BumpError::PackageTooLarge)
    } else {
        None
    }
}

fn can_extend(
    funds: &Funding,
    child: &Target<'_>,
    parent: Parent,
    target: FeeRate,
) -> Result<bool, BumpError> {
    let Some(coin) = funds.remaining().first() else {
        return Ok(false);
    };
    if coin.value > target.fee_for_weight(KEY_PATH_INPUT_WEIGHT)? {
        return Ok(true);
    }
    // A prepaid package only needs the relay minimum, even with the new input.
    let count = funds.inputs.len().checked_add(1).ok_or(Error::Overflow)?;
    let n = u64::try_from(count).map_err(|_| Error::Overflow)?;
    let (tx, _) = quote(n, child, parent, target)?;
    Ok(tx.fee == child.rate.fee_for_weight(tx.weight)?)
}

fn validate_parent(parent: Parent, output: Coin) -> Result<(), BumpError> {
    parent.tx.validate()?;
    if parent.vbytes < parent.tx.vbytes()
        || (parent.version == TxVersion::V3 && parent.vbytes > TRUC_MAX_VBYTES)
    {
        return Err(BumpError::InvalidParentSize);
    }
    if parent.vbytes > MAX_PACKAGE_VBYTES {
        return Err(BumpError::PackageTooLarge);
    }
    if output.confirmed {
        return Err(BumpError::ConfirmedParent);
    }
    Ok(())
}

fn package_fee(parent: Parent, vbytes: u64, target: FeeRate) -> Result<u64, Error> {
    let billed_weight = vbytes.checked_mul(WU_PER_BYTE).ok_or(Error::Overflow)?;
    let required = target.fee_for_weight(billed_weight)?;
    // A parent can already pay more than the entire package target.
    Ok(required.saturating_sub(parent.tx.fee))
}

fn payment(funds: Funding, tx: TxFee, parent: Parent) -> Result<Bump, BumpError> {
    let recipient = Recipient {
        script: Script::P2TR,
        value: funds.total.checked_sub(tx.fee).ok_or(Error::Overflow)?,
    };
    let fee = add_money(tx.fee, parent.tx.fee)?;
    let rate = EffectiveRate::new(fee, parent.package_vbytes(tx.weight)?)?;
    let version = match parent.version {
        TxVersion::V1 | TxVersion::V2 => TxVersion::V2,
        TxVersion::V3 => TxVersion::V3,
    };
    funds.finish(
        Output::list(&[recipient], None),
        tx,
        0,
        BumpKind::Child { version },
        rate,
    )
}
