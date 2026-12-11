//! This module registers `OFAccessibilityElement`, manages its node-id ivar and resolves live nodes.

use std::ffi::{c_void, CStr};
use std::mem::{align_of, size_of};
use std::sync::OnceLock;

use ofw_ui::{A11yNode, A11ySnapshot, NodeId, States};

use crate::a11y::objc_ext::{
    class_addIvar, class_getInstanceVariable, ivar_getOffset, object_getClass, retain_autorelease,
    retain_owned,
};
use crate::a11y::{
    actions, allowed, element, element_state, notify, table, table_item, text, text_geom,
};
use crate::app::{with_state, with_state_mut, AppState};
use crate::objc::{
    add_method, class, class_addProtocol, objc_allocateClassPair, objc_registerClassPair, protocol,
    sel, send_id_0, Class, Id, OwnedObj, NIL, YES,
};

const IVAR_NODE_ID: &CStr = c"_ofw_node_id";

static ELEMENT_CLASS: OnceLock<(usize, isize)> = OnceLock::new();

pub(crate) fn element_class_info() -> (Class, isize) {
    let &(raw_cls, offset) = ELEMENT_CLASS.get_or_init(|| {
        notify::enable_protected_content();
        // SAFETY: `NSAccessibilityElement` is a valid superclass and `OFAccessibilityElement`
        // registers once.
        let cls = unsafe {
            objc_allocateClassPair(
                class(c"NSAccessibilityElement"),
                c"OFAccessibilityElement".as_ptr(),
                0,
            )
        };
        assert!(
            !cls.is_null(),
            "OFAccessibilityElement class pair allocates"
        );
        register_node_id_ivar(cls);
        register_all_methods(cls);
        attach_a11y_protocol(cls);
        // SAFETY: Ivar, protocol and methods have been attached to the un-registered class pair.
        unsafe { objc_registerClassPair(cls) };
        let offset = lookup_node_id_offset(cls);
        (cls as usize, offset)
    });
    (raw_cls as Class, offset)
}

fn register_node_id_ivar(cls: Class) {
    let size = size_of::<u64>();
    let align_log2 = align_of::<u64>().trailing_zeros() as u8;
    // SAFETY: `cls` is un-registered and `_ofw_node_id` encodes one 64-bit unsigned integer.
    let ok = unsafe { class_addIvar(cls, IVAR_NODE_ID.as_ptr(), size, align_log2, c"Q".as_ptr()) };
    assert!(ok == YES, "OFAccessibilityElement _ofw_node_id ivar adds");
}

fn register_all_methods(cls: Class) {
    // SAFETY: `cls` is an un-registered `OFAccessibilityElement` class pair.
    unsafe {
        element::register_element_methods(cls);
        element_state::register_state_methods(cls);
        allowed::register_allowed_method(cls);
        actions::register_action_methods(cls);
        table::register_table_methods(cls);
        table_item::register_table_item_methods(cls);
        text::register_text_methods(cls);
        text_geom::register_text_geom_methods(cls);
    }
}

fn attach_a11y_protocol(cls: Class) {
    let proto = protocol(c"NSAccessibility");
    if !proto.is_null() {
        // SAFETY: `cls` is un-registered and `proto` is the live `NSAccessibility` protocol.
        unsafe {
            let _ = class_addProtocol(cls, proto);
        }
    }
}

fn lookup_node_id_offset(cls: Class) -> isize {
    // SAFETY: `cls` was just registered with `_ofw_node_id`.
    unsafe {
        let ivar = class_getInstanceVariable(cls, IVAR_NODE_ID.as_ptr());
        assert!(!ivar.is_null(), "_ofw_node_id ivar resolves");
        let offset = ivar_getOffset(ivar);
        assert!(offset > 0, "_ofw_node_id offset sits past isa");
        offset
    }
}

/// `add_methods` registers every `(selector, imp, encoding)` triple on un-registered `cls`.
///
/// # Safety
///
/// `cls` must be un-registered and each IMP must match its declared Objective-C type encoding.
pub(crate) unsafe fn add_methods(cls: Class, methods: &[(&CStr, *const c_void, &CStr)]) {
    for &(name, imp, types) in methods {
        // SAFETY: Caller contract guarantees `cls` is un-registered and `imp` matches `types`.
        assert!(unsafe { add_method(cls, name, imp, types) });
    }
}

