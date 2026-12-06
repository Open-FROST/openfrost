use hpke::kem::{DhP256HkdfSha256, Kem};
use hpke::Serializable;

use super::{
    expected_sealed_slot_set_len, FactorEntry, FactorKind, FactorParams, FidoUv, FormatError,
    Header, Keyring, PasswordParams, Platform, SecurityKeyParams, SlotRecord, HEADER_LEN,
    MAX_KEYRING_LEN, MAX_SLOTS, STATIC_HEADER_LEN, TRANSPORT_NFC, TRANSPORT_USB, WRAP_CT_LEN,
};
use crate::keys::{BindingId, Salt, SlotId, StoreId, POINT_LEN};

pub(super) fn valid_point(seed: u8) -> [u8; POINT_LEN] {
    let (_, pk) = DhP256HkdfSha256::derive_keypair(&[seed; 32]);
    let mut out = [0u8; POINT_LEN];
    pk.write_exact(&mut out);
    out
}

fn factor(kind: FactorKind, salt: u8, params: FactorParams) -> FactorEntry {
    FactorEntry {
        kind,
        salt: Salt::new([salt; 32]),
        params,
    }
}

pub(super) fn phone_keyring_single() -> Keyring {
    let header = Header {
        platform: Platform::Phone,
        store_id: StoreId::new([0x11; 16]),
        sender_pk: valid_point(1),
        generation: 3,
        state_gen: 2,
        binding_id: BindingId::new([0x22; 16]),
        slot_count: 1,
    };
    let entries = vec![
        factor(FactorKind::PhonePin, 0x44, FactorParams::None),
        factor(
            FactorKind::Password,
            0x55,
            FactorParams::Password(PasswordParams::PINNED),
        ),
    ];
    let slot = SlotRecord {
        id: SlotId::new([0x33; 16]),
        entries,
        enc: valid_point(2),
        ct: [0x66; WRAP_CT_LEN],
    };
    Keyring::from_parts(
        header,
        vec![slot],
        vec![0x77; expected_sealed_slot_set_len(1)],
    )
}

fn desktop_all_kind_entries() -> Vec<FactorEntry> {
    let fido = SecurityKeyParams {
        uv: FidoUv::Pin,
        transports: TRANSPORT_NFC | TRANSPORT_USB,
        aaguid: [0xaa; 16],
        credential_pk: valid_point(11),
        credential_id: vec![0xbb; 32],
    };
    vec![
        factor(
            FactorKind::Password,
            0x10,
            FactorParams::Password(PasswordParams::PINNED),
        ),
        factor(
            FactorKind::SecurityKey,
            0x20,
            FactorParams::SecurityKey(fido),
        ),
        factor(
            FactorKind::TouchId,
            0x30,
            FactorParams::TouchId {
                enclave_pk: valid_point(12),
            },
        ),
        factor(FactorKind::Keychain, 0x40, FactorParams::None),
    ]
}

pub(super) fn desktop_keyring_all_kinds() -> Keyring {
    let header = Header {
        platform: Platform::Desktop,
        store_id: StoreId::new([0x01; 16]),
        sender_pk: valid_point(10),
        generation: 1,
        state_gen: 1,
        binding_id: BindingId::ZERO,
        slot_count: 1,
    };
    let slot = SlotRecord {
        id: SlotId::new([0x02; 16]),
        entries: desktop_all_kind_entries(),
        enc: valid_point(13),
        ct: [0x88; WRAP_CT_LEN],
    };
    Keyring::from_parts(
        header,
        vec![slot],
        vec![0x99; expected_sealed_slot_set_len(1)],
    )
}

#[test]
fn round_trip_phone_and_desktop_keyrings_and_header_slices() {
    let phone = phone_keyring_single();
    let bytes = phone.to_bytes();
    let parsed = Keyring::parse(&bytes, Platform::Phone).expect("valid phone keyring");
    assert_eq!(parsed, phone);
    assert_eq!(parsed.to_bytes(), bytes);
    assert_eq!(&bytes[..HEADER_LEN], &parsed.header().bytes());
    assert_eq!(&bytes[..STATIC_HEADER_LEN], &parsed.header().static_bytes());
    let desc = parsed.slots()[0].description();
    assert_eq!(&bytes[HEADER_LEN..HEADER_LEN + desc.len()], desc.as_slice());

    let desktop = desktop_keyring_all_kinds();
    let dbytes = desktop.to_bytes();
    let dparsed = Keyring::parse(&dbytes, Platform::Desktop).expect("valid desktop keyring");
    assert_eq!(dparsed, desktop);
    assert_eq!(dparsed.to_bytes(), dbytes);
}

#[test]
fn rejects_file_over_limit_truncations_and_trailing_bytes() {
    let oversize = vec![0u8; MAX_KEYRING_LEN + 1];
    assert_eq!(
        Keyring::parse(&oversize, Platform::Phone),
        Err(FormatError::FileTooLarge)
    );
    let bytes = phone_keyring_single().to_bytes();
    for cut in 0..bytes.len() {
        assert!(
            Keyring::parse(&bytes[..cut], Platform::Phone).is_err(),
            "truncation at {cut}"
        );
    }
    let mut with_tail = bytes;
    with_tail.push(0x00);
    assert_eq!(
        Keyring::parse(&with_tail, Platform::Phone),
        Err(FormatError::TrailingBytes)
    );
}

