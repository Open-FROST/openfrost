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
