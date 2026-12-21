//! This module hosts an offscreen `OFWView` and `A11yBridge` for headless macOS bridge tests.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, TryLockError};

use ofw_ui::{App, NodeId};

use crate::a11y::sync_after_frame;
use crate::app::{
    assert_main_thread, clear_state, has_state, install_headless_state, mark_window_closed,
    try_with_state, with_state_mut,
};
use crate::app_keys::with_headless_event;
use crate::menu::MenuAction;
use crate::menu_mac::choose_item;
use crate::objc::{AutoreleasePool, Id, NIL};
use crate::view;

fn initialize_application() {
    use crate::objc::{class, sel, send_id_0};
    // SAFETY: The caller runs on the main thread. AppKit needs NSApp for
    // window creation and for menu key equivalents to send actions.
    unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
}

static HEADLESS_LOCK: Mutex<()> = Mutex::new(());

/// `HeadlessA11y` binds an `App` to an offscreen `OFWView` without opening any `NSWindow`.
///
/// The host runs only on the main thread, refuses to replace an active `AppState`, and suppresses
/// live clipboard, menu, cursor and announcement side effects. Dropping `HeadlessA11y` marks the
/// window closed, tears down the bridge, clears thread-local app state and drains its pool.
pub struct HeadlessA11y {
    view: Id,
    _pool: AutoreleasePool,
    _guard: MutexGuard<'static, ()>,
}

impl HeadlessA11y {
    /// `new` mounts `app` on an offscreen `OFWView` and runs an initial accessibility bridge sync.
    pub fn new(app: App) -> HeadlessA11y {
        Self::mount(app, false)
    }

    /// Follow the same workspace motion preference and notifications as a live window.
    pub fn new_with_workspace_motion(app: App) -> HeadlessA11y {
        Self::mount(app, true)
    }

    /// Register the same text size persistence callback as [`crate::run_with_text_scale`].
    pub fn on_text_scale_changed(&mut self, save: impl Fn(f32) + 'static) {
        crate::preferences::on_text_scale_changed(save);
    }

