//! A BIP 141 witness program must be one exact direct push after the version.

use crate::opcode::{CHECKSIG, OP_0, OP_1, OP_16, OP_2};
use crate::{OutputForm, Refusal};

const DUP: u8 = 0x76;
const HASH160: u8 = 0xa9;
const EQUAL: u8 = 0x87;
const EQUALVERIFY: u8 = 0x88;

const MIN_PROGRAM: u8 = 2;
const MAX_PROGRAM: u8 = 40;
pub(crate) const SHORT_PROGRAM: u8 = 20;
pub(crate) const LONG_PROGRAM: u8 = 32;

/// Checks the complete output script, regardless of the payment amount.
pub fn check_output(script_pubkey: &[u8]) -> Result<OutputForm, Refusal> {
    match script_pubkey {
        [DUP, HASH160, SHORT_PROGRAM, hash @ .., EQUALVERIFY, CHECKSIG]
            if hash.len() == usize::from(SHORT_PROGRAM) =>
        {
            Ok(OutputForm::P2pkh)
        }
        [HASH160, SHORT_PROGRAM, hash @ .., EQUAL] if hash.len() == usize::from(SHORT_PROGRAM) => {
            Ok(OutputForm::P2sh)
        }
        _ => match witness_program(script_pubkey) {
            Some((OP_0, SHORT_PROGRAM)) => Ok(OutputForm::V0KeyHash),
            Some((OP_0, LONG_PROGRAM)) => Ok(OutputForm::V0ScriptHash),
            Some((OP_1, LONG_PROGRAM)) => Ok(OutputForm::V1Taproot),
            Some((OP_2, LONG_PROGRAM)) => Err(Refusal::NotActiveYet),
            Some((OP_1..=OP_16, _)) => Err(Refusal::NoSpendingRules),
            _ => Err(Refusal::Unsupported),
        },
    }
}

pub(crate) fn witness_program(script: &[u8]) -> Option<(u8, u8)> {
    let [version, len, program @ ..] = script else {
        return None;
    };
    if matches!(*version, OP_0 | OP_1..=OP_16)
        && (MIN_PROGRAM..=MAX_PROGRAM).contains(len)
        && usize::from(*len) == program.len()
    {
        Some((*version, *len))
    } else {
        None
    }
}
