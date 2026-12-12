//! This module owns the main-thread `AppState` slot, thread checks and fallible borrow helpers.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_ui::{App, Cursor, NodeId, Point};

use crate::effects::is_secure_focus;
use crate::objc::{class, sel, Id, OwnedObj, YES};
use crate::objc_msg::send_bool_0;
use crate::secure::SecureInputState;

static NEXT_HOST_GEN: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(crate) struct HeadlessEffects {
    pub(crate) clipboard_suppressed: usize,
    pub(crate) menu_suppressed: usize,
    pub(crate) announcements_suppressed: usize,
}

impl HeadlessEffects {
    pub(crate) fn total(&self) -> usize {
        self.clipboard_suppressed + self.menu_suppressed + self.announcements_suppressed
    }
}

pub(crate) struct AppState {
    pub(crate) host_gen: u64,
    pub(crate) app: App,
    pub(crate) ime: crate::text_input::ImeState,
    pub(crate) secure_input: SecureInputState,
    pub(crate) a11y: crate::a11y::A11yBridge,
    pub(crate) view: Id,
    pub(crate) window: Id,
    menu_target: Option<OwnedObj>,
    pub(crate) cursor: Cursor,
    pub(crate) right_down: Option<Point>,
    pub(crate) menu_opener: Option<NodeId>,
    pub(crate) window_open: bool,
    pub(crate) headless: bool,
    pub(crate) headless_effects: HeadlessEffects,
    _owned: Vec<OwnedObj>,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    pub(crate) fn new(
        app: App,
        view: Id,
        window: Id,
        menu_target: Option<OwnedObj>,
        owned: Vec<OwnedObj>,
        headless: bool,
    ) -> AppState {
        let mut secure_input = SecureInputState::new();
        secure_input.set_secure_focus(is_secure_focus(&app.a11y_snapshot()));
        AppState {
            host_gen: NEXT_HOST_GEN.fetch_add(1, Ordering::Relaxed),
            app,
            ime: crate::text_input::ImeState::new(),
            secure_input,
            a11y: crate::a11y::A11yBridge::new(),
            view,
            window,
            menu_target,
            cursor: Cursor::Default,
            right_down: None,
            menu_opener: None,
            window_open: true,
            headless,
            headless_effects: HeadlessEffects::default(),
            _owned: owned,
        }
    }

    pub(crate) fn sync_focus_state(&mut self, effects: &mut Vec<ofw_ui::AppEffect>) -> Option<Id> {
        crate::text_input::sync_focus_state(
            &mut self.app,
            &mut self.ime,
            &mut self.secure_input,
            effects,
        )
        .then_some(self.view)
    }
}

pub(crate) fn is_main_thread() -> bool {
    // SAFETY: `NSThread` responds to `isMainThread` on any thread.
    unsafe { send_bool_0(class(c"NSThread"), sel(c"isMainThread")) == YES }
}

pub(crate) fn assert_main_thread(caller: &str) {
    assert!(is_main_thread(), "{caller} must execute on the main thread");
}

pub(crate) fn has_state() -> bool {
    STATE.with(|slot| slot.try_borrow().map_or(true, |guard| guard.is_some()))
}

pub(crate) fn is_headless() -> bool {
    try_with_state(|s| s.headless).unwrap_or(false)
}

/// `install_state` stores `state` only when the thread-local slot is empty so it never overwrites
/// live state or drops Objective-C objects while holding a `RefMut` borrow.
pub(crate) fn install_state(state: AppState) {
    STATE.with(|slot| {
        let mut guard = slot.borrow_mut();
        assert!(guard.is_none(), "AppState slot is already occupied");
        *guard = Some(state);
    });
}

/// `clear_state` takes `AppState` out of the thread-local slot and drops it outside `RefMut`.
pub(crate) fn clear_state() {
    let old = STATE.with(|slot| slot.borrow_mut().take());
    drop(old);
}

pub(crate) fn with_state<R>(f: impl FnOnce(&AppState) -> R) -> Option<R> {
    STATE.with(|slot| slot.borrow().as_ref().map(f))
}

pub(crate) fn with_state_mut<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    STATE.with(|slot| slot.borrow_mut().as_mut().map(f))
}

pub(crate) fn try_with_state<R>(f: impl FnOnce(&AppState) -> R) -> Option<R> {
    STATE.with(|slot| slot.try_borrow().ok()?.as_ref().map(f))
}

pub(crate) fn try_with_state_mut<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    STATE.with(|slot| slot.try_borrow_mut().ok()?.as_mut().map(f))
}

pub(crate) fn active_handles() -> Option<(Id, Id)> {
    try_with_state(|s| s.window_open.then_some((s.view, s.window))).flatten()
}

pub(crate) fn active_menu_handles() -> Option<(Id, Id)> {
    try_with_state(|s| {
        if !s.window_open || s.headless {
            return None;
        }
        let target = s.menu_target.as_ref()?.as_ptr();
        (!target.is_null()).then_some((s.view, target))
    })
    .flatten()
}
