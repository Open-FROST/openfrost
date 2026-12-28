//! Tapleaf templates apply only after a full BIP 342 opcode check.

use crate::opcode::{check_opcodes, small_number, CHECKSIG, MAX_DIRECT_PUSH};
use crate::{LeafForm, Refusal};

const TAPSCRIPT: u8 = 0xc0;
const INACTIVE_LEAF: u8 = 0xc2;
const KEY_BYTES: usize = 32;
const MIN_GROUP_KEYS: u8 = 2;
const MAX_KEYS: u8 = 20;
const FIRST_PUSHED_THRESHOLD: u8 = 17;
const PUSH_ONE_BYTE: u8 = 0x01;
const CHECKSIGVERIFY: u8 = 0xad;
const CHECKSIGADD: u8 = 0xba;
const NUMEQUAL: u8 = 0x9c;

/// Checks a disclosed leaf after the caller verifies its commitment and clears the
/// low bit of the control byte to obtain `leaf_version`.
pub fn check_tapleaf(leaf_version: u8, script: &[u8]) -> Result<LeafForm, Refusal> {
    match leaf_version {
        TAPSCRIPT => check_opcodes(script)?,
        INACTIVE_LEAF => return Err(Refusal::NotActiveYet),
        _ => return Err(Refusal::NoSpendingRules),
    }
    let (form, unknown) = template(script).ok_or(Refusal::Unsupported)?;
    if unknown == 0 {
        return Ok(form);
    }
    // Any nonempty signature counts for an unknown key under BIP 342.
    let required = match form {
        LeafForm::SingleKey => 1,
        LeafForm::AllOf { keys } => keys,
        LeafForm::Threshold { required, .. } => required,
    };
    if unknown >= required {
        Err(Refusal::NoSpendingRules)
    } else {
        Err(Refusal::Unsupported)
    }
}

// Defer the unknown-key refusal until the entire script matches a template.
fn template(script: &[u8]) -> Option<(LeafForm, u8)> {
    let (key, first, mut rest) = key_check(script, &[])?;
    let mut unknown = u8::from(key.len() != KEY_BYTES);
    if first == CHECKSIG && rest.is_empty() {
        return Some((LeafForm::SingleKey, unknown));
    }
    let mut seen = [key; MAX_KEYS as usize];
    for keys in MIN_GROUP_KEYS..=MAX_KEYS {
        let index = usize::from(keys - 1);
        let (key, op, next) = key_check(rest, &seen[..index])?;
        seen[index] = key;
        unknown += u8::from(key.len() != KEY_BYTES);
        match (first, op) {
            (CHECKSIGVERIFY, CHECKSIGVERIFY) => {}
            (CHECKSIGVERIFY, CHECKSIG) if next.is_empty() => {
                return Some((LeafForm::AllOf { keys }, unknown));
            }
            (CHECKSIG, CHECKSIGADD) => {
                if let Some(required) = threshold(next) {
                    let form = LeafForm::Threshold { required, keys };
                    return (required <= keys).then_some((form, unknown));
                }
            }
            _ => return None,
        }
        rest = next;
    }
    None
}

fn key_check<'a>(script: &'a [u8], seen: &[&[u8]]) -> Option<(&'a [u8], u8, &'a [u8])> {
    let (&len, data) = script.split_first()?;
    if !(1..=MAX_DIRECT_PUSH).contains(&len) {
        return None;
    }
    let (key, tail) = data.split_at_checked(usize::from(len))?;
    if seen.contains(&key) {
        return None;
    }
    let (&op, rest) = tail.split_first()?;
    Some((key, op, rest))
}

fn threshold(tail: &[u8]) -> Option<u8> {
    match *tail {
        [op, NUMEQUAL] => small_number(op),
        [PUSH_ONE_BYTE, n @ FIRST_PUSHED_THRESHOLD..=MAX_KEYS, NUMEQUAL] => Some(n),
        _ => None,
    }
}
