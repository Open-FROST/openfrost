//! This module holds macOS Objective-C runtime, Foundation and AppKit FFI helpers for `a11y`.

use std::ffi::{c_char, c_void, CStr};
use std::mem::{transmute, ManuallyDrop};

use crate::objc::{
    class, ns_string, objc_msgSend, sel, send_id_0, Bool, Class, Id, OwnedObj, Sel, NIL,
};

pub(crate) type Ivar = *const c_void;

#[cfg(target_arch = "aarch64")]
pub(crate) const ENC_BOOL_SEL: &CStr = c"B@::";
#[cfg(not(target_arch = "aarch64"))]
pub(crate) const ENC_BOOL_SEL: &CStr = c"c@::";

#[cfg(target_arch = "aarch64")]
pub(crate) const ENC_VOID_BOOL: &CStr = c"v@:B";
#[cfg(not(target_arch = "aarch64"))]
pub(crate) const ENC_VOID_BOOL: &CStr = c"v@:c";

pub(crate) const ENC_FRAME: &CStr = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:";
pub(crate) const ENC_HIT_TEST: &CStr = c"@@:{CGPoint=dd}";

#[link(name = "objc")]
extern "C" {
    pub(crate) fn class_addIvar(
        cls: Class,
        name: *const c_char,
        size: usize,
        alignment: u8,
        types: *const c_char,
    ) -> Bool;
    pub(crate) fn class_getInstanceVariable(cls: Class, name: *const c_char) -> Ivar;
    pub(crate) fn ivar_getOffset(ivar: Ivar) -> isize;
    pub(crate) fn object_getClass(obj: Id) -> Class;
    pub(crate) fn sel_getName(sel: Sel) -> *const c_char;
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    pub(crate) fn NSAccessibilitySetMayContainProtectedContent(flag: Bool) -> Bool;
    pub(crate) fn NSAccessibilityPostNotification(element: Id, notification: Id);
    pub(crate) fn NSAccessibilityPostNotificationWithUserInfo(
        element: Id,
        notification: Id,
        user_info: Id,
    );
}

/// `selector_is_setter` reports whether `selector` has an Objective-C name starting with `set`.
pub(crate) fn selector_is_setter(selector: Sel) -> bool {
    if selector.is_null() {
        return false;
    }
    // SAFETY: `sel_getName` returns a static NUL-terminated C string for any non-null selector.
    let name = unsafe { sel_getName(selector) };
    if name.is_null() {
        return false;
    }
    // SAFETY: `name` is a non-null NUL-terminated static C string from the Objective-C runtime.
    unsafe { CStr::from_ptr(name) }
        .to_bytes()
        .starts_with(b"set")
}

/// `autorelease` hands ownership of a +1 [`OwnedObj`] to the current thread's autorelease pool.
pub(crate) fn autorelease(obj: OwnedObj) -> Id {
    let obj = ManuallyDrop::new(obj);
    let raw = obj.as_ptr();
    if raw.is_null() {
        return NIL;
    }
    // SAFETY: `raw` is a +1 retained Objective-C object whose ownership moves to the active pool.
    unsafe { send_id_0(raw, sel(c"autorelease")) }
}

/// `retain_owned` takes a +1 [`OwnedObj`] reference to `ptr`, or wraps `NIL` when `ptr` is null.
///
/// # Safety
///
/// `ptr` must be null or a live Objective-C object.
pub(crate) unsafe fn retain_owned(ptr: Id) -> OwnedObj {
    if ptr.is_null() {
        // SAFETY: `OwnedObj::from_retained` explicitly accepts null pointers.
        return unsafe { OwnedObj::from_retained(NIL) };
    }
    // SAFETY: `ptr` is a live Objective-C object by caller contract, so `retain` returns +1.
    unsafe { OwnedObj::from_retained(send_id_0(ptr, sel(c"retain"))) }
}

/// `retain_autorelease` returns a +0 pool-guarded pointer to a live Objective-C object.
///
/// # Safety
///
/// `ptr` must be null or a live Objective-C object.
pub(crate) unsafe fn retain_autorelease(ptr: Id) -> Id {
    if ptr.is_null() {
        return NIL;
    }
    // SAFETY: `ptr` is live by caller contract, and `retain` followed by `autorelease` is net +0.
    unsafe {
        let retained = send_id_0(ptr, sel(c"retain"));
        send_id_0(retained, sel(c"autorelease"))
    }
}

pub(crate) fn ns_string_autoreleased(text: &str) -> Id {
    autorelease(ns_string(text))
}

