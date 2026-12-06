//! This module declares the macOS Objective-C runtime FFI and framework links by hand.

use std::ffi::{c_char, c_void, CStr};
use std::mem::transmute;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::null_mut;

pub type Id = *mut c_void;
pub type Class = *mut c_void;
pub type Sel = *const c_void;
pub type Protocol = *const c_void;
pub type Imp = *const c_void;

#[cfg(target_arch = "aarch64")]
pub type Bool = bool;
#[cfg(not(target_arch = "aarch64"))]
pub type Bool = i8;

#[cfg(target_arch = "aarch64")]
pub const YES: Bool = true;
#[cfg(not(target_arch = "aarch64"))]
pub const YES: Bool = 1;

#[cfg(target_arch = "aarch64")]
pub const NO: Bool = false;
#[cfg(not(target_arch = "aarch64"))]
pub const NO: Bool = 0;

#[cfg(target_arch = "aarch64")]
pub const ENC_BOOL_0: &CStr = c"B@:";
#[cfg(not(target_arch = "aarch64"))]
pub const ENC_BOOL_0: &CStr = c"c@:";

#[cfg(target_arch = "aarch64")]
pub const ENC_BOOL_1: &CStr = c"B@:@";
#[cfg(not(target_arch = "aarch64"))]
pub const ENC_BOOL_1: &CStr = c"c@:@";

pub const NIL: Id = null_mut();
const NS_UTF8_STRING_ENCODING: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NSRect {
    pub origin: NSPoint,
    pub size: NSSize,
}

impl NSRect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect {
            origin: NSPoint { x, y },
            size: NSSize { width, height },
        }
    }
}

#[allow(dead_code)] // Used by NSTextInputClient in the next commit.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NSRange {
    pub location: usize,
    pub length: usize,
}

#[repr(C)]
pub struct ObjcSuper {
    pub receiver: Id,
    pub super_class: Class,
}

#[link(name = "Foundation", kind = "framework")]
extern "C" {}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    pub fn objc_getClass(name: *const c_char) -> Class;
    pub fn sel_registerName(name: *const c_char) -> Sel;
    pub fn objc_msgSend();
    pub fn objc_msgSendSuper();
    #[cfg(target_arch = "x86_64")]
    pub fn objc_msgSend_stret();
    pub fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra: usize) -> Class;
    pub fn class_addMethod(cls: Class, name: Sel, imp: Imp, types: *const c_char) -> Bool;
    #[allow(dead_code)] // Used by NSTextInputClient in the next commit.
    pub fn objc_getProtocol(name: *const c_char) -> Protocol;
    #[allow(dead_code)] // Used by NSTextInputClient in the next commit.
    pub fn class_addProtocol(cls: Class, protocol: Protocol) -> Bool;
    pub fn objc_registerClassPair(cls: Class);
    pub fn objc_autoreleasePoolPush() -> *mut c_void;
    pub fn objc_autoreleasePoolPop(pool: *mut c_void);
}

/// `AutoreleasePool` pushes an Objective-C autorelease pool and pops that pool on drop.
pub struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    pub fn new() -> AutoreleasePool {
        // SAFETY: `objc_autoreleasePoolPush` returns an opaque pool token paired with `Pop`.
        AutoreleasePool(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `objc_autoreleasePoolPush` on this thread.
        unsafe { objc_autoreleasePoolPop(self.0) };
    }
}

/// `OwnedObj` holds a +1 retained Objective-C object pointer and sends `release` on drop.
pub struct OwnedObj(Id);

impl OwnedObj {
    /// # Safety
    ///
    /// `ptr` must be null or a valid +1 retained Objective-C object owned by the caller.
    pub unsafe fn from_retained(ptr: Id) -> OwnedObj {
        OwnedObj(ptr)
    }

    pub fn as_ptr(&self) -> Id {
        self.0
    }
}

impl Drop for OwnedObj {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is a valid +1 retained Objective-C object owned by this wrapper.
            unsafe { send_void_0(self.0, sel(c"release")) };
        }
    }
}

/// `catch_panic` prevents any Rust panic from unwinding across an Objective-C FFI boundary.
pub fn catch_panic<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(fallback)
}

