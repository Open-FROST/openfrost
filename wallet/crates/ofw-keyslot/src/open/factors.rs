//! Factor lookup, validation and output collection for opening a slot.

use super::types::{Inputs, MissingFloor, OpenError};
use crate::derive::{bind_message, factor_message};
use crate::format::{FactorEntry, FactorKind, FactorParams, Header, Keyring, Platform, SlotRecord};
use crate::keys::{BindingAnswer, FactorOutput, SlotId, StoreId};
use crate::keystore_calls::{answer_checked, FILL_HIGH};
use crate::password::derive_password_output;
use crate::platform::{binding_alias, factor_alias, Env};

pub(super) fn check_floor(
    env: &mut Env<'_>,
    header: &Header,
    missing: MissingFloor,
) -> Result<(), OpenError> {
    if header.platform != Platform::Desktop {
        return Ok(());
    }
    let Some(floor) = env.floor.as_deref_mut() else {
        return Ok(());
    };
    match floor
        .read(&header.store_id)
        .map_err(OpenError::FloorUnreadable)?
    {
        Some(seen) if header.generation < seen => Err(OpenError::BelowFloor),
        Some(_) => Ok(()),
        None => match missing {
            MissingFloor::Refuse => Err(OpenError::FloorMissing),
            MissingFloor::Accept => Ok(()),
        },
    }
}

pub(super) fn check_disk_keyring(env: &mut Env<'_>, keyring: &Keyring) -> Result<(), OpenError> {
    let on_disk = env.root.read_keyring().map_err(OpenError::Io)?;
    if on_disk.as_deref() != Some(keyring.to_bytes().as_slice()) {
        return Err(OpenError::KeyringChanged);
    }
    Ok(())
}

pub(super) fn find_slot(keyring: &Keyring, slot: SlotId) -> Result<&SlotRecord, OpenError> {
    keyring
        .slots()
        .iter()
        .find(|record| record.id == slot)
        .ok_or(OpenError::SlotNotFound)
}

pub(super) fn check_slot_factors(
    record: &SlotRecord,
    inputs: &Inputs<'_>,
) -> Result<(), OpenError> {
    let mut needs_password = false;
    for entry in &record.entries {
        match entry.kind {
            FactorKind::PhonePin | FactorKind::Fingerprint | FactorKind::Keychain => {}
            FactorKind::Password => needs_password = true,
            unsupported => return Err(OpenError::UnsupportedFactor(unsupported)),
        }
    }
    if needs_password {
        let pwd = inputs.password.ok_or(OpenError::MissingPassword)?;
        pwd.validate().map_err(OpenError::Password)?;
    }
    Ok(())
}

pub(super) fn collect_factor_outputs(
    env: &mut Env<'_>,
    keyring: &Keyring,
    record: &SlotRecord,
    inputs: &Inputs<'_>,
) -> Result<Vec<FactorOutput>, OpenError> {
    let store_id = keyring.header().store_id;
    let mut outputs = Vec::with_capacity(record.entries.len());
    for entry in &record.entries {
        outputs.push(collect_one_output(env, store_id, record.id, entry, inputs)?);
    }
    Ok(outputs)
}

fn collect_one_output(
    env: &mut Env<'_>,
    store_id: StoreId,
    slot_id: SlotId,
    entry: &FactorEntry,
    inputs: &Inputs<'_>,
) -> Result<FactorOutput, OpenError> {
    match entry.kind {
        FactorKind::PhonePin | FactorKind::Fingerprint => {
            let alias = factor_alias(slot_id, entry.kind, entry.salt);
            let msg = factor_message(store_id, slot_id, entry.kind, entry.salt);
            let mut out = FactorOutput::zeroed();
            answer_checked(env.keystore, &alias, &msg, out.as_mut_bytes(), FILL_HIGH)
                .map_err(OpenError::FactorKey)?;
            Ok(out)
        }
        FactorKind::Keychain => read_keychain(env, store_id, slot_id, entry),
        FactorKind::Password => {
            let pwd = inputs.password.ok_or(OpenError::MissingPassword)?;
            let FactorParams::Password(params) = entry.params else {
                return Err(OpenError::WrapFailed);
            };
            derive_password_output(pwd, entry.salt, params).map_err(OpenError::Password)
        }
        unsupported => Err(OpenError::UnsupportedFactor(unsupported)),
    }
}

fn read_keychain(
    env: &mut Env<'_>,
    store: StoreId,
    slot: SlotId,
    entry: &FactorEntry,
) -> Result<FactorOutput, OpenError> {
    let names = crate::keychain_names(store, slot, entry.salt);
    let adapter = env
        .keystore
        .keychain()
        .ok_or(OpenError::FactorKey(crate::KeyError::Unavailable))?;
    let mut secret = ofw_secret::Secret::zeroed(crate::keys::KEY_LEN);
    #[cfg(test)]
    crate::keychain::fake::observe(&mut secret);
    let len = adapter
        .read(&names, secret.as_mut_bytes())
        .map_err(OpenError::FactorKey)?;
    if len != secret.len() {
        return Err(OpenError::FactorKey(crate::KeyError::InvalidSecretLength));
    }
    crate::derive_keychain_output(secret).map_err(OpenError::FactorKey)
}

pub(super) fn collect_binding(
    env: &mut Env<'_>,
    keyring: &Keyring,
    slot: SlotId,
) -> Result<Option<BindingAnswer>, OpenError> {
    let header = keyring.header();
    if header.platform != Platform::Phone {
        return Ok(None);
    }
    let alias = binding_alias(header.binding_id);
    let msg = bind_message(header.store_id, header.binding_id, slot);
    let mut answer = BindingAnswer::zeroed();
    answer_checked(env.keystore, &alias, &msg, answer.as_mut_bytes(), FILL_HIGH)
        .map_err(OpenError::BindingKey)?;
    Ok(Some(answer))
}