/// `create_element` allocates a retained `OFAccessibilityElement` bound to `id`.
pub(crate) fn create_element(id: NodeId) -> OwnedObj {
    let (cls, offset) = element_class_info();
    // SAFETY: `cls` is registered `OFAccessibilityElement` with `_ofw_node_id` at `offset`.
    unsafe {
        let alloc = send_id_0(cls, sel(c"alloc"));
        let obj = OwnedObj::from_retained(send_id_0(alloc, sel(c"init")));
        assert!(!obj.as_ptr().is_null(), "OFAccessibilityElement allocates");
        let slot = (obj.as_ptr() as *mut u8).offset(offset) as *mut u64;
        slot.write_unaligned(id.raw());
        obj
    }
}

/// `node_raw_id` verifies `this` is an `OFAccessibilityElement` and reads its non-zero node id.
pub(crate) fn node_raw_id(this: Id) -> Option<u64> {
    if this.is_null() {
        return None;
    }
    let (cls, offset) = element_class_info();
    // SAFETY: `this` is non-null; `object_getClass` verifies `this` is an `OFAccessibilityElement`
    // before reading `_ofw_node_id` at `offset`.
    unsafe {
        if object_getClass(this) != cls {
            return None;
        }
        let slot = (this as *const u8).offset(offset) as *const u64;
        let raw = slot.read_unaligned();
        (raw != 0).then_some(raw)
    }
}

/// `with_live_node` resolves `this` against the open, unlocked snapshot on the current thread.
pub(crate) fn with_live_node<R>(
    this: Id,
    f: impl FnOnce(&AppState, &A11ySnapshot, &A11yNode) -> R,
) -> Option<R> {
    let raw = node_raw_id(this)?;
    with_state(|state| {
        if !state.window_open {
            return None;
        }
        let snapshot = state.app.a11y_snapshot();
        if snapshot.locked {
            return None;
        }
        let node = snapshot.nodes.iter().find(|n| n.id.raw() == raw)?;
        if node.states.contains(States::INACCESSIBLE) {
            return None;
        }
        Some(f(state, &snapshot, node))
    })
    .flatten()
}

/// `element_ptr_for` ensures a live element for `id` and returns a retained autoreleased pointer.
pub(crate) fn element_ptr_for(id: NodeId) -> Id {
    let raw = with_state_mut(|state| {
        if !state.window_open {
            return NIL;
        }
        let snapshot = state.app.a11y_snapshot();
        if snapshot.locked
            || id == snapshot.root
            || snapshot
                .node(id)
                .is_none_or(|n| n.states.contains(States::INACCESSIBLE))
        {
            return NIL;
        }
        state.a11y.ensure_element(id)
    })
    .unwrap_or(NIL);
    // SAFETY: `raw` is either null or retained inside `state.a11y.elements` on this thread.
    unsafe { retain_autorelease(raw) }
}

/// `child_element_ptrs` ensures retained elements for visible non-root `ids`.
pub(crate) fn child_element_ptrs(ids: &[NodeId]) -> Vec<Id> {
    with_state_mut(|state| {
        if !state.window_open {
            return Vec::new();
        }
        let snapshot = state.app.a11y_snapshot();
        if snapshot.locked {
            return Vec::new();
        }
        ids.iter()
            .copied()
            .filter(|&id| {
                id != snapshot.root
                    && snapshot
                        .node(id)
                        .is_some_and(|n| !n.states.contains(States::INACCESSIBLE))
            })
            .map(|id| state.a11y.ensure_element(id))
            .filter(|p| !p.is_null())
            .collect()
    })
    .unwrap_or_default()
}

/// `retained_view_handle` returns a retained handle to the active `OFWView`, when open.
pub(crate) fn retained_view_handle(this: Id) -> Option<(ofw_ui::Rect, OwnedObj)> {
    with_live_node(this, |state, _, node| {
        // SAFETY: `state.view` is either null or the live `OFWView` owned by `STATE`.
        let view = unsafe { retain_owned(state.view) };
        (node.bounds, view)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objc::AutoreleasePool;

    #[test]
    fn node_raw_id_rejects_null_and_foreign_objects() {
        let _pool = AutoreleasePool::new();
        assert_eq!(node_raw_id(NIL), None);
        // SAFETY: `NSObject` responds to `alloc` and `init`.
        let foreign = unsafe {
            let alloc = send_id_0(class(c"NSObject"), sel(c"alloc"));
            OwnedObj::from_retained(send_id_0(alloc, sel(c"init")))
        };
        assert_eq!(node_raw_id(foreign.as_ptr()), None);
        let id = NodeId::next();
        let elem = create_element(id);
        assert_eq!(node_raw_id(elem.as_ptr()), Some(id.raw()));
    }
}
