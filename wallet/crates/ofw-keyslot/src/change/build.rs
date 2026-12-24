//! Keyring assembly, re-key resource creation and step-4 validation helpers.

use super::enroll::verify_enrollment;
use super::guards::StageError;
use super::ChangeCause;
use crate::commit::{verify_owner, Created};
use crate::derive::{derive_state_key, TRANSCRIPT_LEN};
use crate::entropy::{draw_array, draw_secret, Draw, Entropy, SECRET_DRAW_LEN};
use crate::format::{FactorEntry, Header, Keyring, Platform, SlotRecord};
use crate::hardware::binding::BindingKey;
use crate::keys::{
    BindingAnswer, BindingId, MasterKey, RecipientPk, SenderSk, SlotId, StateKey, StoreId,
};
use crate::keystore_calls::{FILL_HIGH, FILL_LOW};
use crate::password::Password;
use crate::pending::PendingOrigin;
use crate::platform::{binding_alias, state_dir_name, Env, KeyRole};
use crate::slot_set::{open_slot_set, seal_slot_set, OpenedSlotSet, SlotSetEntry};
use crate::store::Store;
use crate::wrap::{seal_wrap, WrapMode, WrapSealError};

/// Public description, secret recipient key and optional chip binding answer of one slot.
pub(super) struct SlotMaterial {
    pub(super) id: SlotId,
    pub(super) entries: Vec<FactorEntry>,
    pub(super) transcript: [u8; TRANSCRIPT_LEN],
    pub(super) recipient_pk: RecipientPk,
    pub(super) binding: Option<BindingAnswer>,
}

/// Copies a wiping `RecipientPk` into a new wiping buffer without implementing `Clone`.
pub(super) fn copy_recipient_pk(src: &RecipientPk) -> RecipientPk {
    let mut dst = RecipientPk::alloc_zeroed();
    dst.bytes_mut().copy_from_slice(src.bytes());
    dst
}

/// Copies a wiping `SenderSk` into a new wiping buffer without implementing `Clone`.
pub(super) fn copy_sender_sk(src: &SenderSk) -> SenderSk {
    let mut dst = SenderSk::alloc_zeroed();
    dst.bytes_mut().copy_from_slice(src.bytes());
    dst
}

/// Draws a new master key, derives the state key and creates the chip binding key.
pub(super) fn prepare_rekey_keys(
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    platform: Platform,
    store_id: StoreId,
    current_binding: Option<BindingId>,
    origin: PendingOrigin,
    created: &mut Created,
) -> Result<(MasterKey, BindingKey, StateKey), ChangeCause> {
    let mk_secret =
        draw_secret(rng, Draw::MasterKey, SECRET_DRAW_LEN).map_err(ChangeCause::Entropy)?;
    let new_mk = MasterKey::from_secret(mk_secret);
    let state_key = derive_state_key(store_id, &new_mk);
    let binding = make_binding_key(
        env,
        rng,
        platform,
        store_id,
        current_binding,
        origin,
        created,
    )?;
    Ok((new_mk, binding, state_key))
}

/// Checks disk and floor, erases any leftover `state-<next_gen>` and writes the sealed state.
pub(super) fn write_rekey_state(
    store: Option<&Store>,
    env: &mut Env<'_>,
    next_gen: u64,
    state_key: &StateKey,
    created: &mut Created,
) -> Result<(), StageError> {
    verify_owner(env, store)?;
    let state_name = state_dir_name(next_gen);
    // Erase any leftover state-<g+1> from an earlier aborted attempt before writing fresh state.
    env.root.erase_state(&state_name).map_err(ChangeCause::Io)?;
    created.new_state_dir = Some(state_name);
    env.states
        .write(next_gen, state_key)
        .map_err(ChangeCause::State)?;
    Ok(())
}

fn make_binding_key(
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    platform: Platform,
    store_id: StoreId,
    current_binding: Option<BindingId>,
    origin: PendingOrigin,
    created: &mut Created,
) -> Result<BindingKey, ChangeCause> {
    let _ = (store_id, origin);
    if !platform.is_signer() {
        return Ok(BindingKey::unpinned(BindingId::ZERO));
    }
    let id = BindingId::new(draw_array(rng, Draw::BindingId).map_err(ChangeCause::Entropy)?);
    if current_binding == Some(id) {
        return Err(ChangeCause::BindingIdCollision);
    }
    #[cfg(feature = "mac-signer")]
    if platform == Platform::MacSigner {
        return crate::hardware::binding::create_mac(env, store_id, origin, id, created);
    }
    let alias = binding_alias(id);
    created.new_binding_alias = Some(alias.clone());
    env.keystore
        .create(&alias, KeyRole::Binding)
        .map_err(ChangeCause::Keystore)?;
    Ok(BindingKey::unpinned(id))
}

/// Collects existing slots from `store` (skipping `exclude`) and fetches their binding answers.
pub(super) fn existing_slot_materials(
    store: &Store,
    env: &mut Env<'_>,
    exclude: Option<SlotId>,
    binding: BindingKey,
) -> Result<Vec<SlotMaterial>, ChangeCause> {
    let mut out = Vec::new();
    for (record, entry) in store.keyring().slots().iter().zip(&store.slot_set().slots) {
        if exclude == Some(record.id) {
            continue;
        }
        let answer = fetch_binding(env, store.keyring().header(), binding, record.id)?;
        out.push(SlotMaterial {
            id: record.id,
            entries: record.entries.clone(),
            transcript: entry.transcript,
            recipient_pk: copy_recipient_pk(&entry.recipient_pk),
            binding: answer,
        });
    }
    Ok(out)
}