pub(crate) fn ns_empty_array() -> Id {
    // SAFETY: `[NSArray array]` returns an autoreleased empty `NSArray`.
    unsafe { send_id_0(class(c"NSArray"), sel(c"array")) }
}

/// `ns_array` builds an autoreleased `NSArray` from all non-null objects in `items`.
///
/// # Safety
///
/// Every non-null element in `items` must be a live Objective-C object.
pub(crate) unsafe fn ns_array(items: &[Id]) -> Id {
    let valid: Vec<Id> = items.iter().copied().filter(|p| !p.is_null()).collect();
    if valid.is_empty() {
        return ns_empty_array();
    }
    // SAFETY: `NSArray` accepts `arrayWithObjects:count:` over non-null Objective-C objects.
    unsafe {
        let f: extern "C" fn(Id, Sel, *const Id, usize) -> Id =
            transmute(objc_msgSend as *const ());
        f(
            class(c"NSArray"),
            sel(c"arrayWithObjects:count:"),
            valid.as_ptr(),
            valid.len(),
        )
    }
}

/// `ns_dict` builds an autoreleased `NSDictionary` from `(key, value)` pairs with non-null parts.
///
/// # Safety
///
/// Every non-null key and value in `entries` must be a live Objective-C object, and keys must
/// conform to `NSCopying`.
pub(crate) unsafe fn ns_dict(entries: &[(Id, Id)]) -> Id {
    let mut keys = Vec::with_capacity(entries.len());
    let mut vals = Vec::with_capacity(entries.len());
    for &(k, v) in entries {
        if !k.is_null() && !v.is_null() {
            keys.push(k);
            vals.push(v);
        }
    }
    if keys.is_empty() {
        // SAFETY: `[NSDictionary dictionary]` returns an autoreleased empty `NSDictionary`.
        return unsafe { send_id_0(class(c"NSDictionary"), sel(c"dictionary")) };
    }
    // SAFETY: `NSDictionary` accepts `dictionaryWithObjects:forKeys:count:` for non-null pairs.
    unsafe {
        let f: extern "C" fn(Id, Sel, *const Id, *const Id, usize) -> Id =
            transmute(objc_msgSend as *const ());
        f(
            class(c"NSDictionary"),
            sel(c"dictionaryWithObjects:forKeys:count:"),
            vals.as_ptr(),
            keys.as_ptr(),
            keys.len(),
        )
    }
}

pub(crate) fn ns_number_i64(value: i64) -> Id {
    // SAFETY: `NSNumber` responds to `numberWithLongLong:` and returns an autoreleased object.
    unsafe {
        let f: extern "C" fn(Id, Sel, i64) -> Id = transmute(objc_msgSend as *const ());
        f(class(c"NSNumber"), sel(c"numberWithLongLong:"), value)
    }
}

pub(crate) fn ns_number_int(value: i32) -> Id {
    // SAFETY: `NSNumber` responds to `numberWithInt:` and returns an autoreleased object.
    unsafe {
        let f: extern "C" fn(Id, Sel, i32) -> Id = transmute(objc_msgSend as *const ());
        f(class(c"NSNumber"), sel(c"numberWithInt:"), value)
    }
}

pub(crate) fn ns_number_f64(value: f64) -> Id {
    // SAFETY: `NSNumber` responds to `numberWithDouble:` and returns an autoreleased object.
    unsafe {
        let f: extern "C" fn(Id, Sel, f64) -> Id = transmute(objc_msgSend as *const ());
        f(class(c"NSNumber"), sel(c"numberWithDouble:"), value)
    }
}

/// `create_custom_action` allocates a retained `NSAccessibilityCustomAction` targeting `target`.
///
/// # Safety
///
/// `name` must be a live `NSString` and `target` must be a live Objective-C object.
pub(crate) unsafe fn create_custom_action(name: Id, target: Id, selector: Sel) -> OwnedObj {
    let cls = class(c"NSAccessibilityCustomAction");
    if cls.is_null() || name.is_null() || target.is_null() {
        // SAFETY: `OwnedObj::from_retained` permits null pointers.
        return unsafe { OwnedObj::from_retained(NIL) };
    }
    // SAFETY: `NSAccessibilityCustomAction` accepts `alloc` and `initWithName:target:selector:`.
    unsafe {
        let alloc = send_id_0(cls, sel(c"alloc"));
        let init: extern "C" fn(Id, Sel, Id, Id, Sel) -> Id = transmute(objc_msgSend as *const ());
        let raw = init(
            alloc,
            sel(c"initWithName:target:selector:"),
            name,
            target,
            selector,
        );
        OwnedObj::from_retained(raw)
    }
}
