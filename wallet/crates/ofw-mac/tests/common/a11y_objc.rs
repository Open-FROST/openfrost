//! Typed Objective-C message helpers for headless macOS `NSAccessibility` tests.

use std::ffi::{c_char, c_void, CStr};
use std::mem::transmute;
use std::ptr::null_mut;

pub type Id = *mut c_void;
pub type Sel = *const c_void;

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

pub const NIL: Id = null_mut();

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size2 {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect2 {
    pub origin: Point2,
    pub size: Size2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range2 {
    pub location: usize,
    pub length: usize,
}

#[link(name = "objc")]
extern "C" {
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}

pub fn sel(name: &CStr) -> Sel {
    // SAFETY: `name` is a nul-terminated Objective-C selector name.
    unsafe { sel_registerName(name.as_ptr()) }
}

pub fn msg_id(obj: Id, name: &CStr) -> Id {
    // SAFETY: Caller passes a valid ObjC object accepting `id (id, SEL)`.
    unsafe {
        transmute::<*const (), extern "C" fn(Id, Sel) -> Id>(objc_msgSend as *const ())(
            obj,
            sel(name),
        )
    }
}

pub fn msg_bool(obj: Id, name: &CStr) -> bool {
    // SAFETY: Caller passes a valid ObjC object accepting `BOOL (id, SEL)`.
    unsafe {
        transmute::<*const (), extern "C" fn(Id, Sel) -> Bool>(objc_msgSend as *const ())(
            obj,
            sel(name),
        ) == YES
    }
}

pub fn msg_bool_1_id(obj: Id, name: &CStr, arg: Id) -> bool {
    // SAFETY: Caller passes a valid ObjC object accepting `BOOL (id, SEL, id)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Id) -> Bool = transmute(objc_msgSend as *const ());
        f(obj, sel(name), arg) == YES
    }
}

pub fn msg_set_bool(obj: Id, name: &CStr, value: bool) {
    let flag = if value { YES } else { NO };
    // SAFETY: Caller passes a valid ObjC object accepting `void (id, SEL, BOOL)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Bool) = transmute(objc_msgSend as *const ());
        f(obj, sel(name), flag);
    }
}

pub fn msg_selector_allowed(obj: Id, target: &CStr) -> bool {
    // SAFETY: `obj` implements `isAccessibilitySelectorAllowed:` with `BOOL (id, SEL, SEL)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Sel) -> Bool = transmute(objc_msgSend as *const ());
        f(obj, sel(c"isAccessibilitySelectorAllowed:"), sel(target)) == YES
    }
}

pub fn msg_isize(obj: Id, name: &CStr) -> isize {
    // SAFETY: Caller passes a valid ObjC object accepting `NSInteger (id, SEL)`.
    unsafe {
        transmute::<*const (), extern "C" fn(Id, Sel) -> isize>(objc_msgSend as *const ())(
            obj,
            sel(name),
        )
    }
}

pub fn msg_isize_1(obj: Id, name: &CStr, arg: isize) -> isize {
    // SAFETY: Caller passes a valid ObjC object accepting `NSInteger (id, SEL, NSInteger)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, isize) -> isize = transmute(objc_msgSend as *const ());
        f(obj, sel(name), arg)
    }
}

pub fn msg_range(obj: Id, name: &CStr) -> Range2 {
    // SAFETY: 16-byte `NSRange` returns in registers on both arm64 and x86_64.
    unsafe {
        transmute::<*const (), extern "C" fn(Id, Sel) -> Range2>(objc_msgSend as *const ())(
            obj,
            sel(name),
        )
    }
}

pub fn msg_set_range(obj: Id, name: &CStr, range: Range2) {
    // SAFETY: Caller passes a valid ObjC object accepting `void (id, SEL, NSRange)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Range2) = transmute(objc_msgSend as *const ());
        f(obj, sel(name), range);
    }
}

pub fn msg_id_range(obj: Id, name: &CStr, range: Range2) -> Id {
    // SAFETY: Caller passes a valid ObjC object accepting `id (id, SEL, NSRange)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Range2) -> Id = transmute(objc_msgSend as *const ());
        f(obj, sel(name), range)
    }
}

pub fn msg_hit_test(obj: Id, point: Point2) -> Id {
    // SAFETY: `obj` implements `accessibilityHitTest:` with `id (id, SEL, NSPoint)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Point2) -> Id = transmute(objc_msgSend as *const ());
        f(obj, sel(c"accessibilityHitTest:"), point)
    }
}