struct SealCtx<'a> {
    header: &'a Header,
    header_bytes: [u8; crate::format::HEADER_LEN],
    sender_sk: &'a SenderSk,
    master_key: &'a MasterKey,
}

/// Seals every slot's wrap and the slot set into serialized keyring bytes.
pub(super) fn seal_keyring_bytes(
    rng: &mut dyn Entropy,
    header: Header,
    sender_sk: SenderSk,
    mut slots: Vec<SlotMaterial>,
    master_key: &MasterKey,
) -> Result<Vec<u8>, ChangeCause> {
    slots.sort_by_key(|slot| slot.id);
    let ctx = SealCtx {
        header: &header,
        header_bytes: header.bytes(),
        sender_sk: &sender_sk,
        master_key,
    };
    let mut records = Vec::with_capacity(slots.len());
    let mut set_entries = Vec::with_capacity(slots.len());
    for slot in slots {
        let (rec, entry) = seal_one_slot(rng, &ctx, slot)?;
        records.push(rec);
        set_entries.push(entry);
    }
    let slot_set = OpenedSlotSet {
        sender_sk,
        slots: set_entries,
    };
    let sealed_set =
        seal_slot_set(&header, &slot_set, master_key, rng).map_err(ChangeCause::Entropy)?;
    Ok(Keyring::from_parts(header, records, sealed_set).to_bytes())
}

fn seal_one_slot(
    rng: &mut dyn Entropy,
    ctx: &SealCtx<'_>,
    slot: SlotMaterial,
) -> Result<(SlotRecord, SlotSetEntry), ChangeCause> {
    let mode = wrap_mode_for_seal(ctx.header, slot.id, slot.binding.as_ref())?;
    let wrapped = seal_wrap(
        mode,
        &slot.recipient_pk,
        ctx.sender_sk,
        &ctx.header.sender_pk,
        &ctx.header_bytes,
        &slot.transcript,
        ctx.master_key,
        rng,
    )
    .map_err(map_wrap_err)?;
    Ok(build_sealed_pair(slot, wrapped))
}

fn wrap_mode_for_seal<'a>(
    header: &Header,
    slot_id: SlotId,
    binding: Option<&'a BindingAnswer>,
) -> Result<WrapMode<'a>, ChangeCause> {
    match (header.platform, binding) {
        (platform, Some(answer)) if platform.is_signer() => Ok(WrapMode::Bound {
            binding: answer,
            binding_id: header.binding_id,
            slot_id,
        }),
        (Platform::Desktop, None) => Ok(WrapMode::Desktop),
        _ => Err(ChangeCause::WrapSealFailed),
    }
}

fn build_sealed_pair(
    slot: SlotMaterial,
    wrapped: crate::wrap::WrappedKey,
) -> (SlotRecord, SlotSetEntry) {
    let record = SlotRecord {
        id: slot.id,
        entries: slot.entries,
        enc: wrapped.enc,
        ct: wrapped.ct,
    };
    let entry = SlotSetEntry {
        slot_id: slot.id,
        transcript: slot.transcript,
        recipient_pk: slot.recipient_pk,
    };
    (record, entry)
}

/// Queries the chip binding key twice for `slot_id` and verifies both answers match.
pub(super) fn fetch_binding(
    env: &mut Env<'_>,
    header: &Header,
    mut binding: BindingKey,
    slot_id: SlotId,
) -> Result<Option<BindingAnswer>, ChangeCause> {
    if !header.platform.is_signer() {
        return Ok(None);
    }
    let mut query = |fill| {
        binding
            .answer(
                env.keystore,
                header.platform,
                header.store_id,
                slot_id,
                fill,
            )
            .map_err(ChangeCause::Keystore)
    };
    let first = query(FILL_LOW)?;
    let second = query(FILL_HIGH)?;
    if !bool::from(first.ct_eq(&second)) {
        return Err(ChangeCause::BindingAnswerMismatch);
    }
    Ok(Some(first))
}

fn map_wrap_err(err: WrapSealError) -> ChangeCause {
    match err {
        WrapSealError::Entropy(e) => ChangeCause::Entropy(e),
        _ => ChangeCause::WrapSealFailed,
    }
}

/// Runs design 24 "Files" step 4: parse back, check new state and verify slot set or enrollment.
pub(super) fn validate_staged(
    env: &mut Env<'_>,
    bytes: &[u8],
    binding: BindingKey,
    platform: Platform,
    target_mk: &MasterKey,
    state_check: Option<(u64, &StateKey)>,
    enroll: Option<(SlotId, Option<&Password>)>,
) -> Result<(Keyring, OpenedSlotSet), ChangeCause> {
    let parsed = Keyring::parse(bytes, platform).map_err(|_| ChangeCause::ValidationFailed)?;
    if let Some((state_gen, state_key)) = state_check {
        env.states
            .check(state_gen, state_key)
            .map_err(ChangeCause::State)?;
    }
    let slot_set = match enroll {
        Some((slot_id, retyped)) => {
            verify_enrollment(env, &parsed, slot_id, retyped, target_mk, binding)?
        }
        None => {
            open_slot_set(&parsed, target_mk, None).map_err(|_| ChangeCause::ValidationFailed)?
        }
    };
    Ok((parsed, slot_set))
}
