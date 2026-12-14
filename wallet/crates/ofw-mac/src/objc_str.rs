//! This module converts Rust UTF-8 strings to and from AppKit `NSString` using wipeable buffers.

use std::ffi::c_void;
use std::mem::transmute;
use std::ptr::write_volatile;
use std::sync::atomic::{compiler_fence, Ordering};

use crate::objc::{class, objc_msgSend, sel, send_id_0, Bool, Id, NSRange, OwnedObj, Sel, YES};

const NS_UTF8_STRING_ENCODING: usize = 4;
const MAX_NS_STRING_BYTES: usize = 16 * 1024 * 1024;

pub fn ns_string(text: &str) -> OwnedObj {
    let cls = class(c"NSString");
    // SAFETY: `NSString` responds to `alloc` and `initWithBytes:length:encoding:`.
    unsafe {
        let alloc = send_id_0(cls, sel(c"alloc"));
        let init: extern "C" fn(Id, Sel, *const u8, usize, usize) -> Id =
            transmute(objc_msgSend as *const ());
        let obj = init(
            alloc,
            sel(c"initWithBytes:length:encoding:"),
            text.as_ptr(),
            text.len(),
            NS_UTF8_STRING_ENCODING,
        );
        OwnedObj::from_retained(obj)
    }
}

/// # Safety
///
/// `obj` must be null or a valid `NSString` instance.
pub unsafe fn from_ns_string(obj: Id) -> Option<String> {
    if obj.is_null() {
        return None;
    }
    // SAFETY: `obj` is a valid `NSString` by caller contract.
    unsafe { copy_ns_string_utf8(obj) }
}

/// # Safety
///
/// `obj` must be a non-null valid `NSString` instance.
unsafe fn ns_string_lengths(obj: Id) -> (usize, usize) {
    // SAFETY: `NSString` responds to `length` and `maximumLengthOfBytesUsingEncoding:`.
    unsafe {
        let get_usize: extern "C" fn(Id, Sel) -> usize = transmute(objc_msgSend as *const ());
        let len_u16 = get_usize(obj, sel(c"length"));
        if len_u16 == 0 {
            return (0, 0);
        }
        let max_len: extern "C" fn(Id, Sel, usize) -> usize = transmute(objc_msgSend as *const ());
        let max_bytes = max_len(
            obj,
            sel(c"maximumLengthOfBytesUsingEncoding:"),
            NS_UTF8_STRING_ENCODING,
        );
        (len_u16, max_bytes)
    }
}

/// # Safety
///
/// `obj` must be a non-null valid `NSString` instance.
unsafe fn copy_ns_string_utf8(obj: Id) -> Option<String> {
    // SAFETY: `obj` is a non-null `NSString` by caller contract.
    let (len_u16, max_bytes) = unsafe { ns_string_lengths(obj) };
    if len_u16 == 0 {
        return Some(String::new());
    }
    if max_bytes == 0 || max_bytes > MAX_NS_STRING_BYTES {
        return None;
    }
    let mut buf = Vec::new();
    buf.try_reserve_exact(max_bytes).ok()?;
    buf.resize(max_bytes, 0);
    // SAFETY: `obj` is a non-null `NSString` and `buf` is a live writable buffer.
    let Some(used) = (unsafe { read_ns_string_bytes(obj, len_u16, &mut buf) }) else {
        wipe_raw_bytes(&mut buf);
        return None;
    };
    buf.truncate(used);
    String::from_utf8(buf).map_or_else(
        |err| {
            wipe_raw_bytes(&mut err.into_bytes());
            None
        },
        Some,
    )
}

type GetBytesFn = extern "C" fn(
    Id,
    Sel,
    *mut c_void,
    usize,
    *mut usize,
    usize,
    usize,
    NSRange,
    *mut NSRange,
) -> Bool;

/// # Safety
///
/// `obj` must be a non-null valid `NSString` instance of length `len_u16`.
unsafe fn read_ns_string_bytes(obj: Id, len_u16: usize, buf: &mut [u8]) -> Option<usize> {
    let mut used = 0usize;
    let mut remaining = NSRange::default();
    let range = NSRange {
        location: 0,
        length: len_u16,
    };
    let sel_bytes = sel(c"getBytes:maxLength:usedLength:encoding:options:range:remainingRange:");
    // SAFETY: `NSString` implements `getBytes:maxLength:usedLength:encoding:options:range:remainingRange:`.
    let ok = unsafe {
        let get_bytes: GetBytesFn = transmute(objc_msgSend as *const ());
        get_bytes(
            obj,
            sel_bytes,
            buf.as_mut_ptr().cast::<c_void>(),
            buf.len(),
            &mut used,
            NS_UTF8_STRING_ENCODING,
            0,
            range,
            &mut remaining,
        )
    };
    (ok == YES && remaining.length == 0 && used <= buf.len()).then_some(used)
}

fn wipe_raw_bytes(buf: &mut Vec<u8>) {
    let cap = buf.capacity();
    if cap == 0 {
        return;
    }
    buf.resize(cap, 0);
    for slot in buf.iter_mut() {
        // SAFETY: `slot` points to a valid writable byte inside `buf`.
        unsafe { write_volatile(slot, 0) };
    }
    compiler_fence(Ordering::SeqCst);
    buf.clear();
}
