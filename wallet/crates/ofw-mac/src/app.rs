//! This module drives the macOS `NSApplication` main run loop and owns the live `App` state.

use std::cell::RefCell;

use ofw_ui::{App, AppEffect, Cursor, Event, Point, Size};

use crate::app_delegate::create_app_delegate;
use crate::cg::PixelFrame;
use crate::effects::{is_secure_focus, run_effects, track_right_down, EffectHost};
use crate::events::{drain_a11y_destroyed, initial_window_size, viewport_resize};
use crate::menu::{menu_command_event, MacMenuItem, CMD_PASTE};
use crate::objc::{class, sel, send_id_0, send_void_0, AutoreleasePool, Id, OwnedObj, YES};
use crate::objc_msg::{send_bool_0, send_bool_1_isize, send_void_1_bool, send_void_1_id};
use crate::text_input::ImeState;
use crate::{clipboard, menu_mac, view, window};

/// `NSApplicationActivationPolicyRegular` gives an unbundled binary a Dock icon and menu bar.
const ACTIVATION_POLICY_REGULAR: isize = 0;

pub(crate) struct AppState {
    pub(crate) app: App,
    pub(crate) ime: ImeState,
    view: Id,
    window: Id,
    menu_target: Id,
    cursor: Cursor,
    right_down: Option<Point>,
    window_open: bool,
    _owned: [OwnedObj; 5],
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

/// `run` opens a native macOS window running `app` and enters the AppKit main run loop.
pub fn run(app: App, title: &str, min_size: Size) -> ! {
    assert_main_thread();
    let ns_app = setup_application(app, title, min_size);
    // SAFETY: `ns_app` is the live shared `NSApplication` instance on the main thread.
    unsafe { send_void_0(ns_app, sel(c"run")) };
    std::process::exit(0);
}

fn setup_application(app: App, title: &str, min_size: Size) -> Id {
    let _pool = AutoreleasePool::new();
    // SAFETY: `NSApplication.sharedApplication` initializes AppKit on the main thread.
    let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
    // SAFETY: `ns_app` accepts `setActivationPolicy:` with `NSApplicationActivationPolicyRegular`.
    let _ = unsafe {
        send_bool_1_isize(
            ns_app,
            sel(c"setActivationPolicy:"),
            ACTIVATION_POLICY_REGULAR,
        )
    };
    let app_delegate = create_app_delegate();
    let menu_target = menu_mac::create_menu_target();
    // SAFETY: `ns_app` accepts `setDelegate:` with an `OFWAppDelegate` instance.
    unsafe { send_void_1_id(ns_app, sel(c"setDelegate:"), app_delegate.as_ptr()) };
    menu_mac::install_menu_bar(ns_app, title, menu_target.as_ptr());

    let window_ptr = install_window_state(app, title, min_size, app_delegate, menu_target);
    window::order_front(window_ptr);
    activate_app(ns_app);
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
    let owned_view = view::create_view(size);
    let win_delegate = window::create_window_delegate();
    let owned_window = window::create_window(
        title,
        size,
        min_size,
        owned_view.as_ptr(),
        win_delegate.as_ptr(),
    );
    let (view_ptr, window_ptr) = (owned_view.as_ptr(), owned_window.as_ptr());
    sync_initial_viewport(&mut app, view_ptr, window_ptr);
    let owned = [
        owned_window,
        owned_view,
        win_delegate,
        app_delegate,
        menu_target,
    ];
    store_app_state(app, view_ptr, window_ptr, owned);
    window_ptr
}

fn store_app_state(app: App, view: Id, window: Id, owned: [OwnedObj; 5]) {
    let menu_target = owned[4].as_ptr();
    STATE.with(|slot| {
        *slot.borrow_mut() = Some(AppState {
            app,
            ime: ImeState::new(),
            view,
            window,
            menu_target,
            cursor: Cursor::Default,
            right_down: None,
            window_open: true,
            _owned: owned,
        });
    });
}

fn sync_initial_viewport(app: &mut App, view_ptr: Id, window_ptr: Id) {
    let bounds = view::view_bounds(view_ptr);
    let scale = window::backing_scale_factor(window_ptr);
    let (logical, factor) = viewport_resize(bounds.size.width, bounds.size.height, scale);
    app.resize(logical, factor);
}

fn assert_main_thread() {
    // SAFETY: `NSThread` responds to `isMainThread` on any thread.
    let is_main = unsafe { send_bool_0(class(c"NSThread"), sel(c"isMainThread")) };
    assert!(
        is_main == YES,
        "ofw_mac::run must execute on the main thread"
    );
}

pub(crate) fn activate_app(ns_app: Id) {
    // SAFETY: `ns_app` is the shared `NSApplication` instance accepting `activateIgnoringOtherApps:`.
    unsafe { send_void_1_bool(ns_app, sel(c"activateIgnoringOtherApps:"), YES) };
}

/// `dispatch_event` delivers `ev` to `App` and applies every resulting platform effect.
pub fn dispatch_event(ev: Event) {
    let effects = with_state_mut(|state| {
        if !state.window_open {
            return None;
        }
        track_right_down(&mut state.right_down, &ev);
        Some(state.app.handle(ev))
    })
    .flatten();
    if let Some(effects) = effects {
        apply_effects(effects);
    }
}

/// `handle_menu_bar_command` translates a menu bar item tag into a toolkit event.
pub fn handle_menu_bar_command(id: u32) {
    let clip = if id == CMD_PASTE {
        clipboard::read_text()
    } else {
        None
    };
    if let Some(ev) = menu_command_event(id, clip) {
        dispatch_event(ev);
    }
}

/// `handle_context_menu_command` delivers a context menu item id as [`Event::MenuCommand`].
pub fn handle_context_menu_command(id: u32) {
    dispatch_event(Event::MenuCommand(id));
}

struct MacEffectHost;

impl EffectHost for MacEffectHost {
    fn is_secure_focus(&self) -> bool {
        with_state(|s| is_secure_focus(&s.app.a11y_snapshot())).unwrap_or(true)
    }

