//! This module hosts an offscreen `OFWView` and `A11yBridge` for headless macOS bridge tests.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

use ofw_ui::{App, NodeId};

use crate::a11y::{sync_live_state, teardown_live_state};
use crate::app::{install_headless_state, with_state, with_state_mut};
use crate::objc::{AutoreleasePool, Id, NIL};
use crate::view;

static HEADLESS_LOCK: Mutex<()> = Mutex::new(());

/// `HeadlessA11y` binds an `App` to an offscreen `OFWView` without opening any `NSWindow`.
///
/// Dropping `HeadlessA11y` tears down the accessibility bridge, clears thread-local app state and
/// drains its autorelease pool.
pub struct HeadlessA11y {
    view: Id,
    _pool: AutoreleasePool,
    _guard: MutexGuard<'static, ()>,
}

impl HeadlessA11y {
    /// `new` mounts `app` on an offscreen `OFWView` and runs an initial accessibility bridge sync.
    pub fn new(app: App) -> HeadlessA11y {
        let guard = HEADLESS_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let pool = AutoreleasePool::new();
        let owned_view = view::create_view(app.size());
        let view_ptr = owned_view.as_ptr();
        install_headless_state(app, owned_view);
        sync_live_state();
        HeadlessA11y {
            view: view_ptr,
            _pool: pool,
            _guard: guard,
        }
    }

    /// `view` returns the raw Objective-C pointer to the offscreen `OFWView`.
    pub fn view(&self) -> *mut c_void {
        self.view
    }

    /// `element` returns the live `OFAccessibilityElement` pointer for `id`, or null when absent.
    pub fn element(&self, id: NodeId) -> *mut c_void {
        with_state(|s| s.a11y.element(id)).unwrap_or(NIL)
    }

    /// `element_count` returns the number of cached `OFAccessibilityElement` proxies in the bridge.
    pub fn element_count(&self) -> usize {
        with_state(|s| s.a11y.len()).unwrap_or(0)
    }

    /// `with_app` runs `f` against the live [`App`] held by this headless host.
    pub fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        with_state_mut(|s| f(&mut s.app)).expect("headless app state is installed")
    }

    /// `sync` reconciles the `A11yBridge` against the current snapshot and posts notifications.
    pub fn sync(&mut self) {
        sync_live_state();
    }

    /// `dispatch_event` routes `ev` through `app::dispatch_event` on this headless host.
    pub fn dispatch_event(&mut self, ev: ofw_ui::Event) -> ofw_ui::Handled {
        crate::app::dispatch_event(ev)
    }

    /// `teardown` marks the headless window closed and destroys every cached accessibility element.
    pub fn teardown(&mut self) {
        crate::app::mark_window_closed();
    }
}

impl Drop for HeadlessA11y {
    fn drop(&mut self) {
        teardown_live_state();
        crate::app::clear_state();
    }
}
