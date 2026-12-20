//! Enrollment validation, hardware key creation and two-pass round-trip verification.

use super::{ChangeCause, NewFactor, NewSlot, SlotConfigError};
use crate::commit::Created;
use crate::derive::{
    derive_slot_public_key, factor_message, slot_seed, slot_transcript, TRANSCRIPT_LEN,
};
use crate::entropy::{draw_array, Draw, Entropy};
use crate::format::{
    FactorEntry, FactorKind, FactorParams, Keyring, PasswordParams, Platform, SlotRecord,
    MAX_FACTORS, MIN_FACTORS, STATIC_HEADER_LEN, WRAP_CT_LEN,
};
use crate::keychain::{enroll_keychain, keychain_names};
use crate::keys::{FactorOutput, MasterKey, RecipientPk, Salt, SlotId, StoreId, POINT_LEN};
use crate::keystore_calls::{answer_checked, FILL_LOW};
use crate::open::{Inputs, OpenError};
use crate::password::{derive_password_output, Password};
use crate::platform::{factor_alias, Env, KeyRole};
use crate::slot_set::OpenedSlotSet;
use crate::store::Store;

/// Prepared new slot after first factor pass, ready to seal into the candidate keyring.
pub(super) struct EnrolledSlot<'a> {
    pub(super) id: SlotId,
    pub(super) entries: Vec<FactorEntry>,
    pub(super) transcript: [u8; TRANSCRIPT_LEN],
    pub(super) recipient_pk: RecipientPk,
    pub(super) retyped_password: Option<&'a Password>,
}

/// Validates a [`NewSlot`] before creating any hardware key or state directory.
pub(super) fn validate_new_slot(
    platform: Platform,
    slot: &NewSlot<'_>,
) -> Result<(), SlotConfigError> {
    if !(MIN_FACTORS..=MAX_FACTORS).contains(&slot.factors.len()) {
        return Err(SlotConfigError::BadFactorCount);
    }
    let mut seen = std::collections::BTreeSet::new();
    for factor in slot.factors {
        let kind = factor.kind();
        if !kind.allowed_on(platform) {
            return Err(SlotConfigError::DisallowedFactor);
        }
        if !seen.insert(kind) {
            return Err(SlotConfigError::DuplicateFactorKind);
        }
        if let NewFactor::Password { typed, retyped } = factor {
            typed.validate().map_err(SlotConfigError::Password)?;
            retyped.validate().map_err(SlotConfigError::Password)?;
        }
    }
    Ok(())
}

impl NewFactor<'_> {
    fn kind(&self) -> FactorKind {
        match self {
            Self::PhonePin => FactorKind::PhonePin,
            Self::Fingerprint => FactorKind::Fingerprint,
            Self::Password { .. } => FactorKind::Password,
            Self::Keychain => FactorKind::Keychain,
        }
    }
}

/// Draws ids and salts, creates hardware keys and runs enrollment's first factor pass.
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_new_slot<'a>(
    env: &mut Env<'_>,
    rng: &mut dyn Entropy,
    store_id: StoreId,
    static_header: &[u8; STATIC_HEADER_LEN],
    slot: &'a NewSlot<'a>,
    forbidden_ids: &[SlotId],
    created: &mut Created,
) -> Result<EnrolledSlot<'a>, ChangeCause> {
    let id = draw_unique_slot_id(rng, forbidden_ids)?;
    let mut specs = draw_factors(rng, slot.factors)?;
    specs.sort_by_key(|(entry, _)| (entry.kind.code(), entry.salt));
    create_factor_keys(env, id, &specs, created)?;
    let (entries, outputs) = run_first_pass(env, store_id, id, specs)?;
    let transcript = slot_transcript(static_header, &slot_description_bytes(id, &entries));
    let seed = slot_seed(&transcript, &outputs);
    deposit_keychain(env, store_id, id, &entries, &outputs, created)?;
    drop(outputs);
    let recipient_pk = derive_slot_public_key(&seed);
    drop(seed);
    let retyped_password = slot.factors.iter().find_map(retyped);
    Ok(EnrolledSlot {
        id,
        entries,
        transcript,
        recipient_pk,
        retyped_password,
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

enum Source<'a> {
    Hardware,
    Password(&'a Password),
    Keychain(ofw_secret::Secret),
}

fn draw_factors<'a>(
    rng: &mut dyn Entropy,
    factors: &[NewFactor<'a>],
) -> Result<Vec<(FactorEntry, Source<'a>)>, ChangeCause> {
    let mut specs = Vec::with_capacity(factors.len());
    for factor in factors {
        let (params, source) = match factor {
            NewFactor::Keychain => {
                let (entry, secret) = enroll_keychain(rng).map_err(ChangeCause::Entropy)?;
                specs.push((entry, Source::Keychain(secret)));
                continue;
            }
            NewFactor::Password { typed, .. } => (
                FactorParams::Password(PasswordParams::PINNED),
                Source::Password(typed),
            ),
            NewFactor::PhonePin | NewFactor::Fingerprint => (FactorParams::None, Source::Hardware),
        };
        let salt = Salt::new(draw_array(rng, Draw::FactorSalt).map_err(ChangeCause::Entropy)?);
        let entry = FactorEntry {
            kind: factor.kind(),
            salt,
            params,
        };
        specs.push((entry, source));
    }
    Ok(specs)
}

fn create_factor_keys(
    env: &mut Env<'_>,
    slot_id: SlotId,
    specs: &[(FactorEntry, Source<'_>)],
    created: &mut Created,
) -> Result<(), ChangeCause> {
    for (entry, _) in specs {
        let role = match entry.kind {
            FactorKind::PhonePin => KeyRole::PhonePin,
            FactorKind::Fingerprint => KeyRole::Fingerprint,
            _ => continue,
        };
        let alias = factor_alias(slot_id, entry.kind, entry.salt);
        // An adapter can make the key and then fail a check, so the alias is recorded first and
        // a rollback deletes the key either way.
        created.new_factor_aliases.push(alias.clone());
        env.keystore
            .create(&alias, role)
            .map_err(ChangeCause::Keystore)?;
    }
    Ok(())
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
    store_id: StoreId,
    slot_id: SlotId,
    specs: Vec<(FactorEntry, Source<'_>)>,
) -> Result<(Vec<FactorEntry>, Vec<FactorOutput>), ChangeCause> {
    let mut entries = Vec::with_capacity(specs.len());
    let mut outputs = Vec::with_capacity(specs.len());
    for (entry, source) in specs {
        let output = match source {
            Source::Hardware => {
                let alias = factor_alias(slot_id, entry.kind, entry.salt);
                let msg = factor_message(store_id, slot_id, entry.kind, entry.salt);
                let mut out = FactorOutput::zeroed();
                answer_checked(env.keystore, &alias, &msg, out.as_mut_bytes(), FILL_LOW)
                    .map_err(ChangeCause::Keystore)?;
                out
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
) -> Result<OpenedSlotSet, ChangeCause> {
    let inputs = Inputs { password: retyped };
    let (opened, _) =
        Store::open_without_floor(env, parsed, slot_id, &inputs).map_err(map_open_err)?;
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
