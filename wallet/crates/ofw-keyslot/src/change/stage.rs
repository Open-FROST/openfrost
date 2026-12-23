//! Staging functions for create, add and re-key changes before step-5 commit.

use super::build::{
    copy_sender_sk, existing_slot_materials, fetch_binding, prepare_rekey_keys, seal_keyring_bytes,
    validate_staged, write_rekey_state, SlotMaterial,
};
use super::enroll::{prepare_new_slot, EnrolledSlot};
use super::guards::{check_create_floor, StageError};
use super::header::{initial_header, next_header};
use super::{ChangeCause, ChangeError, NewSlot, INITIAL_GENERATION};
use crate::commit::Created;
use crate::derive::derive_sender_keypair;
use crate::entropy::{draw_array, Draw, Entropy};
use crate::format::{Header, Keyring, Platform};
use crate::hardware::binding::BindingKey;
use crate::keys::{MasterKey, SenderSk, SlotId, StateKey, StoreId};
use crate::password::Password;
use crate::pending::PendingOrigin;
use crate::platform::Env;
use crate::slot_set::OpenedSlotSet;
use crate::store::Store;

pub(super) type StagedCreate = (
    Vec<u8>,
    Keyring,
    OpenedSlotSet,
    MasterKey,
    BindingKey,
    StateKey,
);
pub(super) type StagedAdd = (Vec<u8>, Keyring, OpenedSlotSet, SlotId);
pub(super) type StagedRekey = (
    Vec<u8>,
    Keyring,
    OpenedSlotSet,
    (MasterKey, BindingKey),
    StateKey,
    Option<SlotId>,
);
type EnrollInfo<'a> = (SlotId, Option<&'a Password>);

struct StageCtx<'a, 'b> {
    env: &'a mut Env<'b>,
    rng: &'a mut dyn Entropy,
    created: &'a mut Created,
}

struct StageSeal<'a> {
    header: Header,
    binding: BindingKey,
    sender_sk: SenderSk,
    materials: Vec<SlotMaterial>,
    target_mk: &'a MasterKey,
    state_check: Option<(u64, &'a StateKey)>,
    enroll: Option<EnrollInfo<'a>>,
}

fn into_slot_material(
    enrolled: EnrolledSlot<'_>,
    binding: Option<crate::keys::BindingAnswer>,
) -> (SlotMaterial, EnrollInfo<'_>) {
    let info = (enrolled.id, enrolled.retyped_password);
    let mat = SlotMaterial {
        id: enrolled.id,
        entries: enrolled.entries,
        transcript: enrolled.transcript,
        recipient_pk: enrolled.recipient_pk,
        binding,
    };
    (mat, info)
}

fn seal_and_validate(
    ctx: &mut StageCtx<'_, '_>,
    seal: StageSeal<'_>,
) -> Result<(Vec<u8>, Keyring, OpenedSlotSet), ChangeCause> {
    let platform = seal.header.platform;
    let bytes = seal_keyring_bytes(
        ctx.rng,
        seal.header,
        seal.sender_sk,
        seal.materials,
        seal.target_mk,
    )?;
    let (parsed, slot_set) = validate_staged(
        ctx.env,
        &bytes,
        seal.binding,
        platform,
        seal.target_mk,
        seal.state_check,
        seal.enroll,
    )?;
    Ok((bytes, parsed, slot_set))
}

fn create_identity(
    ctx: &mut StageCtx<'_, '_>,
    platform: Platform,
) -> Result<(Header, BindingKey, SenderSk, MasterKey, StateKey), StageError> {
    let id = StoreId::new(draw_array(ctx.rng, Draw::StoreId).map_err(ChangeCause::Entropy)?);
    check_create_floor(ctx.env, platform, id).map_err(ChangeError::from)?;
    let (sender_sk, sender_pk) = derive_sender_keypair(ctx.rng).map_err(ChangeCause::Entropy)?;
    let (mk, bind, state_key) = prepare_rekey_keys(
        ctx.env,
        ctx.rng,
        platform,
        id,
        None,
        PendingOrigin::Create,
        ctx.created,
    )?;
    write_rekey_state(None, ctx.env, INITIAL_GENERATION, &state_key, ctx.created)?;
    let header = initial_header(platform, id, sender_pk, bind.id);
    Ok((header, bind, sender_sk, mk, state_key))
}

fn enroll_slot<'a>(
    ctx: &mut StageCtx<'_, '_>,
    header: &Header,
    binding: BindingKey,
    origin: PendingOrigin,
    slot: &'a NewSlot<'a>,
    forbidden: &[SlotId],
) -> Result<(SlotMaterial, EnrollInfo<'a>), ChangeCause> {
    let enrolled = prepare_new_slot(
        ctx.env,
        ctx.rng,
        header,
        origin,
        slot,
        forbidden,
        ctx.created,
    )?;
    let answer = fetch_binding(ctx.env, header, binding, enrolled.id)?;
    Ok(into_slot_material(enrolled, answer))
}

