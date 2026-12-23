//! Enrollment validation, hardware key creation and two-pass round-trip verification.

mod specs;
use super::{ChangeCause, ChangeError, NewFactor, NewSlot, SlotConfigError};
use crate::commit::Created;
use crate::derive::{derive_slot_public_key, slot_seed, slot_transcript, TRANSCRIPT_LEN};
use crate::entropy::{draw_array, Draw, Entropy};
use crate::format::{
    FactorEntry, FactorKind, FactorParams, Header, Keyring, PasswordParams, Platform, SlotRecord,
    MAX_SECURITY_KEYS_PER_SLOT, MIN_FACTORS, WRAP_CT_LEN,
};
use crate::hardware::{binding::BindingKey, require_binding_adapter, require_factor_adapters};
use crate::keychain::keychain_names;
use crate::keys::{FactorOutput, MasterKey, RecipientPk, Salt, SlotId, StoreId, POINT_LEN};
use crate::keystore_calls::FILL_LOW;
use crate::open::{Inputs, OpenError};
use crate::password::{derive_password_output, Password};
use crate::pending::PendingOrigin;
use crate::platform::Env;
use crate::slot_set::OpenedSlotSet;
use crate::store::Store;
use specs::{create_factor_keys, draw_factors, Source};

/// Prepared new slot after first factor pass, ready to seal into the candidate keyring.
pub(super) struct EnrolledSlot<'a> {
    pub(super) id: SlotId,
    pub(super) entries: Vec<FactorEntry>,
    pub(super) transcript: [u8; TRANSCRIPT_LEN],
    pub(super) recipient_pk: RecipientPk,
    pub(super) retyped_password: Option<&'a Password>,
}

/// Validates a [`NewSlot`] before creating any hardware key or state directory.
fn validate_new_slot(platform: Platform, slot: &NewSlot<'_>) -> Result<(), SlotConfigError> {
    if !(MIN_FACTORS..=platform.max_factors()).contains(&slot.factors.len()) {
        return Err(SlotConfigError::BadFactorCount);
    }
    let mut security_keys = 0;
    let mut seen = std::collections::BTreeSet::new();
    for factor in slot.factors {
        let kind = factor.kind();
        if !kind.allowed_on(platform) {
            return Err(SlotConfigError::DisallowedFactor);
        }
        if kind == FactorKind::SecurityKey {
            security_keys += 1;
            if security_keys > MAX_SECURITY_KEYS_PER_SLOT {
                return Err(SlotConfigError::BadFactorCount);
            }
        } else if !seen.insert(kind) {
            return Err(SlotConfigError::DuplicateFactorKind);
        }
        if let NewFactor::Password { typed, retyped } = factor {
            typed.validate().map_err(SlotConfigError::Password)?;
            retyped.validate().map_err(SlotConfigError::Password)?;
        }
    }
    Ok(())
}

/// Validates a [`NewSlot`] and checks that the platform has every adapter it needs.
pub(super) fn check_new_slot(
    env: &mut Env<'_>,
    platform: Platform,
    slot: &NewSlot<'_>,
) -> Result<(), ChangeError> {
    validate_new_slot(platform, slot).map_err(ChangeError::InvalidSlot)?;
    let kinds = slot.factors.iter().map(NewFactor::kind);
    require_factor_adapters(env.keystore, kinds)
        .and_then(|()| require_binding_adapter(env.keystore, platform))
        .map_err(|err| ChangeError::NotCommitted(ChangeCause::Keystore(err)))
}

impl NewFactor<'_> {
    fn kind(&self) -> FactorKind {
        match self {
            Self::PhonePin => FactorKind::PhonePin,
            Self::Fingerprint => FactorKind::Fingerprint,
            Self::Password { .. } => FactorKind::Password,
            Self::Keychain => FactorKind::Keychain,
            Self::SecurityKey { .. } => FactorKind::SecurityKey,
            Self::TouchId => FactorKind::TouchId,
        }
    }
}

