//! Hostile-input parser for format 1 keyrings.

use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::Deserializable;

use super::cursor::Cursor;
use super::factor::{FIDO_PARAMS_FIXED_LEN, PASSWORD_PARAMS_LEN, TRANSPORTS_MASK};
use super::{
    expected_sealed_slot_set_len, FactorEntry, FactorKind, FactorParams, FidoUv, FormatError,
    Header, Keyring, PasswordParams, Platform, SecurityKeyParams, SlotRecord, FORMAT_VERSION,
    KEYRING_MAGIC, MAX_FIDO_CRED_ID_LEN, MAX_KEYRING_LEN, MAX_SECURITY_KEYS_PER_SLOT, MAX_SLOTS,
    MIN_FACTORS, MIN_FIDO_CRED_ID_LEN, MIN_SLOTS, PASSWORD_ALGORITHM_ARGON2ID, WRAP_CT_LEN,
};
use crate::keys::{BindingId, Salt, SlotId, StoreId, ID_LEN, POINT_LEN, SALT_LEN};

/// Leading SEC1 byte for uncompressed P-256 points.
const UNCOMPRESSED_POINT_PREFIX: u8 = 0x04;

/// Number of factor kinds defined by format 1 (0x01..=0x06).
const FACTOR_KIND_COUNT: usize = 6;

pub(super) fn parse_keyring(
    bytes: &[u8],
    expected_platform: Platform,
) -> Result<Keyring, FormatError> {
    if bytes.len() > MAX_KEYRING_LEN {
        return Err(FormatError::FileTooLarge);
    }
    let mut cur = Cursor::new(bytes);
    let header = parse_header(&mut cur, expected_platform)?;
    let slots = parse_slots(&mut cur, header.platform, usize::from(header.slot_count))?;
    let sealed_slot_set = parse_sealed_slot_set(&mut cur, slots.len())?;
    if !cur.is_empty() {
        return Err(FormatError::TrailingBytes);
    }
    Ok(Keyring::from_parts(header, slots, sealed_slot_set))
}

fn parse_static_header(
    cur: &mut Cursor<'_>,
    expected_platform: Platform,
) -> Result<(Platform, StoreId, [u8; POINT_LEN]), FormatError> {
    let magic = cur.take_array::<4>(FormatError::TruncatedHeader)?;
    if magic != KEYRING_MAGIC {
        return Err(FormatError::BadMagic);
    }
    if cur.take_u8(FormatError::TruncatedHeader)? != FORMAT_VERSION {
        return Err(FormatError::UnsupportedFormat);
    }
    let platform = Platform::from_code(cur.take_u8(FormatError::TruncatedHeader)?)
        .ok_or(FormatError::UnknownPlatform)?;
    if platform != expected_platform {
        return Err(FormatError::WrongPlatform);
    }
    let store_id = StoreId::new(cur.take_array::<ID_LEN>(FormatError::TruncatedHeader)?);
    let sender_pk = cur.take_array::<POINT_LEN>(FormatError::TruncatedHeader)?;
    validate_public_point(&sender_pk, FormatError::InvalidSenderKey)?;
    Ok((platform, store_id, sender_pk))
}

fn parse_header(cur: &mut Cursor<'_>, expected_platform: Platform) -> Result<Header, FormatError> {
    let (platform, store_id, sender_pk) = parse_static_header(cur, expected_platform)?;
    let generation = cur.take_u64_le(FormatError::TruncatedHeader)?;
    let state_gen = cur.take_u64_le(FormatError::TruncatedHeader)?;
    validate_generations(generation, state_gen)?;
    let binding_id = BindingId::new(cur.take_array::<ID_LEN>(FormatError::TruncatedHeader)?);
    if platform == Platform::Desktop && !binding_id.is_zero() {
        return Err(FormatError::NonZeroDesktopBindingId);
    }
    #[cfg(feature = "mac-signer")]
    if platform == Platform::MacSigner && binding_id.is_zero() {
        return Err(FormatError::ZeroMacBindingId);
    }
    let slot_count = cur.take_u8(FormatError::TruncatedHeader)?;
    if !(MIN_SLOTS..=MAX_SLOTS).contains(&usize::from(slot_count)) {
        return Err(FormatError::BadSlotCount);
    }
    Ok(Header {
        platform,
        store_id,
        sender_pk,
        generation,
        state_gen,
        binding_id,
        slot_count,
    })
}