fn assert_mutated_parse(
    base: &[u8],
    platform: Platform,
    mutate: impl FnOnce(&mut [u8]),
    want: FormatError,
) {
    let mut buf = base.to_vec();
    mutate(&mut buf);
    assert_eq!(Keyring::parse(&buf, platform), Err(want));
}

#[test]
fn rejects_header_magic_format_platform_and_sender() {
    let base = phone_keyring_single().to_bytes();
    let cases = [
        (0usize, b'X', FormatError::BadMagic),
        (4, 2, FormatError::UnsupportedFormat),
        (5, 9, FormatError::UnknownPlatform),
        (22, 0x02, FormatError::InvalidSenderKey),
    ];
    for (idx, val, err) in cases {
        assert_mutated_parse(&base, Platform::Phone, |b| b[idx] = val, err);
    }
    assert_eq!(
        Keyring::parse(&base, Platform::Desktop),
        Err(FormatError::WrongPlatform)
    );
}

#[test]
fn rejects_header_generation_and_desktop_binding_violations() {
    let base = phone_keyring_single().to_bytes();
    assert_mutated_parse(
        &base,
        Platform::Phone,
        |b| b[87..95].fill(0),
        FormatError::ZeroGeneration,
    );
    assert_mutated_parse(
        &base,
        Platform::Phone,
        |b| b[95..103].fill(0),
        FormatError::ZeroStateGen,
    );
    assert_mutated_parse(
        &base,
        Platform::Phone,
        |b| b[95..103].copy_from_slice(&4u64.to_le_bytes()),
        FormatError::StateGenAboveGeneration,
    );
    let desk = desktop_keyring_all_kinds().to_bytes();
    assert_mutated_parse(
        &desk,
        Platform::Desktop,
        |b| b[103] = 1,
        FormatError::NonZeroDesktopBindingId,
    );
}

#[test]
fn rejects_slot_counts_and_bad_enc_point() {
    let base = phone_keyring_single().to_bytes();
    assert_mutated_parse(
        &base,
        Platform::Phone,
        |b| b[119] = 0,
        FormatError::BadSlotCount,
    );
    assert_mutated_parse(
        &base,
        Platform::Phone,
        |b| b[119] = (MAX_SLOTS + 1) as u8,
        FormatError::BadSlotCount,
    );
    let mut bad_enc_kr = phone_keyring_single();
    bad_enc_kr.slots[0].enc = [0x04; POINT_LEN];
    assert_eq!(
        Keyring::parse(&bad_enc_kr.to_bytes(), Platform::Phone),
        Err(FormatError::InvalidEncappedKey)
    );
}

#[test]
fn rejects_disordered_and_duplicate_slots() {
    let mut header = phone_keyring_single().header().clone();
    header.slot_count = 2;
    let slot_a = SlotRecord {
        id: SlotId::new([0x20; 16]),
        entries: vec![FactorEntry {
            kind: FactorKind::PhonePin,
            salt: Salt::new([0x01; 32]),
            params: FactorParams::None,
        }],
        enc: valid_point(3),
        ct: [0; WRAP_CT_LEN],
    };
    let slot_b = SlotRecord {
        id: SlotId::new([0x10; 16]),
        ..slot_a.clone()
    };
    let sealed = vec![0; expected_sealed_slot_set_len(2)];
    let disordered =
        Keyring::from_parts(header.clone(), vec![slot_a.clone(), slot_b], sealed.clone());
    assert_eq!(
        Keyring::parse(&disordered.to_bytes(), Platform::Phone),
        Err(FormatError::SlotOrder)
    );
    let duplicate = Keyring::from_parts(header, vec![slot_a.clone(), slot_a], sealed);
    assert_eq!(
        Keyring::parse(&duplicate.to_bytes(), Platform::Phone),
        Err(FormatError::SlotOrder)
    );
}

#[test]
fn accepts_max_slots_and_rejects_extra_bytes_inside_fido_params() {
    let mut header = phone_keyring_single().header().clone();
    header.slot_count = MAX_SLOTS as u8;
    let slots: Vec<SlotRecord> = (1..=MAX_SLOTS as u8)
        .map(|i| SlotRecord {
            id: SlotId::new([i; 16]),
            entries: vec![factor(FactorKind::Fingerprint, i, FactorParams::None)],
            enc: valid_point(50 + i),
            ct: [i; WRAP_CT_LEN],
        })
        .collect();
    let sealed = vec![0x5a; expected_sealed_slot_set_len(MAX_SLOTS)];
    let full = Keyring::from_parts(header, slots, sealed);
    assert_eq!(Keyring::parse(&full.to_bytes(), Platform::Phone), Ok(full));

    let desk = desktop_keyring_all_kinds().to_bytes();
    let off = HEADER_LEN + 16 + 1 + 48 + 1 + 32 + 2 + 1 + 1 + 16 + 65;
    assert_mutated_parse(
        &desk,
        Platform::Desktop,
        |b| b[off..off + 2].copy_from_slice(&31u16.to_le_bytes()),
        FormatError::BadParamsLength,
    );
}
