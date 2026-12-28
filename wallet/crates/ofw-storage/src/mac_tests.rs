//! Unit tests for macOS CoreFoundation type guards, Keychain dictionaries and isolated live test.

use std::ptr;

use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::mac_cf::{
    cf_bool, cf_data_from_bytes, cf_data_to_secret, cf_dict_from_pairs, cf_dict_get_checked,
    cf_string_from_str, cf_string_to_string, CfOwned, CfTypeRef,
};
use crate::mac_keychain::{
    build_sec_dict, build_update_attrs, parse_account_list, MacKeychain, SecQueryKind,
};
use crate::KeychainError;

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecAttrSynchronizable: CfTypeRef;
    static kSecAttrAccessible: CfTypeRef;
    static kSecAttrAccessibleWhenUnlockedThisDeviceOnly: CfTypeRef;
    static kSecMatchLimit: CfTypeRef;
    static kSecMatchLimitAll: CfTypeRef;
    static kSecAttrAccount: CfTypeRef;
    static kSecAttrService: CfTypeRef;
    static kSecReturnData: CfTypeRef;
}

#[test]
fn cf_data_to_secret_copies_bytes_and_wipes_on_drop() {
    let payload = b"0123456789abcdef0123456789abcdef";
    let data = cf_data_from_bytes(payload).expect("CFData");
    // SAFETY: `data` is a live `CFDataRef`.
    let mut secret = unsafe { cf_data_to_secret(data.as_ptr(), 64) }.expect("secret");
    assert_eq!(secret.as_bytes(), payload);
    let hook = secret.record_on_drop();
    drop(secret);
    let snap = hook.lock().unwrap().take().expect("drop hook ran");
    assert_eq!(snap.len, 0);
    assert_eq!(snap.bytes, vec![0u8; payload.len()]);
}

#[test]
fn cf_type_guards_reject_mismatched_types_null_oversize_and_embedded_nul() {
    let text = cf_string_from_str("not-cf-data").expect("CFString");
    let data = cf_data_from_bytes(b"0123456789").expect("CFData");
    let nul_text = cf_string_from_str("bad\0acct").expect("CFString with NUL");
    let huge_text = cf_string_from_str(&"a".repeat(200)).expect("oversized CFString");
    // SAFETY: All pointers are either null or live CoreFoundation objects.
    unsafe {
        assert_eq!(
            cf_data_to_secret(ptr::null(), 64).unwrap_err(),
            KeychainError::InvalidData
        );
        assert_eq!(
            cf_data_to_secret(text.as_ptr(), 64).unwrap_err(),
            KeychainError::InvalidData
        );
        assert_eq!(
            cf_data_to_secret(data.as_ptr(), 4).unwrap_err(),
            KeychainError::InvalidData
        );
        assert_eq!(cf_string_to_string(ptr::null(), 128), None);
        assert_eq!(cf_string_to_string(data.as_ptr(), 128), None);
        assert_eq!(cf_string_to_string(nul_text.as_ptr(), 128), None);
        assert_eq!(cf_string_to_string(huge_text.as_ptr(), 128), None);
        assert_eq!(
            parse_account_list(text.as_ptr()),
            Err(KeychainError::InvalidData)
        );
    }
}

fn assert_sync_false(dict: &CfOwned) {
    // SAFETY: `dict` is a live `CFDictionaryRef` and `kSecAttrSynchronizable` is immortal.
    let val = unsafe { cf_dict_get_checked(dict.as_ptr(), kSecAttrSynchronizable) };
    assert_eq!(val, Some(cf_bool(false)));
}

fn assert_this_device_only(dict: &CfOwned) {
    // SAFETY: `dict` is a live `CFDictionaryRef` and both `kSecAttrAccessible*` symbols are immortal.
    let (val, expected) = unsafe {
        (
            cf_dict_get_checked(dict.as_ptr(), kSecAttrAccessible),
            kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        )
    };
    assert_eq!(val, Some(expected));
}

#[test]
fn all_sec_item_dictionaries_pin_non_sync_and_accessible_attrs() {
    let svc = cf_string_from_str("org.openfrost.wallet.unlock").unwrap();
    let acct = cf_string_from_str("pwslot.00.11").unwrap();
    let data = cf_data_from_bytes(&[0x42u8; 32]).unwrap();

    let add = build_sec_dict(&svc, Some(&acct), SecQueryKind::Add(&data)).unwrap();
    let get = build_sec_dict(&svc, Some(&acct), SecQueryKind::Get).unwrap();
    let update = build_sec_dict(&svc, Some(&acct), SecQueryKind::Update).unwrap();
    let list = build_sec_dict(&svc, None, SecQueryKind::List).unwrap();
    let exists = build_sec_dict(&svc, Some(&acct), SecQueryKind::Exists).unwrap();
    let upd_attrs = build_update_attrs(&data).unwrap();

    for dict in [&add, &get, &update, &list, &exists] {
        assert_sync_false(dict);
    }
    // SAFETY: `exists` is a live `CFDictionaryRef` and `kSecReturnData` is immortal.
    let returns_data = unsafe { cf_dict_get_checked(exists.as_ptr(), kSecReturnData) };
    assert_eq!(returns_data, Some(cf_bool(false)));
    assert_this_device_only(&add);
    assert_this_device_only(&upd_attrs);
}

