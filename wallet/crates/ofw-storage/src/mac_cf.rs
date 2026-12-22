//! CoreFoundation FFI wrappers with runtime `CFGetTypeID` checks and direct [`Secret`] copies.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use ofw_secret::Secret;

use crate::KeychainError;

pub(crate) type MacBool = u8;
pub(crate) type CfIndex = isize;
pub(crate) type CfTypeId = usize;
pub(crate) type CfTypeRef = *const c_void;

const CF_FALSE: MacBool = 0;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: CfTypeRef;
    static kCFBooleanFalse: CfTypeRef;
    fn CFRelease(cf: CfTypeRef);
    fn CFGetTypeID(cf: CfTypeRef) -> CfTypeId;
    fn CFDataGetTypeID() -> CfTypeId;
    fn CFStringGetTypeID() -> CfTypeId;
    fn CFArrayGetTypeID() -> CfTypeId;
    fn CFDictionaryGetTypeID() -> CfTypeId;
    fn CFDataCreate(allocator: CfTypeRef, bytes: *const u8, length: CfIndex) -> CfTypeRef;
    fn CFDataGetLength(data: CfTypeRef) -> CfIndex;
    fn CFDataGetBytePtr(data: CfTypeRef) -> *const u8;
    fn CFStringCreateWithBytes(
        alloc: CfTypeRef,
        bytes: *const u8,
        num_bytes: CfIndex,
        encoding: u32,
        is_external: MacBool,
    ) -> CfTypeRef;
    fn CFStringGetLength(string: CfTypeRef) -> CfIndex;
    fn CFStringGetMaximumSizeForEncoding(length: CfIndex, encoding: u32) -> CfIndex;
    fn CFStringGetCString(
        string: CfTypeRef,
        buffer: *mut u8,
        buffer_size: CfIndex,
        encoding: u32,
    ) -> MacBool;
    fn CFArrayGetCount(array: CfTypeRef) -> CfIndex;
    fn CFArrayGetValueAtIndex(array: CfTypeRef, idx: CfIndex) -> CfTypeRef;
    fn CFDictionaryCreate(
        alloc: CfTypeRef,
        keys: *const CfTypeRef,
        values: *const CfTypeRef,
        num_values: CfIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CfTypeRef;
    fn CFDictionaryGetValue(dict: CfTypeRef, key: CfTypeRef) -> CfTypeRef;
}

/// Owns one `+1` retained CoreFoundation object and releases it on drop.
pub(crate) struct CfOwned(NonNull<c_void>);

impl CfOwned {
    /// # Safety
    /// `ptr` must be null or a valid `+1` retained CoreFoundation object owned by the caller.
    pub(crate) unsafe fn from_owned(ptr: CfTypeRef) -> Option<Self> {
        NonNull::new(ptr.cast_mut()).map(Self)
    }

    pub(crate) fn as_ptr(&self) -> CfTypeRef {
        self.0.as_ptr().cast_const()
    }
}

impl Drop for CfOwned {
    fn drop(&mut self) {
        // SAFETY: `self.0` holds a valid `+1` retained CoreFoundation object owned by this wrapper.
        unsafe { CFRelease(self.0.as_ptr().cast_const()) };
    }
}

pub(crate) fn cf_bool(value: bool) -> CfTypeRef {
    // SAFETY: `kCFBooleanTrue` and `kCFBooleanFalse` are immortal CoreFoundation singletons.
    unsafe {
        if value {
            kCFBooleanTrue
        } else {
            kCFBooleanFalse
        }
    }
}

/// # Safety
/// `raw` must be null or a valid CoreFoundation object pointer.
unsafe fn cf_has_type(raw: CfTypeRef, expected: unsafe extern "C" fn() -> CfTypeId) -> bool {
    // SAFETY: Caller guarantees `raw` is a valid CF object when non-null; `expected` is a type-ID getter.
    !raw.is_null() && unsafe { CFGetTypeID(raw) == expected() }
}

/// # Safety
/// `raw` must be null or a valid CoreFoundation object pointer.
pub(crate) unsafe fn cf_is_dict(raw: CfTypeRef) -> bool {
    // SAFETY: Caller guarantees `raw` is null or a valid CoreFoundation object.
    unsafe { cf_has_type(raw, CFDictionaryGetTypeID) }
}

pub(crate) fn cf_data_from_bytes(bytes: &[u8]) -> Option<CfOwned> {
    let len = CfIndex::try_from(bytes.len()).ok()?;
    let ptr = if bytes.is_empty() {
        ptr::null()
    } else {
        bytes.as_ptr()
    };
    // SAFETY: `CFDataCreate` reads `len` bytes from `ptr` and returns a `+1` object or null.
    unsafe { CfOwned::from_owned(CFDataCreate(ptr::null(), ptr, len)) }
}

pub(crate) fn cf_string_from_str(text: &str) -> Option<CfOwned> {
    let len = CfIndex::try_from(text.len()).ok()?;
    // SAFETY: `text` is valid UTF-8 for `len` bytes; `CFStringCreateWithBytes` returns `+1` or null.
    unsafe {
        CfOwned::from_owned(CFStringCreateWithBytes(
            ptr::null(),
            text.as_ptr(),
            len,
            K_CF_STRING_ENCODING_UTF8,
            CF_FALSE,
        ))
    }
}

