use super::{
    ChangeCause, Created, Draw, Entropy, Env, FactorEntry, FactorKind, FactorParams, Header,
    NewFactor, Password, PasswordParams, PendingOrigin, Salt, SlotId,
};
use crate::{enroll_keychain, entropy::draw_array, factor_alias, KeyRole};
use crate::{hardware::EnclaveKey, EnclaveRole, FactorId, KeyError};
use std::collections::BTreeSet;

pub(super) enum Source<'a> {
    Hardware,
    SecurityKey(bool),
    TouchId,
    Password(&'a Password),
    Keychain(ofw_secret::Secret),
}

/// Draws every factor in the caller's order, so the user meets the devices in that order too.
pub(super) fn draw_factors<'a>(
    rng: &mut dyn Entropy,
    factors: &[NewFactor<'a>],
) -> Result<Vec<(FactorEntry, Source<'a>)>, ChangeCause> {
    let mut specs = Vec::with_capacity(factors.len());
    let mut seen = BTreeSet::new();
    for factor in factors {
        let spec = draw_factor(rng, factor)?;
        if !seen.insert(canonical_order(&spec.0)) {
            return Err(ChangeCause::ValidationFailed);
        }
        specs.push(spec);
    }
    Ok(specs)
}

/// The order of entries in a slot record.
fn canonical_order(entry: &FactorEntry) -> (u8, Salt) {
    (entry.kind.code(), entry.salt)
}

fn draw_factor<'a>(
    rng: &mut dyn Entropy,
    factor: &NewFactor<'a>,
) -> Result<(FactorEntry, Source<'a>), ChangeCause> {
    let (params, source) = match factor {
        NewFactor::Keychain => {
            let (entry, secret) = enroll_keychain(rng).map_err(ChangeCause::Entropy)?;
            return Ok((entry, Source::Keychain(secret)));
        }
        NewFactor::Password { typed, .. } => (
            FactorParams::Password(PasswordParams::PINNED),
            Source::Password(typed),
        ),
        NewFactor::SecurityKey { require_uv } => {
            (FactorParams::None, Source::SecurityKey(*require_uv))
        }
        NewFactor::TouchId => (FactorParams::None, Source::TouchId),
        NewFactor::PhonePin | NewFactor::Fingerprint => (FactorParams::None, Source::Hardware),
    };
    let salt = Salt::new(draw_array(rng, Draw::FactorSalt).map_err(ChangeCause::Entropy)?);
    let entry = FactorEntry {
        kind: factor.kind(),
        salt,
        params,
    };
    Ok((entry, source))
}

/// Creates the platform keys, then each credential in the caller's order, and then puts the
/// complete entries in the record's order.
///
/// The user takes part only after the platform accepted every key and the root its pending record.
pub(super) fn create_factor_keys(
    env: &mut Env<'_>,
    header: &Header,
    origin: PendingOrigin,
    slot_id: SlotId,
    specs: &mut [(FactorEntry, Source<'_>)],
    created: &mut Created,
) -> Result<(), ChangeCause> {
    for (entry, source) in specs.iter_mut() {
        let id = FactorId::new(header, slot_id, entry.salt);
        match source {
            Source::TouchId => entry.params = touch_id_key(env, id, origin, created)?,
            Source::Hardware => phone_key(env, slot_id, entry, created)?,
            _ => {}
        }
    }
    for (entry, source) in specs.iter_mut() {
        if let Source::SecurityKey(uv) = source {
            let id = FactorId::new(header, slot_id, entry.salt);
            entry.params = credential(env, id, *uv)?;
        }
    }
    specs.sort_by_key(|(entry, _)| canonical_order(entry));
    Ok(())
}

fn touch_id_key(
    env: &mut Env<'_>,
    id: FactorId,
    origin: PendingOrigin,
    created: &mut Created,
) -> Result<FactorParams, ChangeCause> {
    let (tag, role) = (id.touch_id_tag(), EnclaveRole::TouchId);
    let enclave_pk = EnclaveKey::create(env, id.platform, id.store, origin, tag, role, created)?;
    Ok(FactorParams::TouchId { enclave_pk })
}

fn credential(env: &mut Env<'_>, id: FactorId, uv: bool) -> Result<FactorParams, ChangeCause> {
    let adapter = env
        .keystore
        .security_key()
        .ok_or(ChangeCause::Keystore(KeyError::Unavailable))?;
    let params = adapter.create(id, uv).map_err(ChangeCause::Keystore)?;
    if !params.valid_for(uv) {
        return Err(ChangeCause::ValidationFailed);
    }
    Ok(FactorParams::SecurityKey(params))
}

fn phone_key(
    env: &mut Env<'_>,
    slot_id: SlotId,
    entry: &FactorEntry,
    created: &mut Created,
) -> Result<(), ChangeCause> {
    let role = match entry.kind {
        FactorKind::PhonePin => KeyRole::PhonePin,
        FactorKind::Fingerprint => KeyRole::Fingerprint,
        _ => return Err(ChangeCause::ValidationFailed),
    };
    let alias = factor_alias(slot_id, entry.kind, entry.salt);
    // An adapter can make the key and then fail a check, so the alias is recorded first and
    // a rollback deletes the key either way.
    created.new_factor_aliases.push(alias.clone());
    env.keystore
        .create(&alias, role)
        .map_err(ChangeCause::Keystore)
}
