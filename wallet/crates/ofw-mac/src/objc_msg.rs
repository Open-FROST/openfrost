//! This module holds typed non-variadic `objc_msgSend` call shapes for AppKit and Foundation.

use std::mem::transmute;

#[cfg(target_arch = "x86_64")]
use crate::objc::objc_msgSend_stret;
use crate::objc::{
    objc_msgSend, objc_msgSendSuper, Bool, Class, Id, NSPoint, NSRect, NSSize, ObjcSuper, Sel,
};

/// # Safety
///
/// `obj` must accept `selector` with signature `void (id, SEL, id)`.
pub unsafe fn send_void_1_id(obj: Id, selector: Sel, arg: Id) {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, Id) = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, arg);
}

/// # Safety
///
/// `obj` must accept `selector` with signature `void (id, SEL, BOOL)`.
pub unsafe fn send_void_1_bool(obj: Id, selector: Sel, arg: Bool) {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, Bool) = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, arg);
}

/// # Safety
///
/// `obj` must accept `selector` with signature `void (id, SEL, NSSize)`.
pub unsafe fn send_void_1_size(obj: Id, selector: Sel, arg: NSSize) {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, NSSize) = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, arg);
}

/// # Safety
///
/// `obj` must accept `selector` with signature `BOOL (id, SEL)`.
pub unsafe fn send_bool_0(obj: Id, selector: Sel) -> Bool {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel) -> Bool = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `BOOL (id, SEL, id)`.
pub unsafe fn send_bool_1_id(obj: Id, selector: Sel, arg: Id) -> Bool {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, Id) -> Bool = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, arg)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `BOOL (id, SEL, NSInteger)`.
pub unsafe fn send_bool_1_isize(obj: Id, selector: Sel, arg: isize) -> Bool {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, isize) -> Bool = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, arg)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `BOOL (id, SEL, SEL)`.
pub unsafe fn send_bool_1_sel(obj: Id, selector: Sel, target: Sel) -> Bool {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, Sel) -> Bool = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, target)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `unsigned short (id, SEL)`.
pub unsafe fn send_u16_0(obj: Id, selector: Sel) -> u16 {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel) -> u16 = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSUInteger (id, SEL)`.
pub unsafe fn send_u64_0(obj: Id, selector: Sel) -> u64 {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel) -> u64 = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSInteger (id, SEL)`.
pub unsafe fn send_isize_0(obj: Id, selector: Sel) -> isize {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel) -> isize = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `CGFloat (id, SEL)`.
pub unsafe fn send_f64_0(obj: Id, selector: Sel) -> f64 {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel) -> f64 = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `id (id, SEL, id)`.
pub unsafe fn send_id_1_id(obj: Id, selector: Sel, arg: Id) -> Id {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, Id) -> Id = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, arg)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `id (id, SEL, NSRect)`.
pub unsafe fn send_id_1_rect(obj: Id, selector: Sel, rect: NSRect) -> Id {
    // SAFETY: `objc_msgSend` is cast to the exact non-variadic call shape for `selector`.
    let f: extern "C" fn(Id, Sel, NSRect) -> Id = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, rect)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSPoint (id, SEL)`.
pub unsafe fn send_point_0(obj: Id, selector: Sel) -> NSPoint {
    // SAFETY: 16-byte `NSPoint` returns in registers via `objc_msgSend` on arm64 and x86_64.
    let f: extern "C" fn(Id, Sel) -> NSPoint = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSPoint (id, SEL, NSPoint, id)`.
pub unsafe fn send_point_2(obj: Id, selector: Sel, point: NSPoint, other: Id) -> NSPoint {
    // SAFETY: 16-byte `NSPoint` returns in registers via `objc_msgSend` on arm64 and x86_64.
    let f: extern "C" fn(Id, Sel, NSPoint, Id) -> NSPoint =
        unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, point, other)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSRect (id, SEL)`.
#[cfg(target_arch = "aarch64")]
pub unsafe fn send_rect_0(obj: Id, selector: Sel) -> NSRect {
    // SAFETY: On arm64, `NSRect` is a four-`f64` HFA returned in floating-point registers `d0..d3`.
    let f: extern "C" fn(Id, Sel) -> NSRect = unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSRect (id, SEL)`.
