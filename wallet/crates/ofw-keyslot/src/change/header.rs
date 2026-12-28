//! Headers of new and changed keyrings.

use super::INITIAL_GENERATION;
use crate::format::{Header, Platform};
use crate::keys::{BindingId, StoreId, POINT_LEN};

/// The header of a change to `base`.
pub(super) fn next_header(
    base: &Header,
    generation: u64,
    state_gen: u64,
    binding_id: BindingId,
    slot_count: usize,
) -> Header {
    let mut header = base.clone();
    header.generation = generation;
    header.state_gen = state_gen;
    header.binding_id = binding_id;
    header.slot_count = u8::try_from(slot_count).expect("slot count fits in u8");
    header
}

/// The header of a new store with one slot.
pub(super) fn initial_header(
    platform: Platform,
    store_id: StoreId,
    sender_pk: [u8; POINT_LEN],
    binding_id: BindingId,
) -> Header {
    Header {
        platform,
        store_id,
        sender_pk,
        generation: INITIAL_GENERATION,
        state_gen: INITIAL_GENERATION,
        binding_id,
        slot_count: 1,
    }
}
