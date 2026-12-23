//! Script opcodes shared across templates.

pub(crate) const OP_0: u8 = 0x00;
pub(crate) const OP_1: u8 = 0x51;
pub(crate) const OP_2: u8 = 0x52;
pub(crate) const OP_16: u8 = 0x60;
pub(crate) const CHECKSIG: u8 = 0xac;

pub(crate) fn small_number(op: u8) -> Option<u8> {
    match op {
        OP_1..=OP_16 => Some(op - OP_1 + 1),
        _ => None,
    }
}

pub(crate) const MAX_DIRECT_PUSH: u8 = 75;
const PUSHDATA1: u8 = 0x4c;
const PUSHDATA2: u8 = 0x4d;
const PUSHDATA4: u8 = 0x4e;

fn is_op_success(op: u8) -> bool {
    matches!(
        op,
        80 | 98 | 126..=129 | 131..=134 | 137..=138 | 141..=142 | 149..=153 | 187..=254
    )
}

// BIP 342 checks opcodes before execution, even inside a branch that would be skipped.
// An OP_SUCCESSx wins over a later malformed push. Bytes inside a push are never opcodes.
pub(crate) fn check_opcodes(mut script: &[u8]) -> Result<(), crate::Refusal> {
    while let Some((&op, rest)) = script.split_first() {
        if is_op_success(op) {
            return Err(crate::Refusal::NoSpendingRules);
        }
        script = after_push(op, rest).ok_or(crate::Refusal::Unsupported)?;
    }
    Ok(())
}

fn after_push(op: u8, rest: &[u8]) -> Option<&[u8]> {
    let (len, data) = match op {
        OP_0..=MAX_DIRECT_PUSH => (usize::from(op), rest),
        PUSHDATA1 => {
            let (&size, data) = rest.split_first()?;
            (usize::from(size), data)
        }
        PUSHDATA2 => {
            let (size, data) = rest.split_first_chunk()?;
            (usize::from(u16::from_le_bytes(*size)), data)
        }
        PUSHDATA4 => {
            let (size, data) = rest.split_first_chunk()?;
            (usize::try_from(u32::from_le_bytes(*size)).ok()?, data)
        }
        _ => return Some(rest),
    };
    data.get(len..)
}