#[test]
fn os_status_mapping_covers_all_keychain_error_classes() {
    let cases = [
        (-25300, KeychainError::NotFound),
        (-25299, KeychainError::DuplicateItem),
        (-25293, KeychainError::AuthFailed),
        (-25308, KeychainError::AuthFailed),
        (-128, KeychainError::AuthFailed),
        (-25291, KeychainError::Unavailable),
        (-34018, KeychainError::Unavailable),
        (-50, KeychainError::InvalidInput),
        (-9999, KeychainError::OsError(-9999)),
    ];
    for (code, expected) in cases {
        assert_eq!(KeychainError::from_mac_os_status(code), expected);
    }
    assert!(MacKeychain::with_service_prefix("org.openfrost.wallet.test").is_ok());
    assert_eq!(
        MacKeychain::with_service_prefix("bad prefix").unwrap_err(),
        KeychainError::InvalidInput
    );
    assert_eq!(format!("{:?}", MacKeychain::new()), "MacKeychain(..)");
}

#[test]
fn parse_account_list_accepts_valid_dict_and_skips_stray_or_invalid_accounts() {
    let acct_key = cf_string_from_str("acct").unwrap();
    let other_key = cf_string_from_str("other").unwrap();
    let val = cf_string_from_str("pwslot.01.02").unwrap();
    let bad_acct = cf_string_from_str("pwslot.01.my note").unwrap();
    let bad_val = cf_data_from_bytes(b"raw").unwrap();
    // SAFETY: All CF wrappers are live CoreFoundation objects.
    unsafe {
        let good = cf_dict_from_pairs(&[(acct_key.as_ptr(), val.as_ptr())]).unwrap();
        assert_eq!(
            parse_account_list(good.as_ptr()),
            Ok(vec!["pwslot.01.02".to_owned()])
        );
        let missing = cf_dict_from_pairs(&[(other_key.as_ptr(), val.as_ptr())]).unwrap();
        assert_eq!(parse_account_list(missing.as_ptr()), Ok(Vec::new()));
        let wrong_type = cf_dict_from_pairs(&[(acct_key.as_ptr(), bad_val.as_ptr())]).unwrap();
        assert_eq!(parse_account_list(wrong_type.as_ptr()), Ok(Vec::new()));
        let stray = cf_dict_from_pairs(&[(acct_key.as_ptr(), bad_acct.as_ptr())]).unwrap();
        assert_eq!(parse_account_list(stray.as_ptr()), Ok(Vec::new()));
    }
}

struct LiveCleanupGuard {
    kc: MacKeychain,
    items: Vec<(KeychainDomain, String)>,
}

impl Drop for LiveCleanupGuard {
    fn drop(&mut self) {
        for (domain, acct) in &self.items {
            let _ = self.kc.delete(*domain, acct);
        }
    }
}

#[test]
#[ignore = "writes and deletes isolated items in the live macOS login keychain"]
fn live_mac_keychain_round_trip_isolated() {
    // The process id and the clock make the prefix unique without a random draw.
    let nanos = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_nanos());
    let prefix = format!("org.openfrost.wallet.test.{}.{nanos}", std::process::id());
    let mut guard = LiveCleanupGuard {
        kc: MacKeychain::with_service_prefix(&prefix).expect("prefix"),
        items: vec![(KeychainDomain::UnlockSecret, "smoke.unlock".to_owned())],
    };
    let (dom, acct) = (KeychainDomain::UnlockSecret, "smoke.unlock");
    guard.kc.set(dom, acct, &[0x5Au8; 32]).unwrap();
    assert_eq!(
        guard.kc.get(dom, acct).unwrap().unwrap().as_bytes(),
        &[0x5Au8; 32]
    );
    guard.kc.set(dom, acct, &[0xA5u8; 32]).unwrap();
    assert_eq!(
        guard.kc.get(dom, acct).unwrap().unwrap().as_bytes(),
        &[0xA5u8; 32]
    );
    assert_eq!(guard.kc.list_accounts(dom).unwrap(), vec![acct.to_owned()]);
    assert!(guard.kc.contains(dom, acct).unwrap());
    guard.kc.delete(dom, acct).unwrap();
    assert!(guard.kc.get(dom, acct).unwrap().is_none());
    assert!(!guard.kc.contains(dom, acct).unwrap());
}

#[test]
fn deletion_matches_all_items_for_only_the_requested_service_and_account() {
    let svc = cf_string_from_str("org.openfrost.wallet.unlock").unwrap();
    let acct = cf_string_from_str("pwslot.00.11").unwrap();
    let q = build_sec_dict(&svc, Some(&acct), SecQueryKind::Delete).unwrap();
    assert_sync_false(&q);
    // SAFETY: The dictionary and strings are live. All keys and the limit are immortal.
    unsafe {
        assert_eq!(
            cf_dict_get_checked(q.as_ptr(), kSecAttrService),
            Some(svc.as_ptr())
        );
        assert_eq!(
            cf_dict_get_checked(q.as_ptr(), kSecAttrAccount),
            Some(acct.as_ptr())
        );
        assert_eq!(
            cf_dict_get_checked(q.as_ptr(), kSecMatchLimit),
            Some(kSecMatchLimitAll)
        );
    }
}