fn validate_generations(generation: u64, state_gen: u64) -> Result<(), FormatError> {
    if generation == 0 {
        return Err(FormatError::ZeroGeneration);
    }
    if state_gen == 0 {
        return Err(FormatError::ZeroStateGen);
    }
    if state_gen > generation {
        return Err(FormatError::StateGenAboveGeneration);
    }
    Ok(())
}

fn parse_slots(
    cur: &mut Cursor<'_>,
    platform: Platform,
    count: usize,
) -> Result<Vec<SlotRecord>, FormatError> {
    let mut slots = Vec::with_capacity(count);
    let mut prev_id: Option<SlotId> = None;
    for _ in 0..count {
        let slot = parse_slot(cur, platform)?;
        if let Some(prev) = prev_id {
            if slot.id <= prev {
                return Err(FormatError::SlotOrder);
            }
        }
        prev_id = Some(slot.id);
        slots.push(slot);
    }
    Ok(slots)
}

fn parse_slot(cur: &mut Cursor<'_>, platform: Platform) -> Result<SlotRecord, FormatError> {
    let id = SlotId::new(cur.take_array::<ID_LEN>(FormatError::TruncatedSlot)?);
    let factor_count = cur.take_u8(FormatError::TruncatedSlot)?;
    if !(MIN_FACTORS..=platform.max_factors()).contains(&usize::from(factor_count)) {
        return Err(FormatError::BadFactorCount);
    }
    let entries = parse_factors(cur, platform, usize::from(factor_count))?;
    let enc = cur.take_array::<POINT_LEN>(FormatError::TruncatedSlot)?;
    validate_public_point(&enc, FormatError::InvalidEncappedKey)?;
    let ct = cur.take_array::<WRAP_CT_LEN>(FormatError::TruncatedSlot)?;
    Ok(SlotRecord {
        id,
        entries,
        enc,
        ct,
    })
}

fn parse_factors(
    cur: &mut Cursor<'_>,
    platform: Platform,
    count: usize,
) -> Result<Vec<FactorEntry>, FormatError> {
    let mut entries = Vec::with_capacity(count);
    let mut prev_key: Option<(u8, Salt)> = None;
    let mut kind_counts = [0usize; FACTOR_KIND_COUNT];
    for _ in 0..count {
        let entry = parse_factor_entry(cur, platform)?;
        let order_key = (entry.kind.code(), entry.salt);
        if let Some(prev) = prev_key {
            if order_key <= prev {
                return Err(FormatError::FactorOrder);
            }
        }
        prev_key = Some(order_key);
        check_kind_limit(entry.kind, &mut kind_counts)?;
        entries.push(entry);
    }
    Ok(entries)
}

fn check_kind_limit(
    kind: FactorKind,
    counts: &mut [usize; FACTOR_KIND_COUNT],
) -> Result<(), FormatError> {
    let idx = usize::from(kind.code() - 1);
    counts[idx] += 1;
    if kind == FactorKind::SecurityKey {
        if counts[idx] > MAX_SECURITY_KEYS_PER_SLOT {
            return Err(FormatError::TooManySecurityKeys);
        }
    } else if counts[idx] > 1 {
        return Err(FormatError::DuplicateFactorKind);
    }
    Ok(())
}

fn parse_factor_entry(
    cur: &mut Cursor<'_>,
    platform: Platform,
) -> Result<FactorEntry, FormatError> {
    let kind_byte = cur.take_u8(FormatError::TruncatedFactor)?;
    let kind = FactorKind::from_code(kind_byte).ok_or(FormatError::UnknownFactorKind)?;
    if !kind.allowed_on(platform) {
        return Err(FormatError::DisallowedFactorForPlatform);
    }
    let salt = Salt::new(cur.take_array::<SALT_LEN>(FormatError::TruncatedFactor)?);
    let params_len = usize::from(cur.take_u16_le(FormatError::TruncatedFactor)?);
    let raw_params = cur.take_slice(params_len, FormatError::TruncatedFactor)?;
    let params = parse_params(kind, raw_params)?;
    Ok(FactorEntry { kind, salt, params })
}

fn parse_params(kind: FactorKind, raw: &[u8]) -> Result<FactorParams, FormatError> {
    match kind {
        FactorKind::PhonePin | FactorKind::Fingerprint | FactorKind::Keychain => {
            if raw.is_empty() {
                Ok(FactorParams::None)
            } else {
                Err(FormatError::BadParamsLength)
            }
        }
        FactorKind::Password => parse_password_params(raw),
        FactorKind::SecurityKey => parse_fido_params(raw),
        FactorKind::TouchId => parse_touch_id_params(raw),
    }
}

