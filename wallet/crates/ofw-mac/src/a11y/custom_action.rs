//! This module registers `OFWCustomAction` to bind native custom actions to stable toolkit tokens.

use std::ffi::CStr;
use std::mem::{align_of, size_of, transmute};
use std::sync::OnceLock;

use crate::a11y::objc_ext::{
    class_addIvar, class_getInstanceVariable, ivar_getOffset, object_getClass,
};
use crate::objc::{
    class, objc_allocateClassPair, objc_msgSend, objc_registerClassPair, sel, send_id_0, Class, Id,
    OwnedObj, Sel, NIL, YES,
};

const IVAR_ACTION_TOKEN: &CStr = c"_ofw_action_token";

pub(crate) const SYNTHETIC_TOGGLE_LABEL: &str = "Toggle selection";

static CUSTOM_ACTION_CLASS: OnceLock<(usize, isize)> = OnceLock::new();

fn custom_action_class_info() -> (Class, isize) {
    let &(raw_cls, offset) = CUSTOM_ACTION_CLASS.get_or_init(|| {
        let super_cls = class(c"NSAccessibilityCustomAction");
        assert!(
            !super_cls.is_null(),
            "NSAccessibilityCustomAction class exists"
        );
        // SAFETY: `NSAccessibilityCustomAction` is a valid superclass registered once.
        let cls = unsafe { objc_allocateClassPair(super_cls, c"OFWCustomAction".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWCustomAction class pair allocates");
        register_token_ivar(cls);
        // SAFETY: The scalar ivar has been added before registering the class pair.
        unsafe { objc_registerClassPair(cls) };
        let offset = lookup_token_offset(cls);
        (cls as usize, offset)
    });
    (raw_cls as Class, offset)
}

fn register_token_ivar(cls: Class) {
    let size = size_of::<u64>();
    let align_log2 = align_of::<u64>().trailing_zeros() as u8;
    // SAFETY: `cls` is un-registered and `_ofw_action_token` encodes one 64-bit integer.
    let ok = unsafe {
        class_addIvar(
            cls,
            IVAR_ACTION_TOKEN.as_ptr(),
            size,
            align_log2,
            c"Q".as_ptr(),
        )
    };
    assert!(ok == YES, "OFWCustomAction _ofw_action_token ivar adds");
}

fn lookup_token_offset(cls: Class) -> isize {
    // SAFETY: `cls` was just registered with `_ofw_action_token`.
    unsafe {
        let ivar = class_getInstanceVariable(cls, IVAR_ACTION_TOKEN.as_ptr());
        assert!(!ivar.is_null(), "_ofw_action_token ivar resolves");
        let offset = ivar_getOffset(ivar);
        assert!(offset > 0, "_ofw_action_token offset sits past isa");
        offset
    }
}

/// `create_tokenized_action` allocates a retained `OFWCustomAction` carrying `token`.
///
/// # Safety
///
/// `name` must be a live `NSString` and `target` must be a live Objective-C object.
pub(crate) unsafe fn create_tokenized_action(
    name: Id,
    target: Id,
    selector: Sel,
    token: u64,
) -> OwnedObj {
    if name.is_null() || target.is_null() || token == 0 {
        // SAFETY: `OwnedObj::from_retained` permits null pointers.
        return unsafe { OwnedObj::from_retained(NIL) };
    }
    let (cls, offset) = custom_action_class_info();
    // SAFETY: `OFWCustomAction` inherits `initWithName:target:selector:` and owns `_ofw_action_token`.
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
        let obj = OwnedObj::from_retained(raw);
        if write_action_token(obj.as_ptr(), cls, offset, token) {
            obj
        } else {
            OwnedObj::from_retained(NIL)
        }
    }
}

/// `write_action_token` stores `token` and returns `true` only when `obj` is an `OFWCustomAction`.
/// Any other object, such as a substitute returned by `init`, gets no write and is dropped.
///
/// # Safety
///
/// `obj` must be null or a live Objective-C object.
unsafe fn write_action_token(obj: Id, cls: Class, offset: isize, token: u64) -> bool {
    // SAFETY: `obj` is a live object by caller contract, so `object_getClass` may read its isa.
    if obj.is_null() || unsafe { object_getClass(obj) } != cls {
        return false;
    }
    // SAFETY: `obj` is an `OFWCustomAction`, whose `_ofw_action_token` ivar sits at `offset`.
    unsafe {
        let slot = (obj as *mut u8).offset(offset) as *mut u64;
        slot.write_unaligned(token);
    }
    true
}

/// `action_token` verifies `obj` is an `OFWCustomAction` and reads its non-zero token.
///
/// # Safety
///
/// `obj` must be null or a valid Objective-C object pointer.
pub(crate) unsafe fn action_token(obj: Id) -> Option<u64> {
    if obj.is_null() {
        return None;
    }
    let (cls, offset) = custom_action_class_info();
    // SAFETY: `obj` is a valid Objective-C object by caller contract; `object_getClass` verifies
    // `OFWCustomAction` before reading `_ofw_action_token` at `offset`.
    unsafe {
        if object_getClass(obj) != cls {
            return None;
        }
        let slot = (obj as *const u8).offset(offset) as *const u64;
        let token = slot.read_unaligned();
        (token != 0).then_some(token)
    }
}
