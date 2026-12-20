//! The selector applies the default relay dust policy to spendable outputs.

use crate::weight::WU_PER_BYTE;
use crate::{money, output_weight, Error, Recipient, Script, P2TR_OUTPUT_WEIGHT};

// Bitcoin Core's default dust relay rate is 3,000 sat/kvB. Its generic spend
// estimate uses 41 base bytes plus 107 bytes, discounted for witness programs.
const DUST_SAT_PER_VBYTE: u64 = 3;
const WITNESS_SPEND_VBYTES: u64 = 67;
const LEGACY_SPEND_VBYTES: u64 = 148;

/// P2TR change must reach this amount in satoshis under the default dust policy.
pub const P2TR_DUST: u64 =
    (P2TR_OUTPUT_WEIGHT / WU_PER_BYTE + WITNESS_SPEND_VBYTES) * DUST_SAT_PER_VBYTE;

/// This function calculates the minimum output value under the default relay dust policy.
/// The caller supplies the actual script class. Data-only outputs are outside this API.
pub fn dust_limit(script: Script) -> Result<u64, Error> {
    let spend = match script {
        Script::Witness(_) => WITNESS_SPEND_VBYTES,
        Script::Legacy(_) => LEGACY_SPEND_VBYTES,
    };
    let bytes = output_weight(script)? / WU_PER_BYTE;
    let threshold = bytes
        .checked_add(spend)
        .and_then(|size| size.checked_mul(DUST_SAT_PER_VBYTE))
        .ok_or(Error::Overflow)?;
    money(threshold)
}

pub(crate) fn check(recipients: &[Recipient]) -> Result<(), Error> {
    for (index, recipient) in recipients.iter().enumerate() {
        let minimum = dust_limit(recipient.script)?;
        if recipient.value < minimum {
            return Err(Error::Dust { index, minimum });
        }
    }
    Ok(())
}