    fn set_cursor(&mut self, cursor: Cursor) {
        with_state_mut(|s| s.cursor = cursor);
        view::apply_cursor(cursor);
    }

    fn write_clipboard(&mut self, text: &str) {
        clipboard::write_text(text);
    }

    fn popup_context_menu(&mut self, items: &[MacMenuItem], at: Point) -> bool {
        let Some((view_ptr, target_ptr)) = active_menu_handles() else {
            return false;
        };
        menu_mac::popup_context_menu(items, at, view_ptr, target_ptr)
    }

    fn take_right_down_point(&mut self) -> Option<Point> {
        with_state_mut(|s| s.right_down.take()).flatten()
    }

    fn dispatch_event(&mut self, ev: Event) {
        dispatch_event(ev);
    }

    fn request_redraw(&mut self) {
        if let Some((view_ptr, _)) = active_handles() {
            view::request_redraw(view_ptr);
        }
    }
}

/// `apply_effects` executes platform effects with no `STATE` borrow held to keep callbacks re-entrant.
pub fn apply_effects(effects: Vec<AppEffect>) {
    run_effects(&mut MacEffectHost, effects);
}

/// `sync_viewport` updates `App` with the current logical view size and display scale factor.
pub fn sync_viewport() {
    let Some((view_ptr, window_ptr)) = active_handles() else {
        return;
    };
    let bounds = view::view_bounds(view_ptr);
    let scale = window::backing_scale_factor(window_ptr);
    let (size, factor) = viewport_resize(bounds.size.width, bounds.size.height, scale);
    let changed = with_state_mut(|state| {
        if state.app.size() == size && state.app.scale() == factor {
            return false;
        }
        state.app.resize(size, factor);
        true
    })
    .unwrap_or(false);
    if changed {
        view::request_redraw(view_ptr);
    }
}

/// `render_frame` paints the current widget tree into a detached [`PixelFrame`].
pub fn render_frame() -> Option<PixelFrame> {
    with_state_mut(|state| {
        let frame = PixelFrame::from_canvas(state.app.render());
        let _ = drain_a11y_destroyed(&mut state.app);
        frame
    })
}

/// `reapply_cursor` restores the active widget cursor shape when AppKit resets cursor rects.
pub fn reapply_cursor() {
    if let Some(cursor) = with_state(|state| state.cursor) {
        view::apply_cursor(cursor);
    }
}

/// `with_state` borrows the main-thread [`AppState`] immutably for one short callback step.
pub(crate) fn with_state<R>(f: impl FnOnce(&AppState) -> R) -> Option<R> {
    STATE.with(|slot| slot.borrow().as_ref().map(f))
}

/// `with_state_mut` borrows the main-thread [`AppState`] mutably for one short callback step.
pub(crate) fn with_state_mut<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    STATE.with(|slot| slot.borrow_mut().as_mut().map(f))
}

/// `mark_window_closed` stops further event delivery after the native window closes.
pub fn mark_window_closed() {
    with_state_mut(|state| state.window_open = false);
}

pub(crate) fn active_handles() -> Option<(Id, Id)> {
    with_state(|s| s.window_open.then_some((s.view, s.window))).flatten()
}

fn active_menu_handles() -> Option<(Id, Id)> {
    with_state(|s| s.window_open.then_some((s.view, s.menu_target))).flatten()
}
