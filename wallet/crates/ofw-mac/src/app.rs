//! This module drives the macOS `NSApplication` main run loop and coordinates window lifecycle.

use ofw_ui::{App, Event, Handled, Size};

use crate::app_delegate::create_app_delegate;
pub use crate::app_effects::{handle_context_menu_command, handle_menu_bar_command};
pub use crate::app_host::catch_app_panic;
pub(crate) use crate::app_state::{
    active_handles, active_menu_handles, assert_main_thread, clear_state, has_state, is_headless,
    ns_app_is_active, try_with_state, try_with_state_mut, with_state, with_state_mut, AppState,
    NativeHandles,
};
use crate::cg::PixelFrame;
use crate::effects::track_right_down;
use crate::events::{initial_window_size, viewport_resize};
use crate::objc::{class, sel, send_id_0, send_void_0, AutoreleasePool, Id, OwnedObj, NIL, YES};
use crate::objc_msg::{send_bool_1_isize, send_void_1_bool, send_void_1_id};
use crate::wipe::WipeEventGuard;
use crate::{app_ime, menu_mac, menu_target, view, window};

/// `NSApplicationActivationPolicyRegular` gives an unbundled binary a Dock icon and menu bar.
const ACTIVATION_POLICY_REGULAR: isize = 0;

/// `run` opens a native macOS window running `app` and enters the AppKit main run loop.
pub fn run(app: App, title: &str, min_size: Size, save: impl Fn(f32) + 'static) -> ! {
    assert_main_thread("ofw_mac::run");
    let ns_app = setup_application(app, title, min_size);
    crate::preferences::on_text_scale_changed(save);
    // SAFETY: `ns_app` is the live shared `NSApplication` instance on the main thread.
    unsafe { send_void_0(ns_app, sel(c"run")) };
    std::process::exit(0);
}

fn setup_application(app: App, title: &str, min_size: Size) -> Id {
    let _pool = AutoreleasePool::new();
    let app_delegate = create_app_delegate();
    let menu_target = menu_target::create_menu_target();
    // SAFETY: `NSApplication.sharedApplication` initializes AppKit on the main thread, and
    // `app_delegate` and `menu_target` are live retained objects.
    let ns_app = unsafe {
        let ns_app = send_id_0(class(c"NSApplication"), sel(c"sharedApplication"));
        let _ = send_bool_1_isize(
            ns_app,
            sel(c"setActivationPolicy:"),
            ACTIVATION_POLICY_REGULAR,
        );
        send_void_1_id(ns_app, sel(c"setDelegate:"), app_delegate.as_ptr());
        menu_mac::install_menu_bar(ns_app, title, menu_target.as_ptr());
        ns_app
    };
    let window_ptr = install_window_state(app, title, min_size, app_delegate, menu_target);
    // SAFETY: `window_ptr` is the live `NSWindow` stored in `STATE`, and `ns_app` is `NSApp`.
    unsafe {
        window::order_front(window_ptr);
        activate_app(ns_app);
    }
    sync_app_active();
    ns_app
}

fn install_window_state(
    mut app: App,
    title: &str,
    min_size: Size,
    app_delegate: OwnedObj,
    menu_target: OwnedObj,
) -> Id {
    app.set_title(title);
    let size = initial_window_size(app.size(), min_size);
    let (owned_view, win_delegate, owned_window) = alloc_window_parts(title, size, min_size);
    let (view_ptr, window_ptr) = (owned_view.as_ptr(), owned_window.as_ptr());
    let (logical, factor) = read_viewport(view_ptr, window_ptr);
    app.resize(logical, factor);
    let owned = vec![owned_window, owned_view, win_delegate];
    let handles = NativeHandles {
        view: view_ptr,
        window: window_ptr,
        app_delegate: Some(app_delegate),
        menu_target: Some(menu_target),
        owned,
    };
    store_app_state(app, handles, false);
    window_ptr
}

fn alloc_window_parts(title: &str, size: Size, min_size: Size) -> (OwnedObj, OwnedObj, OwnedObj) {
    let owned_view = view::create_view(size);
    let win_delegate = window::create_window_delegate();
    // SAFETY: `owned_view` is a live `OFWView` and `win_delegate` is a live `OFWWindowDelegate`.
    let owned_window = unsafe {
        window::create_window(
            title,
            size,
            min_size,
            owned_view.as_ptr(),
            win_delegate.as_ptr(),
        )
    };
    (owned_view, win_delegate, owned_window)
}

// `handles.view` and `handles.window` borrow live objects owned inside `handles.owned`.
fn store_app_state(mut app: App, handles: NativeHandles, headless: bool) {
    let _ = crate::a11y::enable_protected_content();
    let theme = *app.theme();
    let reading = theme.with_text_size_action(ofw_ui::TextSizeAction::Restore(theme.text_scale));
    if reading != theme {
        app.set_theme(reading);
    }
    let state = AppState::new(app, handles, headless);
    let installing = crate::app_state::install_state(state);
    crate::workspace::observe_motion();
    crate::a11y::sync_live_state();
    std::mem::forget(installing);
}

pub(crate) fn install_headless_state(app: App, owned_view: OwnedObj, follow_motion: bool) {
    let handles = NativeHandles {
        view: owned_view.as_ptr(),
        window: NIL,
        app_delegate: follow_motion.then(create_app_delegate),
        menu_target: None,
        owned: vec![owned_view],
    };
    store_app_state(app, handles, true);
}

