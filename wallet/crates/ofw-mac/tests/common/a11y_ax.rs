//! Headless AppKit `NSAccessibilityEntryPoint*` wrappers for `ofw-mac` tests.

use std::ffi::{c_char, CStr};
use std::mem::transmute;

use super::a11y_objc::{read_array, read_str, sel, Bool, Id, Sel, YES};

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_msgSend();
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    fn NSAccessibilityEntryPointAttributeNames(element: Id) -> Id;
    fn NSAccessibilityEntryPointValueForAttribute(element: Id, attr: Id) -> Id;
    fn NSAccessibilityEntryPointIsAttributeSettable(element: Id, attr: Id) -> Bool;
}

fn ns_str_temp(name: &CStr) -> Id {
    // SAFETY: `NSString` responds to `stringWithUTF8String:` returning an autoreleased `NSString`.
    unsafe {
        let cls = objc_getClass(c"NSString".as_ptr());
        let f: extern "C" fn(Id, Sel, *const c_char) -> Id = transmute(objc_msgSend as *const ());
        f(cls, sel(c"stringWithUTF8String:"), name.as_ptr())
    }
}

pub fn ax_attr_names(elem: Id) -> Vec<String> {
    // SAFETY: `elem` is a live `OFAccessibilityElement` inside `HeadlessA11y`'s autorelease pool.
    let arr = unsafe { NSAccessibilityEntryPointAttributeNames(elem) };
    read_array(arr).into_iter().filter_map(read_str).collect()
}

pub fn ax_str_attr(elem: Id, attr: &CStr) -> Option<String> {
    let key = ns_str_temp(attr);
    // SAFETY: `elem` is live and `key` is an autoreleased `NSString` attribute name.
    read_str(unsafe { NSAccessibilityEntryPointValueForAttribute(elem, key) })
}

pub fn ax_is_settable(elem: Id, attr: &CStr) -> bool {
    let key = ns_str_temp(attr);
    // SAFETY: `elem` is live and `key` is an autoreleased `NSString` attribute name.
    unsafe { NSAccessibilityEntryPointIsAttributeSettable(elem, key) == YES }
}
