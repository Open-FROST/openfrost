//! This module drives the macOS `NSApplication` main run loop and coordinates window lifecycle.

use ofw_ui::{App, Event, Handled, Size};

use crate::app_delegate::create_app_delegate;
pub use crate::app_host::{
    catch_app_panic, deliver_to_node, handle_context_menu_command, handle_menu_bar_command,
};
pub(crate) use crate::app_state::{
    active_handles, active_menu_handles, assert_main_thread, clear_state, has_state, is_headless,
    try_with_state, try_with_state_mut, with_state, with_state_mut, AppState,
};
use crate::cg::PixelFrame;
use crate::effects::{track_right_down, EffectBatch};
use crate::events::{initial_window_size, viewport_resize};
use crate::objc::{class, sel, send_id_0, send_void_0, AutoreleasePool, Id, OwnedObj, NIL, YES};
use crate::objc_msg::{send_bool_1_isize, send_void_1_bool, send_void_1_id};
use crate::{app_ime, menu_mac, view, window};

/// `NSApplicationActivationPolicyRegular` gives an unbundled binary a Dock icon and menu bar.
const ACTIVATION_POLICY_REGULAR: isize = 0;

/// `run` opens a native macOS window running `app` and enters the AppKit main run loop.
pub fn run(app: App, title: &str, min_size: Size) -> ! {
    assert_main_thread("ofw_mac::run");
    let ns_app = setup_application(app, title, min_size);
    // SAFETY: `ns_app` is the live shared `NSApplication` instance on the main thread.
    unsafe { send_void_0(ns_app, sel(c"run")) };
    std::process::exit(0);
}

fn setup_application(app: App, title: &str, min_size: Size) -> Id {
    let _pool = AutoreleasePool::new();
    let app_delegate = create_app_delegate();
    let menu_target = menu_mac::create_menu_target();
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
    let owned = vec![owned_window, owned_view, win_delegate, app_delegate];
    store_app_state(app, view_ptr, window_ptr, Some(menu_target), owned, false);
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

/// Invariant: `view` and `window` borrow the live objects kept inside `owned`.
fn store_app_state(
    app: App,
    view: Id,
    window: Id,
    menu_target: Option<OwnedObj>,
    owned: Vec<OwnedObj>,
    headless: bool,
) {
    let _ = crate::a11y::enable_protected_content();
    let state = AppState::new(app, view, window, menu_target, owned, headless);
    crate::app_state::install_state(state);
    crate::a11y::sync_live_state();
}

pub(crate) fn install_headless_state(app: App, owned_view: OwnedObj) {
    let view = owned_view.as_ptr();
    store_app_state(app, view, NIL, None, vec![owned_view], true);
}

/// Invariant: `view_ptr` is a live `OFWView` and `window_ptr` is its live `NSWindow`.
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

/// `dispatch_event` delivers `ev` to `App`, applies effects and reports whether it was handled.
pub fn dispatch_event(ev: Event) -> Handled {
    let step = with_state_mut(|state| {
        if !state.window_open {
            return None;
        }
        track_right_down(&mut state.right_down, &ev);
        let before = state.app.a11y_snapshot();
        let (handled, mut effects) = state.app.handle_event(ev);
        let discard = state.sync_focus_state(&mut effects);
        let after = state.app.a11y_snapshot();
        let batch = EffectBatch::from_snapshots(&before, &after, effects);
        Some((handled, batch, discard))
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
        let mut effects = Vec::new();
        let disc = state.sync_focus_state(&mut effects);
        let after = state.app.a11y_snapshot();
        Some((EffectBatch::from_snapshots(&before, &after, effects), disc))
    })
    .flatten();
    if let Some((batch, discard)) = step {
        let _ = crate::app_host::finish_host_step(Some((Handled::No, batch, discard)));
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

/// `set_window_key` updates key-window status and reconciles Carbon secure event input.
pub fn set_window_key(key: bool) {
    with_state_mut(|s| {
        if !key {
            s.right_down = None;
        }
        s.secure_input.set_window_key(key);
    });
    crate::app_host::reconcile_secure_input();
}

/// `set_app_active` updates app-active status and reconciles Carbon secure event input.
pub fn set_app_active(active: bool) {
    with_state_mut(|s| s.secure_input.set_app_active(active));
    crate::app_host::reconcile_secure_input();
}

/// `discard_active_composition` abandons any active IME composition on the live view.
pub fn discard_active_composition() {
    crate::app_host::reconcile_secure_input();
    app_ime::discard_composition();
}

/// `mark_window_closed` stops further event delivery and disables secure input on close.
pub fn mark_window_closed() {
    with_state_mut(|state| {
        state.window_open = false;
        state.right_down = None;
        state.secure_input.close_window();
    });
    crate::a11y::teardown_live_state();
    crate::app_host::reconcile_secure_input();
}
