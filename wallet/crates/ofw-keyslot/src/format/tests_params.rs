use super::tests::{desktop_keyring_all_kinds, phone_keyring_single, valid_point};
use super::{
    FactorEntry, FactorKind, FactorParams, FidoUv, FormatError, Keyring, PasswordParams, Platform,
    SecurityKeyParams, HEADER_LEN, MAX_FIDO_CRED_ID_LEN, TRANSPORT_NFC,
};
use crate::keys::{Salt, POINT_LEN};

fn make_fido_entry(tag: u8) -> FactorEntry {
    FactorEntry {
        kind: FactorKind::SecurityKey,
        salt: Salt::new([tag; 32]),
        params: FactorParams::SecurityKey(SecurityKeyParams {
            uv: FidoUv::BuiltIn,
            transports: TRANSPORT_NFC,
            aaguid: [0; 16],
            credential_pk: valid_point(30 + tag),
            credential_id: vec![tag + 1],
        }),
    }
}

fn parse_phone_with_entries(entries: Vec<FactorEntry>) -> Result<Keyring, FormatError> {
    let mut kr = phone_keyring_single();
    kr.slots[0].entries = entries;
    Keyring::parse(&kr.to_bytes(), Platform::Phone)
}

#[test]
fn rejects_factor_counts_and_order() {
    assert_eq!(
        parse_phone_with_entries(Vec::new()),
        Err(FormatError::BadFactorCount)
    );
    let eight = (1..=8).map(make_fido_entry).collect();
    assert_eq!(
        parse_phone_with_entries(eight),
        Err(FormatError::BadFactorCount)
    );

    let mut swapped = phone_keyring_single();
    swapped.slots[0].entries.reverse();
    assert_eq!(
        Keyring::parse(&swapped.to_bytes(), Platform::Phone),
        Err(FormatError::FactorOrder)
    );
    assert_eq!(
        parse_phone_with_entries(vec![make_fido_entry(1), make_fido_entry(1)]),
        Err(FormatError::FactorOrder)
    );
}

#[test]
fn rejects_duplicate_kinds_and_excess_security_keys() {
    let dup_pin = vec![
        FactorEntry {
            kind: FactorKind::PhonePin,
            salt: Salt::new([0x01; 32]),
            params: FactorParams::None,
        },
        FactorEntry {
            kind: FactorKind::PhonePin,
            salt: Salt::new([0x02; 32]),
            params: FactorParams::None,
        },
    ];
    assert_eq!(
        parse_phone_with_entries(dup_pin),
        Err(FormatError::DuplicateFactorKind)
    );
    assert!(parse_phone_with_entries((1..=4).map(make_fido_entry).collect()).is_ok());
    assert_eq!(
        parse_phone_with_entries((1..=5).map(make_fido_entry).collect()),
        Err(FormatError::TooManySecurityKeys)
    );
}

fn make_entry(kind: FactorKind, params: FactorParams) -> FactorEntry {
    FactorEntry {
        kind,
        salt: Salt::new([0x01; 32]),
        params,
    }
}

#[test]
fn rejects_disallowed_platform_factors() {
    let touch = FactorParams::TouchId {
        enclave_pk: valid_point(40),
    };
    for (kind, params) in [
        (FactorKind::TouchId, touch),
        (FactorKind::Keychain, FactorParams::None),
    ] {
        assert_eq!(
            parse_phone_with_entries(vec![make_entry(kind, params)]),
            Err(FormatError::DisallowedFactorForPlatform)
        );
    }
    for kind in [FactorKind::PhonePin, FactorKind::Fingerprint] {
        let mut desk = desktop_keyring_all_kinds();
        desk.slots[0].entries = vec![make_entry(kind, FactorParams::None)];
        assert_eq!(
            Keyring::parse(&desk.to_bytes(), Platform::Desktop),
            Err(FormatError::DisallowedFactorForPlatform)
        );
    }
}

#[test]
fn rejects_unknown_kind_and_nonempty_pin_params() {
    let mut raw = phone_keyring_single().to_bytes();
    raw[HEADER_LEN + 17] = 0x07;
    assert_eq!(
        Keyring::parse(&raw, Platform::Phone),
        Err(FormatError::UnknownFactorKind)
    );

    let mut bad_pin = phone_keyring_single().to_bytes();
    let off = HEADER_LEN + 17 + 1 + 32;
    bad_pin[off..off + 2].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(
        Keyring::parse(&bad_pin, Platform::Phone),
        Err(FormatError::BadParamsLength)
    );
}