#[cfg(target_arch = "x86_64")]
pub unsafe fn send_rect_0(obj: Id, selector: Sel) -> NSRect {
    let mut out = std::mem::MaybeUninit::<NSRect>::uninit();
    // SAFETY: On x86_64, 32-byte `NSRect` returns use `objc_msgSend_stret` with an out pointer.
    let f: extern "C" fn(*mut NSRect, Id, Sel) =
        unsafe { transmute(objc_msgSend_stret as *const ()) };
    f(out.as_mut_ptr(), obj, selector);
    // SAFETY: `objc_msgSend_stret` initialized `out`.
    unsafe { out.assume_init() }
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSRect (id, SEL, NSRect)`.
#[cfg(target_arch = "aarch64")]
pub unsafe fn send_rect_1_rect(obj: Id, selector: Sel, rect: NSRect) -> NSRect {
    // SAFETY: On arm64, `NSRect` is a four-`f64` HFA returned in floating-point registers `d0..d3`.
    let f: extern "C" fn(Id, Sel, NSRect) -> NSRect =
        unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, rect)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSRect (id, SEL, NSRect)`.
#[cfg(target_arch = "x86_64")]
pub unsafe fn send_rect_1_rect(obj: Id, selector: Sel, rect: NSRect) -> NSRect {
    let mut out = std::mem::MaybeUninit::<NSRect>::uninit();
    // SAFETY: On x86_64, 32-byte `NSRect` returns use `objc_msgSend_stret`.
    let f: extern "C" fn(*mut NSRect, Id, Sel, NSRect) =
        unsafe { transmute(objc_msgSend_stret as *const ()) };
    f(out.as_mut_ptr(), obj, selector, rect);
    // SAFETY: `objc_msgSend_stret` initialized `out`.
    unsafe { out.assume_init() }
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSRect (id, SEL, NSRect, id)`.
#[cfg(target_arch = "aarch64")]
pub unsafe fn send_rect_2_rect_id(obj: Id, selector: Sel, rect: NSRect, other: Id) -> NSRect {
    // SAFETY: On arm64, `NSRect` is a four-`f64` HFA returned in floating-point registers `d0..d3`.
    let f: extern "C" fn(Id, Sel, NSRect, Id) -> NSRect =
        unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, rect, other)
}

/// # Safety
///
/// `obj` must accept `selector` with signature `NSRect (id, SEL, NSRect, id)`.
#[cfg(target_arch = "x86_64")]
pub unsafe fn send_rect_2_rect_id(obj: Id, selector: Sel, rect: NSRect, other: Id) -> NSRect {
    let mut out = std::mem::MaybeUninit::<NSRect>::uninit();
    // SAFETY: On x86_64, 32-byte `NSRect` returns use `objc_msgSend_stret`.
    let f: extern "C" fn(*mut NSRect, Id, Sel, NSRect, Id) =
        unsafe { transmute(objc_msgSend_stret as *const ()) };
    f(out.as_mut_ptr(), obj, selector, rect, other);
    // SAFETY: `objc_msgSend_stret` initialized `out`.
    unsafe { out.assume_init() }
}

/// # Safety
///
/// `obj` must be an allocated `NSWindow` accepting `initWithContentRect:styleMask:backing:defer:`.
pub unsafe fn send_init_window(
    obj: Id,
    selector: Sel,
    rect: NSRect,
    style: usize,
    backing: usize,
    defer: Bool,
) -> Id {
    // SAFETY: `objc_msgSend` matches `NSWindow`'s initializer parameter ABI.
    let f: extern "C" fn(Id, Sel, NSRect, usize, usize, Bool) -> Id =
        unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, rect, style, backing, defer)
}

/// # Safety
///
/// `obj` must be an allocated `NSTrackingArea` accepting `initWithRect:options:owner:userInfo:`.
pub unsafe fn send_init_tracking_area(
    obj: Id,
    selector: Sel,
    rect: NSRect,
    options: usize,
    owner: Id,
    info: Id,
) -> Id {
    // SAFETY: `objc_msgSend` matches `NSTrackingArea`'s initializer parameter ABI.
    let f: extern "C" fn(Id, Sel, NSRect, usize, Id, Id) -> Id =
        unsafe { transmute(objc_msgSend as *const ()) };
    f(obj, selector, rect, options, owner, info)
}

/// # Safety
///
/// `obj` must inherit from `super_class`, which must accept `selector` with signature `void (id, SEL)`.
pub unsafe fn send_super_void_0(obj: Id, super_class: Class, selector: Sel) {
    let mut sup = ObjcSuper {
        receiver: obj,
        super_class,
    };
    // SAFETY: `objc_msgSendSuper` is cast to the exact non-variadic signature for `selector`.
    let f: extern "C" fn(*mut ObjcSuper, Sel) =
        unsafe { transmute(objc_msgSendSuper as *const ()) };
    f(&mut sup, selector);
}
