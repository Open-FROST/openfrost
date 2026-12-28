//! macOS `Security.framework` login-keychain backend (`SecItemAdd`/`CopyMatching`/`Update`/`Delete`).
//!
//! Every dictionary pins `kSecAttrSynchronizable = kCFBooleanFalse` to prevent iCloud Keychain
//! sync. `kSecUseDataProtectionKeychain` is omitted so ad-hoc signed development builds work
//! alongside Developer ID notarized builds. Items therefore live in the file-based login keychain,
//! which the login-keychain password and ACLs protect. There `Security.framework` ignores
//! `kSecAttrAccessible`, searches the user's keychain search list and doesn't enforce hardware
//! `ThisDeviceOnly` non-migration.

use std::{fmt, ptr};

use ofw_secret::Secret;

use crate::keychain::{
    validate_account, validate_service_prefix, KeychainBackend, KeychainDomain,
    DEFAULT_SERVICE_PREFIX, MAX_KEYCHAIN_ITEM_BYTES, MAX_KEYCHAIN_NAME_LEN,
};
use crate::mac_cf::{
    cf_array_get_checked, cf_array_len_checked, cf_bool, cf_data_from_bytes, cf_data_to_secret,
    cf_dict_from_pairs, cf_dict_get_checked, cf_is_dict, cf_string_from_str, cf_string_to_string,
    CfOwned, CfTypeRef,
};
use crate::KeychainError;

const ERR_SEC_SUCCESS: i32 = 0;
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
const ERR_SEC_DUPLICATE_ITEM: i32 = -25299;
const MAX_LISTED_ACCOUNTS: usize = 4096;

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: CfTypeRef;
    static kSecClassGenericPassword: CfTypeRef;
    static kSecAttrService: CfTypeRef;
    static kSecAttrAccount: CfTypeRef;
    static kSecAttrAccessible: CfTypeRef;
    static kSecAttrAccessibleWhenUnlockedThisDeviceOnly: CfTypeRef;
    static kSecAttrSynchronizable: CfTypeRef;
    static kSecValueData: CfTypeRef;
    static kSecReturnData: CfTypeRef;
    static kSecReturnAttributes: CfTypeRef;
    static kSecMatchLimit: CfTypeRef;
    static kSecMatchLimitOne: CfTypeRef;
    static kSecMatchLimitAll: CfTypeRef;
    fn SecItemAdd(attributes: CfTypeRef, result: *mut CfTypeRef) -> i32;
    fn SecItemCopyMatching(query: CfTypeRef, result: *mut CfTypeRef) -> i32;
    fn SecItemUpdate(query: CfTypeRef, attributes_to_update: CfTypeRef) -> i32;
    fn SecItemDelete(query: CfTypeRef) -> i32;
}

/// macOS login keychain backend backed by `Security.framework` generic-password items.
pub struct MacKeychain {
    service_prefix: String,
}

impl Default for MacKeychain {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for MacKeychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MacKeychain(..)")
    }
}

impl MacKeychain {
    /// Creates a macOS keychain backend under `org.openfrost.wallet`.
    pub fn new() -> Self {
        Self {
            service_prefix: DEFAULT_SERVICE_PREFIX.to_owned(),
        }
    }

    /// Creates an isolated macOS keychain backend under a custom reverse-DNS service prefix.
    pub fn with_service_prefix(prefix: &str) -> Result<Self, KeychainError> {
        validate_service_prefix(prefix)?;
        Ok(Self {
            service_prefix: prefix.to_owned(),
        })
    }

    fn svc_cf(&self, domain: KeychainDomain) -> Result<CfOwned, KeychainError> {
        cf_string_from_str(&domain.service_name(&self.service_prefix))
            .ok_or(KeychainError::InvalidInput)
    }

    fn svc_acct(&self, d: KeychainDomain, a: &str) -> Result<(CfOwned, CfOwned), KeychainError> {
        validate_account(a)?;
        let acct = cf_string_from_str(a).ok_or(KeychainError::InvalidInput)?;
        Ok((self.svc_cf(d)?, acct))
    }
}

pub(crate) enum SecQueryKind<'a> {
    Add(&'a CfOwned),
    Get,
    Exists,
    Update,
    Delete,
    List,
}

