//! This module wraps CoreFoundation objects and helpers for the macOS TLS backend.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

/// CoreFoundation `Boolean` (`typedef unsigned char Boolean;` in `<MacTypes.h>`).
pub(crate) type MacBool = u8;
/// CoreFoundation `CFIndex` (`signed long` on 64-bit macOS).
pub(crate) type CfIndex = isize;
/// CoreFoundation immutable object reference.
pub(crate) type CfTypeRef = *const c_void;
/// CoreFoundation mutable object reference.
pub(crate) type CfMutRef = *mut c_void;

/// CoreFoundation boolean `false`.
pub(crate) const CF_FALSE: MacBool = 0;
/// CoreFoundation boolean `true`.
pub(crate) const CF_TRUE: MacBool = 1;

/// `kCFStringEncodingUTF8` from `<CoreFoundation/CFString.h>`.
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

/// Seconds between 1970-01-01T00:00:00Z and 2001-01-01T00:00:00Z (`CFAbsoluteTime` epoch).
const UNIX_TO_CF_EPOCH_SECS: f64 = 978_307_200.0;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    fn CFRelease(cf: CfTypeRef);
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
    fn CFArrayCreate(
        allocator: CfTypeRef,
        values: *const CfTypeRef,
        num_values: CfIndex,
        callbacks: *const c_void,
    ) -> CfTypeRef;
    fn CFArrayGetCount(array: CfTypeRef) -> CfIndex;
    fn CFArrayGetValueAtIndex(array: CfTypeRef, idx: CfIndex) -> CfTypeRef;
    fn CFDateCreate(allocator: CfTypeRef, abs_time: f64) -> CfTypeRef;
    fn CFErrorGetCode(err: CfTypeRef) -> CfIndex;
}

/// `CfOwned` owns one `+1` retained CoreFoundation or Security object and calls `CFRelease`.
pub(crate) struct CfOwned(NonNull<c_void>);

impl CfOwned {
    /// Takes ownership of a `+1` retained pointer returned by a `Create` or `Copy` API.
    ///
    /// # Safety
    ///
    /// `ptr` must be null or a valid `+1` retained CoreFoundation object owned by the caller.
    pub(crate) unsafe fn from_owned(ptr: CfTypeRef) -> Option<Self> {
        NonNull::new(ptr.cast_mut()).map(Self)
    }

    /// Returns the borrowed immutable CoreFoundation pointer.
    pub(crate) fn as_ptr(&self) -> CfTypeRef {
        self.0.as_ptr().cast_const()
    }

    /// Returns the borrowed mutable CoreFoundation pointer.
    pub(crate) fn as_mut_ptr(&self) -> CfMutRef {
        self.0.as_ptr()
    }
}

impl Drop for CfOwned {
    fn drop(&mut self) {
        // SAFETY: `self.0` holds a valid `+1` retained CoreFoundation object owned by this wrapper.
        unsafe { CFRelease(self.0.as_ptr().cast_const()) };
    }
}

/// Creates a `CFData` holding a copy of `bytes`.
pub(crate) fn cf_data_from_bytes(bytes: &[u8]) -> Option<CfOwned> {
    let len = CfIndex::try_from(bytes.len()).ok()?;
    let ptr = if bytes.is_empty() {
        ptr::null()
    } else {
        bytes.as_ptr()
    };
    // SAFETY: `CFDataCreate` copies `len` bytes from `ptr` and returns a `+1` `CFDataRef` or null.
    unsafe { CfOwned::from_owned(CFDataCreate(ptr::null(), ptr, len)) }
}

