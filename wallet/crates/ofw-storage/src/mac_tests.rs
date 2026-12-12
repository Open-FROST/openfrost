//! Unit tests for macOS CoreFoundation type guards, Keychain dictionaries and isolated live test.

use std::ptr;

use ofw_codec::hex;

use crate::entropy::OsEntropy;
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
        assert_eq!(cf_string_to_string(ptr::null()), None);
        assert_eq!(cf_string_to_string(data.as_ptr()), None);
        assert_eq!(cf_string_to_string(nul_text.as_ptr()), None);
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
fn all_sec_item_dictionaries_enforce_non_sync_and_this_device_only() {
    let svc = cf_string_from_str("org.openfrost.wallet.unlock").unwrap();
    let acct = cf_string_from_str("pwslot.00.11").unwrap();
    let data = cf_data_from_bytes(&[0x42u8; 32]).unwrap();

    let add = build_sec_dict(&svc, Some(&acct), SecQueryKind::Add(&data)).unwrap();
    let get = build_sec_dict(&svc, Some(&acct), SecQueryKind::Get).unwrap();
    let upd_del = build_sec_dict(&svc, Some(&acct), SecQueryKind::UpdateOrDelete).unwrap();
    let list = build_sec_dict(&svc, None, SecQueryKind::List).unwrap();
    let upd_attrs = build_update_attrs(&data).unwrap();

    for dict in [&add, &get, &upd_del, &list] {
        assert_sync_false(dict);
    }
    assert_this_device_only(&add);
    assert_this_device_only(&upd_attrs);
}

#[test]
fn os_status_mapping_and_prefix_validation() {
    assert_eq!(
        KeychainError::from_mac_os_status(-25300),
        KeychainError::NotFound
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-25299),
        KeychainError::DuplicateItem
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-25293),
        KeychainError::AuthFailed
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-25308),
        KeychainError::AuthFailed
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-128),
        KeychainError::AuthFailed
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-25291),
        KeychainError::Unavailable
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-34018),
        KeychainError::Unavailable
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-50),
        KeychainError::InvalidInput
    );
    assert_eq!(
        KeychainError::from_mac_os_status(-9999),
        KeychainError::OsError(-9999)
    );

    assert!(MacKeychain::with_service_prefix("org.openfrost.wallet.test").is_ok());
    assert_eq!(
        MacKeychain::with_service_prefix("bad prefix").unwrap_err(),
        KeychainError::InvalidInput
    );
    assert_eq!(format!("{:?}", MacKeychain::new()), "MacKeychain(..)");
}

#[test]
fn parse_account_list_accepts_single_dict_and_rejects_bad_dict() {
    let acct_key = cf_string_from_str("acct").unwrap();
    let other_key = cf_string_from_str("other").unwrap();
    let val = cf_string_from_str("pwslot.01.02").unwrap();
    let bad_val = cf_data_from_bytes(b"raw").unwrap();
    // SAFETY: All CF wrappers are live CoreFoundation objects.
    unsafe {
        let good = cf_dict_from_pairs(&[(acct_key.as_ptr(), val.as_ptr())]).unwrap();
        assert_eq!(
            parse_account_list(good.as_ptr()),
            Ok(vec!["pwslot.01.02".to_owned()])
        );
        let missing = cf_dict_from_pairs(&[(other_key.as_ptr(), val.as_ptr())]).unwrap();
        assert_eq!(
            parse_account_list(missing.as_ptr()),
            Err(KeychainError::InvalidData)
        );
        let wrong_type = cf_dict_from_pairs(&[(acct_key.as_ptr(), bad_val.as_ptr())]).unwrap();
        assert_eq!(
            parse_account_list(wrong_type.as_ptr()),
            Err(KeychainError::InvalidData)
        );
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
    let mut rand = [0u8; 8];
    OsEntropy::fill_bytes(&mut rand).expect("os entropy");
    let prefix = format!("org.openfrost.wallet.test.{}", hex::encode(&rand));
    let mut guard = LiveCleanupGuard {
        kc: MacKeychain::with_service_prefix(&prefix).expect("prefix"),
        items: vec![
            (KeychainDomain::UnlockSecret, "smoke.unlock".to_owned()),
            (KeychainDomain::VersionFloor, "smoke.floor".to_owned()),
        ],
    };
    let unlock = [0x5Au8; 32];
    let updated = [0xA5u8; 32];
    guard
        .kc
        .set(KeychainDomain::UnlockSecret, "smoke.unlock", &unlock)
        .unwrap();
    let read1 = guard
        .kc
        .get(KeychainDomain::UnlockSecret, "smoke.unlock")
        .unwrap()
        .unwrap();
    assert_eq!(read1.as_bytes(), &unlock);
    guard
        .kc
        .set(KeychainDomain::UnlockSecret, "smoke.unlock", &updated)
        .unwrap();
    let read2 = guard
        .kc
        .get(KeychainDomain::UnlockSecret, "smoke.unlock")
        .unwrap()
        .unwrap();
    assert_eq!(read2.as_bytes(), &updated);
    assert_eq!(
        guard
            .kc
            .list_accounts(KeychainDomain::UnlockSecret)
            .unwrap(),
        vec!["smoke.unlock".to_owned()]
    );
    guard
        .kc
        .delete(KeychainDomain::UnlockSecret, "smoke.unlock")
        .unwrap();
    assert!(guard
        .kc
        .get(KeychainDomain::UnlockSecret, "smoke.unlock")
        .unwrap()
        .is_none());
}