fn sec_kind_extra(kind: SecQueryKind<'_>) -> Option<[(CfTypeRef, CfTypeRef); 2]> {
    // SAFETY: All `kSec*` symbols are immortal Security.framework constants; `CfOwned` arg is live.
    unsafe {
        let acc = kSecAttrAccessibleWhenUnlockedThisDeviceOnly;
        Some(match kind {
            SecQueryKind::Add(d) => [(kSecAttrAccessible, acc), (kSecValueData, d.as_ptr())],
            SecQueryKind::Get => [
                (kSecReturnData, cf_bool(true)),
                (kSecMatchLimit, kSecMatchLimitOne),
            ],
            SecQueryKind::Exists => [
                (kSecReturnData, cf_bool(false)),
                (kSecMatchLimit, kSecMatchLimitOne),
            ],
            SecQueryKind::Update | SecQueryKind::Delete => return None,
            SecQueryKind::List => [
                (kSecReturnAttributes, cf_bool(true)),
                (kSecMatchLimit, kSecMatchLimitAll),
            ],
        })
    }
}

pub(crate) fn build_sec_dict(
    svc: &CfOwned,
    acct: Option<&CfOwned>,
    kind: SecQueryKind<'_>,
) -> Option<CfOwned> {
    // SAFETY: All `kSec*` symbols are immortal Security.framework constants; CF inputs are live.
    unsafe {
        let mut p = vec![
            (kSecClass, kSecClassGenericPassword),
            (kSecAttrService, svc.as_ptr()),
            (kSecAttrSynchronizable, cf_bool(false)),
        ];
        if let Some(a) = acct {
            p.push((kSecAttrAccount, a.as_ptr()));
        }
        if matches!(kind, SecQueryKind::Delete) {
            acct?;
            p.push((kSecMatchLimit, kSecMatchLimitAll));
        } else if let Some(extra) = sec_kind_extra(kind) {
            p.extend(extra);
        }
        cf_dict_from_pairs(&p)
    }
}

pub(crate) fn build_update_attrs(data: &CfOwned) -> Option<CfOwned> {
    // SAFETY: `kSecValueData` and `kSecAttrAccessible*` are immortal constants; `data` is live.
    unsafe {
        let acc = kSecAttrAccessibleWhenUnlockedThisDeviceOnly;
        cf_dict_from_pairs(&[(kSecValueData, data.as_ptr()), (kSecAttrAccessible, acc)])
    }
}

fn sec_copy_matching(query: &CfOwned) -> Result<Option<CfOwned>, KeychainError> {
    let mut raw: CfTypeRef = ptr::null();
    // SAFETY: `query` is a valid `CFDictionaryRef`; `raw` receives a `+1` retained result.
    match unsafe { SecItemCopyMatching(query.as_ptr(), &mut raw) } {
        ERR_SEC_ITEM_NOT_FOUND => Ok(None),
        ERR_SEC_SUCCESS => {
            // SAFETY: `SecItemCopyMatching` succeeded, transferring `+1` ownership of `raw`.
            let owned = unsafe { CfOwned::from_owned(raw) }.ok_or(KeychainError::InvalidData)?;
            Ok(Some(owned))
        }
        st => Err(KeychainError::from_mac_os_status(st)),
    }
}

/// # Safety
/// `raw` must be null or a valid CoreFoundation object returned by `SecItemCopyMatching`.
pub(crate) unsafe fn parse_account_list(raw: CfTypeRef) -> Result<Vec<String>, KeychainError> {
    let mut accounts = Vec::new();
    // SAFETY: Caller guarantees `raw` is null or a valid CoreFoundation object.
    if unsafe { cf_is_dict(raw) } {
        // SAFETY: `raw` is verified as a live `CFDictionaryRef`.
        return Ok(unsafe { extract_account(raw) }.into_iter().collect());
    }
    // SAFETY: Caller guarantees `raw` is null or a valid CoreFoundation object.
    let count = unsafe { cf_array_len_checked(raw) }
        .filter(|&n| n <= MAX_LISTED_ACCOUNTS)
        .ok_or(KeychainError::InvalidData)?;
    for idx in 0..count {
        // SAFETY: `raw` is a valid `CFArrayRef` and `idx < count`.
        let elem = unsafe { cf_array_get_checked(raw, idx) }.ok_or(KeychainError::InvalidData)?;
        // SAFETY: `elem` is a live CoreFoundation object borrowed from `raw`.
        if !unsafe { cf_is_dict(elem) } {
            return Err(KeychainError::InvalidData);
        }
        // SAFETY: `elem` is verified as a live `CFDictionaryRef`.
        accounts.extend(unsafe { extract_account(elem) });
    }
    accounts.sort();
    accounts.dedup();
    Ok(accounts)
}