#[test]
fn rejects_bad_password_algorithm_and_cost_params() {
    let mut bad_alg = phone_keyring_single();
    bad_alg.slots[0].entries[1].params = FactorParams::Password(PasswordParams {
        algorithm: 2,
        ..PasswordParams::PINNED
    });
    assert_eq!(
        Keyring::parse(&bad_alg.to_bytes(), Platform::Phone),
        Err(FormatError::UnsupportedPasswordAlgorithm)
    );

    let mut bad_cost = phone_keyring_single();
    bad_cost.slots[0].entries[1].params = FactorParams::Password(PasswordParams {
        passes: 2,
        ..PasswordParams::PINNED
    });
    assert_eq!(
        Keyring::parse(&bad_cost.to_bytes(), Platform::Phone),
        Err(FormatError::UnsupportedPasswordParams)
    );
}

#[test]
fn rejects_bad_fido_uv_transports_and_key() {
    let base = desktop_keyring_all_kinds().to_bytes();
    let off = HEADER_LEN + 16 + 1 + 48 + 1 + 32 + 2;

    let mut bad_uv = base.clone();
    bad_uv[off] = 3;
    assert_eq!(
        Keyring::parse(&bad_uv, Platform::Desktop),
        Err(FormatError::InvalidFidoUv)
    );

    for bad_t in [0u8, 0x04, 0x80] {
        let mut bad_tr = base.clone();
        bad_tr[off + 1] = bad_t;
        assert_eq!(
            Keyring::parse(&bad_tr, Platform::Desktop),
            Err(FormatError::InvalidFidoTransports)
        );
    }
    let mut bad_pk = base;
    bad_pk[off + 18] = 0x03;
    assert_eq!(
        Keyring::parse(&bad_pk, Platform::Desktop),
        Err(FormatError::InvalidFidoCredentialKey)
    );
}

fn with_fido_cred_len(len: usize) -> Result<Keyring, FormatError> {
    let mut kr = desktop_keyring_all_kinds();
    if let FactorParams::SecurityKey(ref mut params) = kr.slots[0].entries[1].params {
        params.credential_id = vec![0xab; len];
    }
    Keyring::parse(&kr.to_bytes(), Platform::Desktop)
}

#[test]
fn rejects_bad_fido_cred_len_touch_id_and_slot_set_len() {
    assert_eq!(
        with_fido_cred_len(0),
        Err(FormatError::BadFidoCredentialIdLength)
    );
    assert!(with_fido_cred_len(MAX_FIDO_CRED_ID_LEN).is_ok());
    assert_eq!(
        with_fido_cred_len(MAX_FIDO_CRED_ID_LEN + 1),
        Err(FormatError::BadFidoCredentialIdLength)
    );

    let mut bad_touch = desktop_keyring_all_kinds();
    bad_touch.slots[0].entries[2].params = FactorParams::TouchId {
        enclave_pk: [0x04; POINT_LEN],
    };
    assert_eq!(
        Keyring::parse(&bad_touch.to_bytes(), Platform::Desktop),
        Err(FormatError::InvalidTouchIdKey)
    );

    let mut bad_set = phone_keyring_single();
    bad_set.sealed_slot_set.pop();
    assert_eq!(
        Keyring::parse(&bad_set.to_bytes(), Platform::Phone),
        Err(FormatError::BadSlotSetLength)
    );
}

const ALL_FORMAT_ERRORS: &[FormatError] = &[
    FormatError::FileTooLarge,
    FormatError::TruncatedHeader,
    FormatError::BadMagic,
    FormatError::UnsupportedFormat,
    FormatError::UnknownPlatform,
    FormatError::WrongPlatform,
    FormatError::InvalidSenderKey,
    FormatError::ZeroGeneration,
    FormatError::ZeroStateGen,
    FormatError::StateGenAboveGeneration,
    FormatError::NonZeroDesktopBindingId,
    #[cfg(feature = "mac-signer")]
    FormatError::ZeroMacBindingId,
    FormatError::BadSlotCount,
    FormatError::TruncatedSlot,
    FormatError::SlotOrder,
    FormatError::BadFactorCount,
    FormatError::TruncatedFactor,
    FormatError::UnknownFactorKind,
    FormatError::DisallowedFactorForPlatform,
    FormatError::DuplicateFactorKind,
    FormatError::TooManySecurityKeys,
    FormatError::FactorOrder,
    FormatError::BadParamsLength,
    FormatError::UnsupportedPasswordAlgorithm,
    FormatError::UnsupportedPasswordParams,
    FormatError::InvalidFidoUv,
    FormatError::InvalidFidoTransports,
    FormatError::InvalidFidoCredentialKey,
    FormatError::BadFidoCredentialIdLength,
    FormatError::InvalidTouchIdKey,
    FormatError::InvalidEncappedKey,
    FormatError::TruncatedSlotSet,
    FormatError::BadSlotSetLength,
    FormatError::TrailingBytes,
];

#[test]
fn format_error_display_contains_no_numbers() {
    for err in ALL_FORMAT_ERRORS {
        let text = err.to_string();
        assert!(!text.is_empty());
        assert!(
            !text.chars().any(|c| c.is_ascii_digit()),
            "FormatError display should hold no digits: {text}"
        );
    }
}
