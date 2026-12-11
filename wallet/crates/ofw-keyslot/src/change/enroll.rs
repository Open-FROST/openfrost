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
    let (mut seen_pin, mut seen_fp, mut seen_pwd) = (false, false, false);
    for factor in slot.factors {
        match factor {
            NewFactor::PhonePin => {
                check_phone_only(platform)?;
                mark_unique(&mut seen_pin)?;
            }
            NewFactor::Fingerprint => {
                check_phone_only(platform)?;
                mark_unique(&mut seen_fp)?;
            }
            NewFactor::Password { typed, retyped } => {
                mark_unique(&mut seen_pwd)?;
                typed.validate().map_err(SlotConfigError::Password)?;
                retyped.validate().map_err(SlotConfigError::Password)?;
            }
        }
    }
    Ok(())
}

fn check_phone_only(platform: Platform) -> Result<(), SlotConfigError> {
    if platform != Platform::Phone {
        return Err(SlotConfigError::DisallowedFactor);
    }
    Ok(())
}

fn mark_unique(flag: &mut bool) -> Result<(), SlotConfigError> {
    if *flag {
        return Err(SlotConfigError::DuplicateFactorKind);
    }
    *flag = true;
    Ok(())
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
    let mut specs = draw_factor_salts(rng, slot.factors)?;
    specs.sort_by_key(|(kind, salt, _)| (kind.code(), *salt));
    create_factor_keys(env, id, &specs, created)?;
    let entries = build_entries(&specs);
    let transcript = slot_transcript(static_header, &slot_description_bytes(id, &entries));
    let outputs = run_first_pass(env, store_id, id, &specs)?;
    let seed = slot_seed(&transcript, &outputs);
    drop(outputs);
    let recipient_pk = derive_slot_public_key(&seed);
    drop(seed);
    Ok(EnrolledSlot {
        id,
        entries,
        transcript,
        recipient_pk,
        retyped_password: find_retyped_password(&specs),
    })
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

fn find_retyped_password<'a>(
    specs: &[(FactorKind, Salt, &'a NewFactor<'a>)],
) -> Option<&'a Password> {
    specs.iter().find_map(|(_, _, factor)| match factor {
        NewFactor::Password { retyped, .. } => Some(*retyped),
        _ => None,
    })
}

fn draw_factor_salts<'a>(
    rng: &mut dyn Entropy,
    factors: &'a [NewFactor<'a>],
) -> Result<Vec<(FactorKind, Salt, &'a NewFactor<'a>)>, ChangeCause> {
    let mut specs = Vec::with_capacity(factors.len());
    for factor in factors {
        let kind = match factor {
            NewFactor::PhonePin => FactorKind::PhonePin,
            NewFactor::Fingerprint => FactorKind::Fingerprint,
            NewFactor::Password { .. } => FactorKind::Password,
        };
        let salt = Salt::new(draw_array(rng, Draw::FactorSalt).map_err(ChangeCause::Entropy)?);
        specs.push((kind, salt, factor));
    }
    Ok(specs)
}

fn create_factor_keys(
    env: &mut Env<'_>,
    slot_id: SlotId,
    specs: &[(FactorKind, Salt, &NewFactor<'_>)],
    created: &mut Created,
) -> Result<(), ChangeCause> {
    for &(kind, salt, _) in specs {
        let role = match kind {
            FactorKind::PhonePin => KeyRole::PhonePin,
            FactorKind::Fingerprint => KeyRole::Fingerprint,
            _ => continue,
        };
        let alias = factor_alias(slot_id, kind, salt);
        // An adapter can make the key and then fail a check, so the alias is recorded first and
        // a rollback deletes the key either way.
        created.new_factor_aliases.push(alias.clone());
        env.keystore
            .create(&alias, role)
            .map_err(ChangeCause::Keystore)?;
    }
    Ok(())
}

fn build_entries(specs: &[(FactorKind, Salt, &NewFactor<'_>)]) -> Vec<FactorEntry> {
    specs
        .iter()
        .map(|&(kind, salt, _)| FactorEntry {
            kind,
            salt,
            params: match kind {
                FactorKind::Password => FactorParams::Password(PasswordParams::PINNED),
                _ => FactorParams::None,
            },
        })
        .collect()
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
    specs: &[(FactorKind, Salt, &NewFactor<'_>)],
) -> Result<Vec<FactorOutput>, ChangeCause> {
    let mut outputs = Vec::with_capacity(specs.len());
    for &(kind, salt, factor) in specs {
        let output = match factor {
            NewFactor::PhonePin | NewFactor::Fingerprint => {
                let alias = factor_alias(slot_id, kind, salt);
                let msg = factor_message(store_id, slot_id, kind, salt);
                let mut out = FactorOutput::zeroed();
                answer_checked(env.keystore, &alias, &msg, out.as_mut_bytes(), FILL_LOW)
                    .map_err(ChangeCause::Keystore)?;
                out
            }
            NewFactor::Password { typed, .. } => {
                derive_password_output(typed, salt, PasswordParams::PINNED)
                    .map_err(ChangeCause::Password)?
            }
        };
        outputs.push(output);
    }
    Ok(outputs)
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