/// # Safety
/// `dict` must be null or a valid CoreFoundation object pointer.
unsafe fn extract_account(dict: CfTypeRef) -> Option<String> {
    // SAFETY: `kSecAttrAccount` is immortal and caller guarantees `dict` is null or a valid CF object.
    let attr = unsafe { cf_dict_get_checked(dict, kSecAttrAccount) }?;
    // SAFETY: `attr` is a live borrowed CoreFoundation object from `dict`.
    let acct = unsafe { cf_string_to_string(attr, MAX_KEYCHAIN_NAME_LEN) }?;
    validate_account(&acct).ok()?;
    Some(acct)
}

fn update_existing(svc: &CfOwned, acct: &CfOwned, data: &CfOwned) -> Result<(), KeychainError> {
    let q =
        build_sec_dict(svc, Some(acct), SecQueryKind::Update).ok_or(KeychainError::InvalidInput)?;
    let u = build_update_attrs(data).ok_or(KeychainError::InvalidInput)?;
    // SAFETY: Both `q` and `u` are valid `CFDictionaryRef` objects.
    match unsafe { SecItemUpdate(q.as_ptr(), u.as_ptr()) } {
        ERR_SEC_SUCCESS => Ok(()),
        st => Err(KeychainError::from_mac_os_status(st)),
    }
}

impl KeychainBackend for MacKeychain {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        let (svc, acct) = self.svc_acct(domain, account)?;
        let q = build_sec_dict(&svc, Some(&acct), SecQueryKind::Get)
            .ok_or(KeychainError::InvalidInput)?;
        let Some(owned) = sec_copy_matching(&q)? else {
            return Ok(None);
        };
        // SAFETY: `owned` is live; `cf_data_to_secret` checks `CFGetTypeID`.
        unsafe { cf_data_to_secret(owned.as_ptr(), MAX_KEYCHAIN_ITEM_BYTES) }.map(Some)
    }

    fn set(
        &mut self,
        domain: KeychainDomain,
        account: &str,
        value: &[u8],
    ) -> Result<(), KeychainError> {
        if value.len() > MAX_KEYCHAIN_ITEM_BYTES {
            return Err(KeychainError::InvalidInput);
        }
        let (svc, acct) = self.svc_acct(domain, account)?;
        let data = cf_data_from_bytes(value).ok_or(KeychainError::InvalidInput)?;
        let add = build_sec_dict(&svc, Some(&acct), SecQueryKind::Add(&data))
            .ok_or(KeychainError::InvalidInput)?;
        // SAFETY: `add` is a valid `CFDictionaryRef`; result pointer is null.
        match unsafe { SecItemAdd(add.as_ptr(), ptr::null_mut()) } {
            ERR_SEC_SUCCESS => Ok(()),
            ERR_SEC_DUPLICATE_ITEM => update_existing(&svc, &acct, &data),
            st => Err(KeychainError::from_mac_os_status(st)),
        }
    }

    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        let (svc, acct) = self.svc_acct(domain, account)?;
        let q = build_sec_dict(&svc, Some(&acct), SecQueryKind::Delete)
            .ok_or(KeychainError::InvalidInput)?;
        // SAFETY: `q` is a valid `CFDictionaryRef`.
        match unsafe { SecItemDelete(q.as_ptr()) } {
            ERR_SEC_SUCCESS | ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            st => Err(KeychainError::from_mac_os_status(st)),
        }
    }

    fn contains(&self, domain: KeychainDomain, account: &str) -> Result<bool, KeychainError> {
        let (svc, acct) = self.svc_acct(domain, account)?;
        let q = build_sec_dict(&svc, Some(&acct), SecQueryKind::Exists)
            .ok_or(KeychainError::InvalidInput)?;
        // SAFETY: `q` is a valid `CFDictionaryRef` that asks for no returned value, so a null
        // result pointer receives nothing.
        match unsafe { SecItemCopyMatching(q.as_ptr(), ptr::null_mut()) } {
            ERR_SEC_SUCCESS => Ok(true),
            ERR_SEC_ITEM_NOT_FOUND => Ok(false),
            st => Err(KeychainError::from_mac_os_status(st)),
        }
    }

    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        let q = build_sec_dict(&self.svc_cf(domain)?, None, SecQueryKind::List)
            .ok_or(KeychainError::InvalidInput)?;
        let Some(owned) = sec_copy_matching(&q)? else {
            return Ok(Vec::new());
        };
        // SAFETY: `owned` is live and checked by `parse_account_list`.
        unsafe { parse_account_list(owned.as_ptr()) }
    }
}