/// # Safety
/// Every non-null pointer in `pairs` must be a valid CoreFoundation object for this call.
pub(crate) unsafe fn cf_dict_from_pairs(pairs: &[(CfTypeRef, CfTypeRef)]) -> Option<CfOwned> {
    if pairs.iter().any(|(k, v)| k.is_null() || v.is_null()) {
        return None;
    }
    let len = CfIndex::try_from(pairs.len()).ok()?;
    let keys: Vec<CfTypeRef> = pairs.iter().map(|(k, _)| *k).collect();
    let vals: Vec<CfTypeRef> = pairs.iter().map(|(_, v)| *v).collect();
    // SAFETY: Every key and value is a valid non-null CF object retained by standard callbacks.
    unsafe {
        CfOwned::from_owned(CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            len,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        ))
    }
}

/// Checks `CFGetTypeID` and copies a `CFDataRef` straight into a wiping [`Secret`].
///
/// # Safety
/// `raw` must be null or a valid CoreFoundation object pointer.
pub(crate) unsafe fn cf_data_to_secret(
    raw: CfTypeRef,
    max_len: usize,
) -> Result<Secret, KeychainError> {
    // SAFETY: Caller guarantees `raw` is null or a valid CoreFoundation object.
    if !unsafe { cf_has_type(raw, CFDataGetTypeID) } {
        return Err(KeychainError::InvalidData);
    }
    // SAFETY: Type ID check verified `raw` is a valid `CFDataRef`.
    let len =
        usize::try_from(unsafe { CFDataGetLength(raw) }).map_err(|_| KeychainError::InvalidData)?;
    if len > max_len {
        return Err(KeychainError::InvalidData);
    }
    let mut secret = Secret::try_with_capacity(len).map_err(|_| KeychainError::InvalidData)?;
    if len > 0 {
        // SAFETY: `raw` is a valid non-empty `CFDataRef` owning `len` contiguous bytes.
        let ptr = unsafe { CFDataGetBytePtr(raw) };
        if ptr.is_null() {
            return Err(KeychainError::InvalidData);
        }
        // SAFETY: `ptr` is non-null and valid for `len` bytes for the duration of this borrow.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        secret
            .push_bytes(bytes)
            .map_err(|_| KeychainError::InvalidData)?;
    }
    Ok(secret)
}

/// Checks `CFGetTypeID`, caps UTF-16 length and copies a `CFStringRef` into UTF-8 without NULs.
///
/// # Safety
/// `raw` must be null or a valid CoreFoundation object pointer.
pub(crate) unsafe fn cf_string_to_string(raw: CfTypeRef, max_utf8_bytes: usize) -> Option<String> {
    // SAFETY: Caller guarantees `raw` is null or a valid CoreFoundation object.
    if !unsafe { cf_has_type(raw, CFStringGetTypeID) } {
        return None;
    }
    // SAFETY: Type ID check verified `raw` is a valid `CFStringRef`.
    let utf16_len = unsafe { CFStringGetLength(raw) };
    let units = usize::try_from(utf16_len).ok()?;
    if units > max_utf8_bytes {
        return None;
    }
    if units == 0 {
        return Some(String::new());
    }
    // SAFETY: `utf16_len` came from `CFStringGetLength` on a valid `CFStringRef`.
    let max = unsafe { CFStringGetMaximumSizeForEncoding(utf16_len, K_CF_STRING_ENCODING_UTF8) };
    let mut buf = vec![0u8; usize::try_from(max).ok()?.checked_add(1)?];
    let buf_len = CfIndex::try_from(buf.len()).ok()?;
    // SAFETY: `raw` is a valid `CFStringRef` and `buf` holds `buf_len` writable bytes.
    let ok =
        unsafe { CFStringGetCString(raw, buf.as_mut_ptr(), buf_len, K_CF_STRING_ENCODING_UTF8) };
    if ok == CF_FALSE {
        return None;
    }
    buf.truncate(buf.iter().position(|&b| b == 0)?);
    let text = String::from_utf8(buf).ok()?;
    (text.len() <= max_utf8_bytes && text.encode_utf16().count() == units).then_some(text)
}

/// # Safety
/// `dict` and `key` must be null or valid CoreFoundation object pointers.
pub(crate) unsafe fn cf_dict_get_checked(dict: CfTypeRef, key: CfTypeRef) -> Option<CfTypeRef> {
    // SAFETY: Caller guarantees `dict` and `key` are null or valid CF objects.
    if key.is_null() || !unsafe { cf_is_dict(dict) } {
        return None;
    }
    // SAFETY: `dict` is verified as a `CFDictionaryRef` and `key` is a valid non-null CF object.
    let val = unsafe { CFDictionaryGetValue(dict, key) };
    (!val.is_null()).then_some(val)
}

/// # Safety
/// `array` must be null or a valid CoreFoundation object pointer.
pub(crate) unsafe fn cf_array_len_checked(array: CfTypeRef) -> Option<usize> {
    // SAFETY: Caller guarantees `array` is null or a valid CoreFoundation object.
    if !unsafe { cf_has_type(array, CFArrayGetTypeID) } {
        return None;
    }
    // SAFETY: `array` is verified as a `CFArrayRef`.
    usize::try_from(unsafe { CFArrayGetCount(array) }).ok()
}

/// # Safety
/// `array` must be null or a valid CoreFoundation object pointer.
pub(crate) unsafe fn cf_array_get_checked(array: CfTypeRef, idx: usize) -> Option<CfTypeRef> {
    // SAFETY: Caller guarantees `array` is null or a valid CoreFoundation object.
    let len = unsafe { cf_array_len_checked(array) }?;
    if idx >= len {
        return None;
    }
    // SAFETY: `array` is verified as a `CFArrayRef` and `idx` is within `0..len`.
    let elem = unsafe { CFArrayGetValueAtIndex(array, CfIndex::try_from(idx).ok()?) };
    (!elem.is_null()).then_some(elem)
}