/// Draws ids and salts, creates hardware keys and runs enrollment's first factor pass.
pub(super) fn prepare_new_slot<'a>(
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    header: &Header,
    origin: PendingOrigin,
    slot: &'a NewSlot<'a>,
    forbidden_ids: &[SlotId],
    created: &mut Created,
) -> Result<EnrolledSlot<'a>, ChangeCause> {
    let id = draw_unique_slot_id(rng, forbidden_ids)?;
    let mut specs = draw_factors(rng, slot.factors)?;
    create_factor_keys(env, header, origin, id, &mut specs, created)?;
    let (entries, outputs) = run_first_pass(env, header, id, specs)?;
    let desc = slot_description_bytes(id, &entries);
    let transcript = slot_transcript(&header.static_bytes(), &desc);
    let seed = slot_seed(&transcript, &outputs);
    deposit_keychain(env, header.store_id, id, &entries, &outputs, created)?;
    drop(outputs);
    let recipient_pk = derive_slot_public_key(&seed);
    drop(seed);
    Ok(EnrolledSlot {
        id,
        entries,
        transcript,
        recipient_pk,
        retyped_password: slot.factors.iter().find_map(retyped),
    })
}

fn retyped<'a>(factor: &NewFactor<'a>) -> Option<&'a Password> {
    match factor {
        NewFactor::Password { retyped, .. } => Some(*retyped),
        _ => None,
    }
}

fn draw_unique_slot_id(
    rng: &mut dyn Entropy,
    forbidden_ids: &[SlotId],
) -> Result<SlotId, ChangeCause> {
    let id = SlotId::new(draw_array(rng, Draw::SlotId).map_err(ChangeCause::Entropy)?);
    if forbidden_ids.contains(&id) {
        return Err(ChangeCause::SlotIdCollision);
    }
    Ok(id)
}

fn deposit_keychain(
    env: &mut Env<'_>,
    store: StoreId,
    slot: SlotId,
    entries: &[FactorEntry],
    outputs: &[FactorOutput],
    created: &mut Created,
) -> Result<(), ChangeCause> {
    for (entry, output) in entries.iter().zip(outputs) {
        if entry.kind == FactorKind::Keychain {
            let names = keychain_names(store, slot, entry.salt);
            let adapter = env
                .keystore
                .keychain()
                .ok_or(ChangeCause::Keystore(crate::KeyError::Unavailable))?;
            adapter
                .deposit(&names, entry, output.secret())
                .map_err(ChangeCause::Keystore)?;
            // Only a successful insert belongs to this change. Never roll back a collision.
            created.new_keychain = Some((store, slot, entry.salt));
        }
    }
    Ok(())
}

fn slot_description_bytes(id: SlotId, entries: &[FactorEntry]) -> Vec<u8> {
    let dummy = SlotRecord {
        id,
        entries: entries.to_vec(),
        enc: [0; POINT_LEN],
        ct: [0; WRAP_CT_LEN],
    };
    dummy.description()
}

fn run_first_pass(
    env: &mut Env<'_>,
    header: &Header,
    slot_id: SlotId,
    specs: Vec<(FactorEntry, Source<'_>)>,
) -> Result<(Vec<FactorEntry>, Vec<FactorOutput>), ChangeCause> {
    let mut entries = Vec::with_capacity(specs.len());
    let mut outputs = Vec::with_capacity(specs.len());
    for (entry, source) in specs {
        let output = match source {
            Source::Hardware | Source::TouchId | Source::SecurityKey(_) => {
                crate::FactorId::new(header, slot_id, entry.salt)
                    .output(env.keystore, &entry, FILL_LOW)
                    .map_err(ChangeCause::Keystore)?
            }
            Source::Password(typed) => {
                derive_password_output(typed, entry.salt, PasswordParams::PINNED)
                    .map_err(ChangeCause::Password)?
            }
            Source::Keychain(secret) => FactorOutput::from_secret(secret),
        };
        entries.push(entry);
        outputs.push(output);
    }
    Ok((entries, outputs))
}

/// Runs enrollment's second factor pass against the parsed keyring and checks the master key.
pub(super) fn verify_enrollment(
    env: &mut Env<'_>,
    parsed: &Keyring,
    slot_id: SlotId,
    retyped: Option<&Password>,
    target_mk: &MasterKey,
    binding: BindingKey,
) -> Result<OpenedSlotSet, ChangeCause> {
    let inputs = Inputs { password: retyped };
    let (opened, _) =
        Store::open_without_floor(env, parsed, slot_id, &inputs, binding).map_err(map_open_err)?;
    if !bool::from(opened.master_key().ct_eq(target_mk)) {
        return Err(ChangeCause::EnrollmentFailed);
    }
    Ok(opened.into_slot_set())
}

fn map_open_err(err: OpenError) -> ChangeCause {
    match err {
        OpenError::FactorKey(e) | OpenError::BindingKey(e) => ChangeCause::Keystore(e),
        OpenError::Password(e) => ChangeCause::Password(e),
        _ => ChangeCause::EnrollmentFailed,
    }
}