fn parse_password_params(raw: &[u8]) -> Result<FactorParams, FormatError> {
    if raw.len() != PASSWORD_PARAMS_LEN {
        return Err(FormatError::BadParamsLength);
    }
    let mut sub = Cursor::new(raw);
    let algorithm = sub.take_u8(FormatError::BadParamsLength)?;
    if algorithm != PASSWORD_ALGORITHM_ARGON2ID {
        return Err(FormatError::UnsupportedPasswordAlgorithm);
    }
    let params = PasswordParams {
        algorithm,
        memory_kib: sub.take_u32_le(FormatError::BadParamsLength)?,
        passes: sub.take_u32_le(FormatError::BadParamsLength)?,
        lanes: sub.take_u32_le(FormatError::BadParamsLength)?,
    };
    if !params.is_allowed() {
        return Err(FormatError::UnsupportedPasswordParams);
    }
    Ok(FactorParams::Password(params))
}

fn parse_fido_params(raw: &[u8]) -> Result<FactorParams, FormatError> {
    if raw.len() < FIDO_PARAMS_FIXED_LEN {
        return Err(FormatError::BadParamsLength);
    }
    let mut sub = Cursor::new(raw);
    let uv = FidoUv::from_code(sub.take_u8(FormatError::BadParamsLength)?)
        .ok_or(FormatError::InvalidFidoUv)?;
    let transports = parse_fido_transports(&mut sub)?;
    let aaguid = sub.take_array::<ID_LEN>(FormatError::BadParamsLength)?;
    let credential_pk = sub.take_array::<POINT_LEN>(FormatError::BadParamsLength)?;
    validate_public_point(&credential_pk, FormatError::InvalidFidoCredentialKey)?;
    let credential_id = parse_fido_cred_id(&mut sub)?;
    Ok(FactorParams::SecurityKey(SecurityKeyParams {
        uv,
        transports,
        aaguid,
        credential_pk,
        credential_id,
    }))
}

fn parse_fido_transports(sub: &mut Cursor<'_>) -> Result<u8, FormatError> {
    let transports = sub.take_u8(FormatError::BadParamsLength)?;
    if transports == 0 || (transports & !TRANSPORTS_MASK) != 0 {
        return Err(FormatError::InvalidFidoTransports);
    }
    Ok(transports)
}

fn parse_fido_cred_id(sub: &mut Cursor<'_>) -> Result<Vec<u8>, FormatError> {
    let id_len = usize::from(sub.take_u16_le(FormatError::BadParamsLength)?);
    if !(MIN_FIDO_CRED_ID_LEN..=MAX_FIDO_CRED_ID_LEN).contains(&id_len) {
        return Err(FormatError::BadFidoCredentialIdLength);
    }
    if sub.remaining() != id_len {
        return Err(FormatError::BadParamsLength);
    }
    Ok(sub
        .take_slice(id_len, FormatError::BadParamsLength)?
        .to_vec())
}

fn parse_touch_id_params(raw: &[u8]) -> Result<FactorParams, FormatError> {
    let enclave_pk: [u8; POINT_LEN] = raw.try_into().map_err(|_| FormatError::BadParamsLength)?;
    validate_public_point(&enclave_pk, FormatError::InvalidTouchIdKey)?;
    Ok(FactorParams::TouchId { enclave_pk })
}

fn parse_sealed_slot_set(cur: &mut Cursor<'_>, slot_count: usize) -> Result<Vec<u8>, FormatError> {
    let set_len = usize::from(cur.take_u16_le(FormatError::TruncatedSlotSet)?);
    if set_len != expected_sealed_slot_set_len(slot_count) {
        return Err(FormatError::BadSlotSetLength);
    }
    Ok(cur
        .take_slice(set_len, FormatError::TruncatedSlotSet)?
        .to_vec())
}

fn validate_public_point(bytes: &[u8; POINT_LEN], err: FormatError) -> Result<(), FormatError> {
    if bytes[0] != UNCOMPRESSED_POINT_PREFIX {
        return Err(err);
    }
    <DhP256HkdfSha256 as Kem>::PublicKey::from_bytes(bytes)
        .map(|_| ())
        .map_err(|_| err)
}
