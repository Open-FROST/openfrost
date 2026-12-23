//! Spending conditions disclosed for P2SH and P2WSH payments.

use crate::opcode::{small_number, OP_0};
use crate::output::{witness_program, LONG_PROGRAM, SHORT_PROGRAM};
use crate::{Refusal, ScriptForm};

const CHECKMULTISIG: u8 = 0xae;
const MAX_KEYS: u8 = 15;
const KEY_BYTES: u8 = 33;
const KEY_PUSH_BYTES: usize = 1 + KEY_BYTES as usize;
const EVEN_KEY: u8 = 0x02;
const ODD_KEY: u8 = 0x03;

/// Checks a P2SH redeem script after the caller verifies its hash.
pub fn check_redeem_script(script: &[u8]) -> Result<ScriptForm, Refusal> {
    match witness_program(script) {
        Some((OP_0, SHORT_PROGRAM)) => Ok(ScriptForm::V0KeyHash),
        Some((OP_0, LONG_PROGRAM)) => Ok(ScriptForm::V0ScriptHash),
        Some((OP_0, _)) => Err(Refusal::Unsupported),
        // BIP 341 applies only to native v1, even for a 32-byte program.
        Some(_) => Err(Refusal::NoSpendingRules),
        None => check_witness_script(script),
    }
}

/// Checks a P2WSH witness script. Only multisig is accepted here.
pub fn check_witness_script(script: &[u8]) -> Result<ScriptForm, Refusal> {
    let [k, pushes @ .., n, CHECKMULTISIG] = script else {
        return Err(Refusal::Unsupported);
    };
    let required = small_number(*k).ok_or(Refusal::Unsupported)?;
    let keys = small_number(*n).ok_or(Refusal::Unsupported)?;
    if required > keys || keys > MAX_KEYS || pushes.len() != usize::from(keys) * KEY_PUSH_BYTES {
        return Err(Refusal::Unsupported);
    }
    let mut remaining = pushes.chunks_exact(KEY_PUSH_BYTES);
    while let Some(push) = remaining.next() {
        if !matches!(push, [KEY_BYTES, EVEN_KEY | ODD_KEY, ..])
            || remaining.clone().any(|other| other == push)
        {
            return Err(Refusal::Unsupported);
        }
    }
    Ok(ScriptForm::Multisig { required, keys })
}