pub fn class(name: &CStr) -> Class {
    // SAFETY: `name` is a valid nul-terminated C string.
    unsafe { objc_getClass(name.as_ptr()) }
}

pub fn sel(name: &CStr) -> Sel {
    // SAFETY: `name` is a valid nul-terminated C string.
    unsafe { sel_registerName(name.as_ptr()) }
}

#[allow(dead_code)] // Used by NSTextInputClient in the next commit.
pub fn protocol(name: &CStr) -> Protocol {
    // SAFETY: `name` is a valid nul-terminated C string.
    unsafe { objc_getProtocol(name.as_ptr()) }
}

/// # Safety
///
/// `cls` must be an un-registered class pair and `imp` must match the ABI of `types`.
pub unsafe fn add_method(cls: Class, name: &CStr, imp: Imp, types: &CStr) -> bool {
    // SAFETY: `cls` is valid by caller contract, and `name` and `types` are nul-ended.
    unsafe { class_addMethod(cls, sel(name), imp, types.as_ptr()) == YES }
}

/// # Safety
///
/// `obj` must accept `selector` with signature `void (id, SEL)`.
pub unsafe fn send_void_0(obj: Id, selector: Sel) {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic signature matching `selector`.
    let f: extern "C" fn(Id, Sel) = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector);
}

/// # Safety
///
/// `obj` must accept `selector` with signature `id (id, SEL)`.
pub unsafe fn send_id_0(obj: Id, selector: Sel) -> Id {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic signature matching `selector`.
    let f: extern "C" fn(Id, Sel) -> Id = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `const char * (id, SEL)`.
#[allow(dead_code)] // Used by event and text input conversion in the next commit.
pub unsafe fn send_cstr_0(obj: Id, selector: Sel) -> *const c_char {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic signature matching `selector`.
    let f: extern "C" fn(Id, Sel) -> *const c_char =
        unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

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
#[allow(dead_code)] // Used by event and text input conversion in the next commit.
pub unsafe fn from_ns_string(obj: Id) -> Option<String> {
    if obj.is_null() {
        return None;
    }
    // SAFETY: `obj` is a valid `NSString`, and `UTF8String` returns nul-ended UTF-8 bytes.
    let raw = unsafe { send_cstr_0(obj, sel(c"UTF8String")) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: `UTF8String` guarantees a nul-terminated UTF-8 string when non-null.
    let text = unsafe { CStr::from_ptr(raw) }.to_str().ok()?;
    Some(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ns_string_round_trips_utf8_including_cjk_and_emoji() {
        let _pool = AutoreleasePool::new();
        for sample in ["", "OpenFROST Wallet", "你好世界", "₿ 100 sats"] {
            let ns = ns_string(sample);
            assert!(!ns.as_ptr().is_null());
            // SAFETY: `ns` holds a live `NSString` allocated above.
            let back = unsafe { from_ns_string(ns.as_ptr()) };
            assert_eq!(back.as_deref(), Some(sample));
        }
    }

    #[test]
    fn runtime_registers_class_pair_and_finds_text_input_protocol() {
        let _pool = AutoreleasePool::new();
        assert!(!class(c"NSObject").is_null());
        assert!(!protocol(c"NSTextInputClient").is_null());
        assert_eq!(catch_panic(7, || -> i32 { panic!("blocked") }), 7);
        assert_eq!(catch_panic(7, || 42), 42);

        extern "C" fn stub_imp(_self: Id, _cmd: Sel) -> Bool {
            YES
        }
        // SAFETY: `NSObject` is a valid superclass and this class name is unique to the test.
        let pair =
            unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWRuntimeProbe".as_ptr(), 0) };
        assert!(!pair.is_null());
        // SAFETY: `pair` is un-registered and `stub_imp` returns `Bool`.
        let added = unsafe { add_method(pair, c"ofwProbe", stub_imp as *const c_void, ENC_BOOL_0) };
        assert!(added);
        // SAFETY: `pair` is un-registered and protocol pointer is non-null.
        unsafe {
            let _ = class_addProtocol(pair, protocol(c"NSTextInputClient"));
            objc_registerClassPair(pair);
        }
        assert_eq!(class(c"OFWRuntimeProbe"), pair);
    }
}