    fn mount(app: App, follow_motion: bool) -> HeadlessA11y {
        assert_main_thread("HeadlessA11y::new");
        assert!(
            !has_state(),
            "HeadlessA11y cannot overwrite active AppState"
        );
        let guard = match HEADLESS_LOCK.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(err)) => err.into_inner(),
            Err(TryLockError::WouldBlock) => panic!("HeadlessA11y is already active"),
        };
        let pool = AutoreleasePool::new();
        let owned_view = view::create_view(app.size());
        let view_ptr = owned_view.as_ptr();
        install_headless_state(app, owned_view, follow_motion);
        HeadlessA11y {
            view: view_ptr,
            _pool: pool,
            _guard: guard,
        }
    }

    /// `with_native_menu` exposes a menu for inspection without starting menu tracking.
    /// Its pointer and target stay live for the duration of the callback.
    pub fn with_native_menu(items: &[crate::menu::MacMenuItem], inspect: impl FnOnce(Id)) {
        assert_main_thread("HeadlessA11y::with_native_menu");
        let _pool = AutoreleasePool::new();
        initialize_application();
        let target = crate::menu_target::create_menu_target();
        let menu = crate::menu_mac::build_ns_menu("", items, target.as_ptr());
        inspect(menu.as_ptr());
    }

    /// `with_native_window` exposes an unordered window for inspection during the callback.
    pub fn with_native_window(title: &str, size: ofw_ui::Size, inspect: impl FnOnce(Id)) {
        assert_main_thread("HeadlessA11y::with_native_window");
        let _pool = AutoreleasePool::new();
        initialize_application();
        let view = view::create_view(size);
        let delegate = crate::window::create_window_delegate();
        // SAFETY: Both retained objects outlive the unshown window.
        let window = unsafe {
            crate::window::create_window(title, size, size, view.as_ptr(), delegate.as_ptr())
        };
        inspect(window.as_ptr());
    }

    /// `view` returns the raw Objective-C pointer to the offscreen `OFWView`.
    pub fn view(&self) -> *mut c_void {
        self.view
    }

    /// `element` returns the live `OFAccessibilityElement` pointer for `id`, or null when absent.
    pub fn element(&self, id: NodeId) -> *mut c_void {
        try_with_state(|s| s.a11y.element(id)).unwrap_or(NIL)
    }

    /// `element_count` returns the number of cached `OFAccessibilityElement` proxies in the bridge.
    pub fn element_count(&self) -> usize {
        try_with_state(|s| s.a11y.len()).unwrap_or(0)
    }

    /// `suppressed_side_effects` returns how many clipboard, menu or speech effects headless mode
    /// suppressed.
    pub fn suppressed_side_effects(&self) -> usize {
        try_with_state(|s| s.headless_effects.total()).unwrap_or(0)
    }

    /// `take_posted_notifications` drains the names of accessibility notifications delivered to
    /// live targets since the last call, in delivery order.
    pub fn take_posted_notifications(&mut self) -> Vec<&'static str> {
        with_state_mut(|s| std::mem::take(&mut s.headless_effects.posted)).unwrap_or_default()
    }

    /// `with_app` runs `f` against the live [`App`] held by this headless host.
    pub fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        with_state_mut(|s| f(&mut s.app)).expect("headless app state is installed")
    }

    /// `sync` reconciles the `A11yBridge` against the current snapshot and posts notifications.
    pub fn sync(&mut self) {
        sync_after_frame();
    }

    /// `dispatch_event` routes `ev` through `app::dispatch_event` on this headless host.
    pub fn dispatch_event(&mut self, ev: ofw_ui::Event) -> ofw_ui::Handled {
        crate::app::dispatch_event(ev)
    }

    /// `set_active` runs the window key-status and app activation paths the window and app
    /// delegates run when the user switches away (`false`) or back (`true`): a switch away also
    /// abandons any composition, and both directions tell the widgets through `FocusWindow`.
    pub fn set_active(&mut self, active: bool) {
        if active {
            self.set_app_active(true);
            self.set_window_key(true);
        } else {
            self.set_window_key(false);
            self.set_app_active(false);
        }
    }

    /// `set_window_key` runs only the window delegate's become-key (`true`) or resign-key
    /// (`false`) path, as when another window of the app takes key status.
    pub fn set_window_key(&mut self, key: bool) {
        if key {
            crate::app::window_did_become_key();
        } else {
            crate::app::window_did_resign_key();
        }
    }

    /// `set_app_active` runs only the app delegate's activation (`true`) or deactivation (`false`)
    /// path, as when the app deactivates while its window stays key.
    pub fn set_app_active(&mut self, active: bool) {
        if active {
            crate::app::set_app_active(true);
        } else {
            crate::app::app_did_resign_active();
        }
    }

    /// `is_window_key` reports whether the window is key, as the window delegate path last set.
    pub fn is_window_key(&self) -> bool {
        try_with_state(|s| s.secure_input.is_window_key()).unwrap_or(false)
    }

    /// `is_app_active` reports whether the app is active, as the app delegate path last set.
    pub fn is_app_active(&self) -> bool {
        try_with_state(|s| s.secure_input.is_app_active()).unwrap_or(false)
    }

    /// `choose_menu_item` chooses the menu item for `action` as AppKit does while it handles
    /// `event`, a key equivalent's key-down or a mouse event: the item is built as the menu bar or
    /// a context menu builds it, and `NSApp` sends its action to its target. A context item
    /// reaches an opener only through [`HeadlessA11y::choose_context_item`].
    ///
    /// Safe code cannot pass it an unchecked pointer:
    ///
    /// ```compile_fail,E0133
    /// use ofw_mac::menu::{MenuAction, CMD_CUT};
    ///
    /// fn choose(host: &mut ofw_mac::a11y::HeadlessA11y) {
    ///     host.choose_menu_item(std::ptr::null_mut(), MenuAction::MenuBar(CMD_CUT));
    /// }
    /// ```
    ///
    /// # Safety
    ///
    /// `event` must be null or a live `NSEvent`.
    pub unsafe fn choose_menu_item(&mut self, event: *mut c_void, action: MenuAction) {
        // SAFETY: The caller passes null or a live `NSEvent`, which outlives this call.
        unsafe { with_headless_event(event, || choose_item(action)) };
    }

    /// `choose_context_item` chooses item `id` of the context menu `opener` opened, as AppKit does
    /// while that menu is open and handling `event`.
    ///
    /// # Safety
    ///
    /// `event` must be null or a live `NSEvent`.
    pub unsafe fn choose_context_item(&mut self, event: *mut c_void, opener: NodeId, id: u32) {
        let prev = with_state_mut(|s| s.menu_opener.replace(opener)).flatten();
        // SAFETY: The caller passes null or a live `NSEvent`.
        unsafe { self.choose_menu_item(event, MenuAction::Context(id)) };
        with_state_mut(|s| s.menu_opener = prev);
    }

    /// `script_context_choice` makes the next context menu that opens choose its item `id` as
    /// AppKit does when the user picks it inside the menu's tracking loop while handling `event`.
    ///
    /// # Safety
    ///
    /// `event` must be null or a live `NSEvent` until that menu opens or this host drops.
    pub unsafe fn script_context_choice(&mut self, event: *mut c_void, id: u32) {
        with_state_mut(|s| s.headless_effects.context_choice = Some((event, id)));
    }

    /// `teardown` marks the headless window closed and destroys every cached accessibility element.
    pub fn teardown(&mut self) {
        mark_window_closed();
    }
}

impl Drop for HeadlessA11y {
    fn drop(&mut self) {
        mark_window_closed();
        clear_state();
    }
}
