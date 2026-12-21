//! This module owns the main-thread `AppState` slot, thread checks and fallible borrow helpers.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_ui::{A11ySnapshot, App, AppEffect, Cursor, Handled, NodeId, Point};

use crate::app_host::HostStep;
use crate::effects::{is_secure_focus, EffectBatch, WipeEffects};
use crate::objc::{class, sel, send_id_0, Id, OwnedObj, NIL, YES};
use crate::objc_msg::send_bool_0;
use crate::secure::SecureInputState;
use crate::secure_keys::SecureKeyTracker;

static NEXT_HOST_GEN: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(crate) struct HeadlessEffects {
    pub(crate) clipboard_suppressed: usize,
    pub(crate) menu_suppressed: usize,
    pub(crate) announcements_suppressed: usize,
    /// `posted` lists accessibility notifications delivered in headless mode, for tests.
    pub(crate) posted: Vec<&'static str>,
    /// `context_choice` is the event and item id the next context menu chooses in headless mode,
    /// as a user does inside AppKit's menu tracking loop.
    pub(crate) context_choice: Option<(Id, u32)>,
}

impl HeadlessEffects {
    pub(crate) fn total(&self) -> usize {
        self.clipboard_suppressed + self.menu_suppressed + self.announcements_suppressed
    }
}

pub(crate) struct AppState {
    pub(crate) host_gen: u64,
    pub(crate) lifecycle_gen: u64,
    pub(crate) app: App,
    pub(crate) preference_frame_pending: bool,
    pub(crate) save_text_scale: Option<std::rc::Rc<dyn Fn(f32)>>,
    pub(crate) ime: crate::text_input::ImeState,
    pub(crate) secure_input: SecureInputState,
    pub(crate) pressed_secure_keys: SecureKeyTracker,
    pub(crate) disable_retries: u8,
    pub(crate) a11y: crate::a11y::A11yBridge,
    pub(crate) view: Id,
    pub(crate) window: Id,
    app_delegate: Option<OwnedObj>,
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

pub(crate) struct NativeHandles {
    pub(crate) view: Id,
    pub(crate) window: Id,
    pub(crate) app_delegate: Option<OwnedObj>,
    pub(crate) menu_target: Option<OwnedObj>,
    pub(crate) owned: Vec<OwnedObj>,
}

impl AppState {
    pub(crate) fn new(app: App, handles: NativeHandles, headless: bool) -> AppState {
        let mut secure_input = SecureInputState::with_app_active(!headless && ns_app_is_active());
        secure_input.set_secure_focus(is_secure_focus(&app.a11y_snapshot()));
        AppState {
            host_gen: NEXT_HOST_GEN.fetch_add(1, Ordering::Relaxed),
            lifecycle_gen: 1,
            app,
            preference_frame_pending: false,
            save_text_scale: None,
            ime: crate::text_input::ImeState::new(),
            secure_input,
            pressed_secure_keys: SecureKeyTracker::new(),
            disable_retries: 0,
            a11y: crate::a11y::A11yBridge::new(),
            view: handles.view,
            window: handles.window,
            app_delegate: handles.app_delegate,
            menu_target: handles.menu_target,
            cursor: Cursor::Default,
            right_down: None,
            menu_opener: None,
            window_open: true,
            headless,
            headless_effects: HeadlessEffects::default(),
            _owned: handles.owned,
        }
    }

    pub(crate) fn finish_step(
        &mut self,
        before: &A11ySnapshot,
        handled: Handled,
        effects: Vec<AppEffect>,
    ) -> HostStep {
        // A composition cancel below can unwind before the batch exists.
        let mut effects = WipeEffects(effects);
        let mid = self.app.a11y_snapshot();
        let discard = self.sync_focus_state(&mut effects.0);
        let after = self.app.a11y_snapshot();
        let saw_lock = before.locked || mid.locked || after.locked;
        if mid.locked || after.locked {
            self.bump_lifecycle();
        }
        HostStep {
            handled,
            batch: EffectBatch::from_step(before, &mid, &after, std::mem::take(&mut effects.0)),
            discard,
            saw_lock,
        }
    }

    pub(crate) fn bump_lifecycle(&mut self) {
        self.lifecycle_gen = self.lifecycle_gen.wrapping_add(1);
    }

    pub(crate) fn app_delegate_ptr(&self) -> Id {
        self.app_delegate.as_ref().map_or(NIL, OwnedObj::as_ptr)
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

pub(crate) fn ns_app_is_active() -> bool {
    // SAFETY: `NSApplication.sharedApplication` responds to `isActive` on the main thread.
    unsafe {
        let ns_app = send_id_0(class(c"NSApplication"), sel(c"sharedApplication"));
        !ns_app.is_null() && send_bool_0(ns_app, sel(c"isActive")) == YES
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

/// Until the first refresh and bridge sync finish, no host owns the installed state.
pub(crate) struct Installing;

impl Drop for Installing {
    fn drop(&mut self) {
        crate::app::mark_window_closed();
        clear_state();
    }
}

pub(crate) fn install_state(state: AppState) -> Installing {
    STATE.with(|slot| {
        let mut guard = slot.borrow_mut();
        assert!(guard.is_none(), "AppState slot is already occupied");
        *guard = Some(state);
    });
    Installing
}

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
        if !s.window_open || s.headless || s.app.is_locked() {
            return None;
        }
        let target = s.menu_target.as_ref()?.as_ptr();
        (!target.is_null()).then_some((s.view, target))
    })
    .flatten()
}