/// Copies the byte contents of a borrowed `CFDataRef` into a `Vec<u8>` if at most `max_len`.
///
/// # Safety
///
/// `data` must be null or a valid `CFDataRef`.
pub(crate) unsafe fn cf_data_to_vec(data: CfTypeRef, max_len: usize) -> Option<Vec<u8>> {
    if data.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `data` is a valid `CFDataRef`.
    let raw_len = unsafe { CFDataGetLength(data) };
    let len = usize::try_from(raw_len).ok()?;
    if len > max_len {
        return None;
    }
    if len == 0 {
        return Some(Vec::new());
    }
    // SAFETY: Caller guarantees `data` is a valid `CFDataRef` with `len` readable bytes.
    let ptr = unsafe { CFDataGetBytePtr(data) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` points to `len` valid bytes owned by `data` for the duration of this call.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    Some(slice.to_vec())
}

/// Creates a UTF-8 `CFString` from `text`.
pub(crate) fn cf_string_from_str(text: &str) -> Option<CfOwned> {
    let len = CfIndex::try_from(text.len()).ok()?;
    // SAFETY: `text` is valid UTF-8 for `len` bytes; `CFStringCreateWithBytes` returns `+1` or null.
    unsafe {
        let raw = CFStringCreateWithBytes(
            ptr::null(),
            text.as_ptr(),
            len,
            K_CF_STRING_ENCODING_UTF8,
            CF_FALSE,
        );
        CfOwned::from_owned(raw)
    }
}

/// Copies a borrowed `CFStringRef` into a UTF-8 `String`.
///
/// # Safety
///
/// `string` must be null or a valid `CFStringRef`.
pub(crate) unsafe fn cf_string_to_string(string: CfTypeRef) -> Option<String> {
    if string.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `string` is a valid `CFStringRef`.
    let utf16_len = unsafe { CFStringGetLength(string) };
    if utf16_len == 0 {
        return Some(String::new());
    }
    // SAFETY: `CFStringGetMaximumSizeForEncoding` takes a valid character count.
    let max_bytes =
        unsafe { CFStringGetMaximumSizeForEncoding(utf16_len, K_CF_STRING_ENCODING_UTF8) };
    let cap = usize::try_from(max_bytes).ok()?.checked_add(1)?;
    let mut buf = vec![0u8; cap];
    let buf_len = CfIndex::try_from(buf.len()).ok()?;
    // SAFETY: `buf` has `buf_len` writable bytes and `string` is a valid `CFStringRef`.
    let ok =
        unsafe { CFStringGetCString(string, buf.as_mut_ptr(), buf_len, K_CF_STRING_ENCODING_UTF8) };
    if ok == CF_FALSE {
        return None;
    }
    let nul_pos = buf.iter().position(|&b| b == 0)?;
    buf.truncate(nul_pos);
    let decoded = String::from_utf8(buf).ok()?;
    let expected_utf16 = usize::try_from(utf16_len).ok()?;
    (decoded.encode_utf16().count() == expected_utf16).then_some(decoded)
}

/// Creates a `CFArray` retaining each object in `items`.
pub(crate) fn cf_array_from_owned(items: &[CfOwned]) -> Option<CfOwned> {
    let len = CfIndex::try_from(items.len()).ok()?;
    let ptrs: Vec<CfTypeRef> = items.iter().map(CfOwned::as_ptr).collect();
    let values = if ptrs.is_empty() {
        ptr::null()
    } else {
        ptrs.as_ptr()
    };
    // SAFETY: Every pointer in `ptrs` is a valid CF object; `kCFTypeArrayCallBacks` retains them.
    unsafe {
        let raw = CFArrayCreate(ptr::null(), values, len, &raw const kCFTypeArrayCallBacks);
        CfOwned::from_owned(raw)
    }
}

/// Returns the number of elements in a `CFArrayRef`.
///
/// # Safety
///
/// `array` must be a valid non-null `CFArrayRef`.
pub(crate) unsafe fn cf_array_len(array: CfTypeRef) -> usize {
    // SAFETY: Caller guarantees `array` is a valid `CFArrayRef`.
    let count = unsafe { CFArrayGetCount(array) };
    usize::try_from(count).unwrap_or(0)
}

/// Returns the borrowed (`+0`) element at `idx` in `array`, if in bounds.
///
/// # Safety
///
/// `array` must be a valid non-null `CFArrayRef`.
pub(crate) unsafe fn cf_array_get(array: CfTypeRef, idx: usize) -> Option<CfTypeRef> {
    // SAFETY: Caller guarantees `array` is a valid `CFArrayRef`.
    let len = unsafe { cf_array_len(array) };
    if idx >= len {
        return None;
    }
    let index = CfIndex::try_from(idx).ok()?;
    // SAFETY: `index` is within `0..len` of the valid `CFArrayRef`.
    let elem = unsafe { CFArrayGetValueAtIndex(array, index) };
    if elem.is_null() {
        None
    } else {
        Some(elem)
    }
}

/// Creates a `CFDate` for `unix_secs` seconds after 1970-01-01T00:00:00Z.
pub(crate) fn cf_date_from_unix(unix_secs: u64) -> Option<CfOwned> {
    let abs_time = (unix_secs as f64) - UNIX_TO_CF_EPOCH_SECS;
    // SAFETY: `CFDateCreate` returns a `+1` retained `CFDateRef` or null.
    unsafe { CfOwned::from_owned(CFDateCreate(ptr::null(), abs_time)) }
}

/// Extracts a non-zero `i32` diagnostic status code from an owned `CFErrorRef`, if present.
pub(crate) fn cf_error_code(err: Option<&CfOwned>) -> Option<i32> {
    let err = err?;
    // SAFETY: `err` owns a valid `CFErrorRef`.
    let code = unsafe { CFErrorGetCode(err.as_ptr()) };
    i32::try_from(code).ok().filter(|&val| val != 0)
}