pub fn msg_range_for_pos(obj: Id, point: Point2) -> Range2 {
    // SAFETY: 16-byte `NSRange` returns in registers on both arm64 and x86_64.
    unsafe {
        let f: extern "C" fn(Id, Sel, Point2) -> Range2 = transmute(objc_msgSend as *const ());
        f(obj, sel(c"accessibilityRangeForPosition:"), point)
    }
}

pub fn msg_cell(obj: Id, col: isize, row: isize) -> Id {
    // SAFETY: `obj` implements `accessibilityCellForColumn:row:` with `id (id, SEL, q, q)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, isize, isize) -> Id = transmute(objc_msgSend as *const ());
        f(obj, sel(c"accessibilityCellForColumn:row:"), col, row)
    }
}

#[cfg(target_arch = "aarch64")]
pub fn msg_rect(obj: Id, name: &CStr) -> Rect2 {
    // SAFETY: On arm64, `NSRect` returns in floating-point registers via `objc_msgSend`.
    unsafe {
        let f: extern "C" fn(Id, Sel) -> Rect2 = transmute(objc_msgSend as *const ());
        f(obj, sel(name))
    }
}

#[cfg(target_arch = "x86_64")]
pub fn msg_rect(obj: Id, name: &CStr) -> Rect2 {
    let mut out = std::mem::MaybeUninit::<Rect2>::uninit();
    // SAFETY: On x86_64, 32-byte `NSRect` returns use `objc_msgSend_stret`.
    unsafe {
        let f: extern "C" fn(*mut Rect2, Id, Sel) = transmute(objc_msgSend_stret as *const ());
        f(out.as_mut_ptr(), obj, sel(name));
        out.assume_init()
    }
}

#[cfg(target_arch = "aarch64")]
pub fn msg_frame_for_range(obj: Id, range: Range2) -> Rect2 {
    // SAFETY: On arm64, `NSRect` returns in floating-point registers via `objc_msgSend`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Range2) -> Rect2 = transmute(objc_msgSend as *const ());
        f(obj, sel(c"accessibilityFrameForRange:"), range)
    }
}

#[cfg(target_arch = "x86_64")]
pub fn msg_frame_for_range(obj: Id, range: Range2) -> Rect2 {
    let mut out = std::mem::MaybeUninit::<Rect2>::uninit();
    // SAFETY: On x86_64, 32-byte `NSRect` returns use `objc_msgSend_stret`.
    unsafe {
        let f: extern "C" fn(*mut Rect2, Id, Sel, Range2) =
            transmute(objc_msgSend_stret as *const ());
        f(
            out.as_mut_ptr(),
            obj,
            sel(c"accessibilityFrameForRange:"),
            range,
        );
        out.assume_init()
    }
}

pub fn read_str(obj: Id) -> Option<String> {
    if obj.is_null() {
        return None;
    }
    // SAFETY: `obj` is a live `NSString` responding to `UTF8String`.
    unsafe {
        let f: extern "C" fn(Id, Sel) -> *const c_char = transmute(objc_msgSend as *const ());
        let ptr = f(obj, sel(c"UTF8String"));
        (!ptr.is_null()).then(|| CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }
}

pub fn msg_str(obj: Id, name: &CStr) -> Option<String> {
    read_str(msg_id(obj, name))
}

pub fn read_array(arr: Id) -> Vec<Id> {
    if arr.is_null() {
        return Vec::new();
    }
    // SAFETY: `arr` is a live `NSArray` responding to `count` and `objectAtIndex:`.
    unsafe {
        let count_fn: extern "C" fn(Id, Sel) -> usize = transmute(objc_msgSend as *const ());
        let at_fn: extern "C" fn(Id, Sel, usize) -> Id = transmute(objc_msgSend as *const ());
        let count = count_fn(arr, sel(c"count"));
        (0..count)
            .map(|i| at_fn(arr, sel(c"objectAtIndex:"), i))
            .collect()
    }
}

pub fn retain_obj(obj: Id) -> Id {
    if obj.is_null() {
        NIL
    } else {
        msg_id(obj, c"retain")
    }
}

pub fn release_obj(obj: Id) {
    if !obj.is_null() {
        // SAFETY: Caller hands over one +1 retain reference to `obj`.
        unsafe {
            transmute::<*const (), extern "C" fn(Id, Sel)>(objc_msgSend as *const ())(
                obj,
                sel(c"release"),
            )
        };
    }
}