pub(super) fn stage_create(
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    platform: Platform,
    first: &NewSlot<'_>,
    created: &mut Created,
) -> Result<StagedCreate, StageError> {
    let mut ctx = StageCtx { env, rng, created };
    let (header, binding, sender_sk, mk, state_key) = create_identity(&mut ctx, platform)?;
    let (mat, info) = enroll_slot(
        &mut ctx,
        &header,
        binding,
        PendingOrigin::Create,
        first,
        &[],
    )?;
    let seal = StageSeal {
        header,
        binding,
        sender_sk,
        materials: vec![mat],
        target_mk: &mk,
        state_check: Some((INITIAL_GENERATION, &state_key)),
        enroll: Some(info),
    };
    let (bytes, parsed, slot_set) = seal_and_validate(&mut ctx, seal)?;
    Ok((bytes, parsed, slot_set, mk, binding, state_key))
}

pub(super) fn stage_add(
    store: &Store,
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    next_gen: u64,
    slot: &NewSlot<'_>,
    created: &mut Created,
) -> Result<StagedAdd, StageError> {
    let mut ctx = StageCtx { env, rng, created };
    let (hdr, binding) = (store.keyring().header(), store.binding_key());
    let mut materials = existing_slot_materials(store, ctx.env, None, binding)?;
    let info =
        maybe_enroll(store, &mut ctx, binding, Some(slot), &mut materials)?.expect("one slot");
    let count = materials.len();
    let seal = StageSeal {
        header: next_header(hdr, next_gen, hdr.state_gen, hdr.binding_id, count),
        binding,
        sender_sk: copy_sender_sk(&store.slot_set().sender_sk),
        materials,
        target_mk: store.master_key(),
        state_check: None,
        enroll: Some(info),
    };
    let (bytes, parsed, slot_set) = seal_and_validate(&mut ctx, seal)?;
    Ok((bytes, parsed, slot_set, info.0))
}

fn prepare_rekey_with_bindings(
    store: &Store,
    ctx: &mut StageCtx<'_, '_>,
    next_gen: u64,
    exclude: Option<SlotId>,
) -> Result<(MasterKey, BindingKey, StateKey, Vec<SlotMaterial>), StageError> {
    let (new_mk, bind, state_key) = prepare_rekey_keys(
        ctx.env,
        ctx.rng,
        store.platform(),
        store.store_id(),
        Some(store.binding_id()),
        PendingOrigin::Change,
        ctx.created,
    )?;
    let materials = existing_slot_materials(store, ctx.env, exclude, bind)?;
    write_rekey_state(Some(store), ctx.env, next_gen, &state_key, ctx.created)?;
    Ok((new_mk, bind, state_key, materials))
}

fn finish_rekey_stage(
    store: &Store,
    ctx: &mut StageCtx<'_, '_>,
    header: Header,
    materials: Vec<SlotMaterial>,
    new_keys: (MasterKey, BindingKey),
    state_key: StateKey,
    enroll: Option<EnrollInfo<'_>>,
) -> Result<StagedRekey, ChangeCause> {
    let next_gen = header.generation;
    let seal = StageSeal {
        header,
        binding: new_keys.1,
        sender_sk: copy_sender_sk(&store.slot_set().sender_sk),
        materials,
        target_mk: &new_keys.0,
        state_check: Some((next_gen, &state_key)),
        enroll,
    };
    let (bytes, parsed, slot_set) = seal_and_validate(ctx, seal)?;
    let new_id = enroll.map(|(id, _)| id);
    Ok((bytes, parsed, slot_set, new_keys, state_key, new_id))
}

pub(super) fn stage_rekey(
    store: &Store,
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    next_gen: u64,
    exclude: Option<SlotId>,
    enroll_new: Option<&NewSlot<'_>>,
    created: &mut Created,
) -> Result<StagedRekey, StageError> {
    let mut ctx = StageCtx { env, rng, created };
    let (new_mk, bind, state_key, mut materials) =
        prepare_rekey_with_bindings(store, &mut ctx, next_gen, exclude)?;
    let enroll = maybe_enroll(store, &mut ctx, bind, enroll_new, &mut materials)?;
    let hdr = store.keyring().header();
    let header = next_header(hdr, next_gen, next_gen, bind.id, materials.len());
    let staged = finish_rekey_stage(
        store,
        &mut ctx,
        header,
        materials,
        (new_mk, bind),
        state_key,
        enroll,
    )?;
    Ok(staged)
}

fn maybe_enroll<'a>(
    store: &Store,
    ctx: &mut StageCtx<'_, '_>,
    binding: BindingKey,
    enroll_new: Option<&'a NewSlot<'a>>,
    materials: &mut Vec<SlotMaterial>,
) -> Result<Option<EnrollInfo<'a>>, ChangeCause> {
    let Some(new_spec) = enroll_new else {
        return Ok(None);
    };
    let ids = store.slot_ids();
    let hdr = store.keyring().header();
    let (mat, info) = enroll_slot(ctx, hdr, binding, PendingOrigin::Change, new_spec, &ids)?;
    materials.push(mat);
    Ok(Some(info))
}