fn read_viewport(view_ptr: Id, window_ptr: Id) -> (Size, f32) {
    // SAFETY: `view_ptr` and `window_ptr` are live AppKit objects by caller invariant.
    let (bounds, scale) = unsafe {
        (
            view::view_bounds(view_ptr),
            window::backing_scale_factor(window_ptr),
        )
    };
    viewport_resize(bounds.size.width, bounds.size.height, scale)
}

/// # Safety
///
/// `ns_app` must be the live shared `NSApplication` instance.
pub(crate) unsafe fn activate_app(ns_app: Id) {
    // SAFETY: `ns_app` is `NSApp` by caller contract and accepts `activateIgnoringOtherApps:`.
    unsafe { send_void_1_bool(ns_app, sel(c"activateIgnoringOtherApps:"), YES) };
}

/// `dispatch_event` delivers `ev` to `App`, wiping sensitive text buffers even if closed.
pub fn dispatch_event(mut ev: Event) -> Handled {
    let guard = WipeEventGuard(&mut ev);
    dispatch_event_mut(guard.0)
}

/// `dispatch_event_mut` delivers `ev` in place to `App`, catches transient locks, applies effects
/// and wipes the text of `ev` on every path, with no `AppState` or a closed window included.
pub fn dispatch_event_mut(ev: &mut Event) -> Handled {
    let guard = WipeEventGuard(ev);
    let step = with_state_mut(|state| {
        if !state.window_open {
            return None;
        }
        track_right_down(&mut state.right_down, guard.0);
        let before = state.app.a11y_snapshot();
        let (handled, effects) = state.app.handle_event_mut(guard.0);
        Some(state.finish_step(&before, handled, effects))
    })
    .flatten();
    crate::app_host::finish_host_step(step)
}

/// `sync_viewport` updates `App` with the current logical view size and display scale factor.
pub fn sync_viewport() {
    let Some((view_ptr, window_ptr)) = active_handles() else {
        return;
    };
    let (size, factor) = read_viewport(view_ptr, window_ptr);
    let step = with_state_mut(|state| {
        if state.app.size() == size && state.app.scale() == factor {
            return None;
        }
        let before = state.app.a11y_snapshot();
        state.app.resize(size, factor);
        Some(state.finish_step(&before, Handled::No, Vec::new()))
    })
    .flatten();
    if step.is_some() {
        let _ = crate::app_host::finish_host_step(step);
        if !is_headless() {
            // SAFETY: `view_ptr` is the live `OFWView` owned by `STATE`.
            unsafe { view::request_redraw(view_ptr) };
        }
    }
}

/// `render_frame` paints the current widget tree into a detached [`PixelFrame`].
pub fn render_frame() -> Option<PixelFrame> {
    let frame = with_state_mut(|state| PixelFrame::from_canvas(state.app.render()));
    crate::a11y::sync_live_state();
    frame
}

/// `reapply_cursor` restores the active widget cursor shape when AppKit resets cursor rects.
pub fn reapply_cursor() {
    if is_headless() {
        return;
    }
    if let Some(cursor) = with_state(|state| state.cursor) {
        view::apply_cursor(cursor);
    }
}

/// `set_window_key` updates key-window status, aborts buffered input on blur and reconciles
/// Carbon secure event input.
pub fn set_window_key(key: bool) {
    with_state_mut(|s| {
        if !key {
            // Held secure keys stay tracked, and the new focus generation keeps their auto-repeat
            // dropped after refocus.
            s.pressed_secure_keys.invalidate_held_keys();
            s.right_down = None;
            s.ime.abort_on_blur();
        }
        s.secure_input.set_window_key(key);
    });
    crate::app_host::reconcile_secure_input();
}

/// `set_app_active` updates app-active status, aborts buffered input on deactivation and
/// reconciles Carbon secure event input.
pub fn set_app_active(active: bool) {
    with_state_mut(|s| {
        if !active {
            // Held secure keys stay tracked, and the new focus generation keeps their auto-repeat
            // dropped after refocus.
            s.pressed_secure_keys.invalidate_held_keys();
            s.right_down = None;
            s.ime.abort_on_blur();
        }
        s.secure_input.set_app_active(active);
    });
    crate::app_host::reconcile_secure_input();
}

/// `window_did_become_key` runs the path the window delegate runs when the window becomes key.
pub fn window_did_become_key() {
    set_window_key(true);
    let _ = dispatch_event(Event::FocusWindow(true));
}

/// `window_did_resign_key` runs the path the window delegate runs when the window resigns key:
/// it abandons any composition and tells the widgets the window lost focus.
pub fn window_did_resign_key() {
    set_window_key(false);
    discard_active_composition();
    let _ = dispatch_event(Event::FocusWindow(false));
}

/// `app_did_resign_active` runs the path the app delegate runs when the app deactivates.
pub fn app_did_resign_active() {
    set_app_active(false);
    discard_active_composition();
}

pub(crate) fn sync_app_active() {
    if !is_headless() {
        set_app_active(ns_app_is_active());
    }
}

/// `discard_active_composition` abandons any active IME composition on the live view.
pub fn discard_active_composition() {
    crate::app_host::reconcile_secure_input();
    app_ime::discard_composition();
}

/// `mark_window_closed` stops further event delivery, invalidates IME and secure-key state and
/// disables secure input on close.
pub fn mark_window_closed() {
    crate::workspace::stop_observing();
    with_state_mut(|state| {
        state.window_open = false;
        state.bump_lifecycle();
        state.right_down = None;
        state.menu_opener = None;
        state.pressed_secure_keys.clear();
        state.ime.abort_on_blur();
        let _ = state.ime.take_composition();
        state.secure_input.close_window();
    });
    crate::a11y::teardown_live_state();
    crate::app_host::reconcile_secure_input();
}
