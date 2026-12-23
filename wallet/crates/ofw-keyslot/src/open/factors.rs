//! Factor lookup, validation and output collection for opening a slot.

use super::types::{Inputs, MissingFloor, OpenError};
use crate::format::{FactorEntry, FactorKind, FactorParams, Header, Keyring, Platform, SlotRecord};
use crate::hardware::{binding::BindingKey, require_binding_adapter, require_factor_adapters};
use crate::keys::{BindingAnswer, FactorOutput, SlotId, StoreId};
use crate::keystore_calls::FILL_HIGH;
use crate::password::derive_password_output;
use crate::platform::Env;

pub(super) fn check_floor(
    env: &mut Env<'_>,
    header: &Header,
    missing: MissingFloor,
) -> Result<(), OpenError> {
    let backend = env.floor_for(header.platform);
    let Some(floor) = backend.map_err(OpenError::FloorUnreadable)? else {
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

/// Checks the password and every adapter that the slot needs, before the first prompt.
pub(super) fn check_slot_factors(
    env: &mut Env<'_>,
    platform: Platform,
    record: &SlotRecord,
    inputs: &Inputs<'_>,
) -> Result<(), OpenError> {
    if record
        .entries
        .iter()
        .any(|e| e.kind == FactorKind::Password)
    {
        let pwd = inputs.password.ok_or(OpenError::MissingPassword)?;
        pwd.validate().map_err(OpenError::Password)?;
    }
    let kinds = record.entries.iter().map(|entry| entry.kind);
    require_factor_adapters(env.keystore, kinds).map_err(OpenError::FactorKey)?;
    require_binding_adapter(env.keystore, platform).map_err(OpenError::BindingKey)
}

pub(super) fn collect_factor_outputs(
    env: &mut Env<'_>,
    keyring: &Keyring,
    record: &SlotRecord,
    inputs: &Inputs<'_>,
) -> Result<Vec<FactorOutput>, OpenError> {
    let mut outputs = Vec::with_capacity(record.entries.len());
    for entry in &record.entries {
        outputs.push(collect_one_output(
            env,
            keyring.header(),
            record.id,
            entry,
            inputs,
        )?);
    }
    Ok(outputs)
}

fn collect_one_output(
    env: &mut Env<'_>,
    header: &Header,
    slot_id: SlotId,
    entry: &FactorEntry,
    inputs: &Inputs<'_>,
) -> Result<FactorOutput, OpenError> {
    let store_id = header.store_id;
    match entry.kind {
        FactorKind::Keychain => read_keychain(env, store_id, slot_id, entry),
        FactorKind::Password => {
            let pwd = inputs.password.ok_or(OpenError::MissingPassword)?;
            let FactorParams::Password(params) = entry.params else {
                return Err(OpenError::WrapFailed);
            };
            derive_password_output(pwd, entry.salt, params).map_err(OpenError::Password)
        }
        FactorKind::PhonePin
        | FactorKind::Fingerprint
        | FactorKind::TouchId
        | FactorKind::SecurityKey => crate::FactorId::new(header, slot_id, entry.salt)
            .output(env.keystore, entry, FILL_HIGH)
            .map_err(OpenError::FactorKey),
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
    binding: &mut BindingKey,
) -> Result<Option<BindingAnswer>, OpenError> {
    let header = keyring.header();
    if !header.platform.is_signer() {
        return Ok(None);
    }
    binding
        .answer(
            env.keystore,
            header.platform,
            header.store_id,
            slot,
            FILL_HIGH,
        )
        .map(Some)
        .map_err(OpenError::BindingKey)
}
