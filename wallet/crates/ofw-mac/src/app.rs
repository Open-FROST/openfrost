//! This module drives the macOS `NSApplication` main run loop and owns the live `App` state.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::OnceLock;

use ofw_ui::{App, AppEffect, Cursor, Event, Size};

use crate::cg::PixelFrame;
use crate::events::{drain_a11y_destroyed, initial_window_size, viewport_resize};
use crate::menu::{menu_command_event, CMD_PASTE};
use crate::objc::{
    add_method, catch_panic, class, objc_allocateClassPair, objc_registerClassPair, sel, send_id_0,
    send_void_0, AutoreleasePool, Bool, Class, Id, OwnedObj, Sel, ENC_BOOL_1, YES,
};
use crate::objc_msg::{send_bool_0, send_bool_1_isize, send_void_1_bool, send_void_1_id};
use crate::text_input::ImeState;
use crate::{clipboard, menu_mac, view, window};

/// `NSApplicationActivationPolicyRegular` gives an unbundled binary a Dock icon and menu bar.
const ACTIVATION_POLICY_REGULAR: isize = 0;

static APP_DELEGATE_CLASS: OnceLock<usize> = OnceLock::new();

pub(crate) struct AppState {
    pub(crate) app: App,
    pub(crate) ime: ImeState,
    view: Id,
    window: Id,
    menu_target: Id,
    cursor: Cursor,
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

fn activate_app(ns_app: Id) {
    // SAFETY: `ns_app` is the shared `NSApplication` instance accepting `activateIgnoringOtherApps:`.
    unsafe { send_void_1_bool(ns_app, sel(c"activateIgnoringOtherApps:"), YES) };
}

/// `dispatch_event` delivers `ev` to `App` and applies every resulting platform effect.
pub fn dispatch_event(ev: Event) {
    let effects = with_state_mut(|state| state.window_open.then(|| state.app.handle(ev))).flatten();
    if let Some(effects) = effects {
        apply_effects(effects);
    }
}

/// `handle_menu_command` translates a menu item tag into a toolkit event and dispatches the event.
pub fn handle_menu_command(id: u32) {
    let clip = if id == CMD_PASTE {
        clipboard::read_text()
    } else {
        None
    };
    if let Some(ev) = menu_command_event(id, clip) {
        dispatch_event(ev);
    }
}

/// `apply_effects` executes platform effects with no `STATE` borrow held to keep callbacks re-entrant.
pub fn apply_effects(effects: Vec<AppEffect>) {
    let mut needs_redraw = false;
    for effect in effects {
        match effect {
            AppEffect::Redraw => needs_redraw = true,
            AppEffect::SetCursor(cursor) => {
                with_state_mut(|state| state.cursor = cursor);
                view::apply_cursor(cursor);
            }
            AppEffect::Clipboard(text) => clipboard::write_text(&text),
            AppEffect::ShowMenu(spec, at) => {
                if let Some((view_ptr, target_ptr)) = active_menu_handles() {
                    menu_mac::popup_context_menu(&spec, at, view_ptr, target_ptr);
                }
            }
            AppEffect::Announce(_) => {}
        }
    }
    if needs_redraw {
        if let Some((view_ptr, _)) = active_handles() {
            view::request_redraw(view_ptr);
        }
    }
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

fn active_handles() -> Option<(Id, Id)> {
    with_state(|s| s.window_open.then_some((s.view, s.window))).flatten()
}

fn active_menu_handles() -> Option<(Id, Id)> {
    with_state(|s| s.window_open.then_some((s.view, s.menu_target))).flatten()
}

fn create_app_delegate() -> OwnedObj {
    // SAFETY: `OFWAppDelegate` subclasses `NSObject` and responds to `alloc` and `init`.
    unsafe {
        let alloc = send_id_0(app_delegate_class(), sel(c"alloc"));
        OwnedObj::from_retained(send_id_0(alloc, sel(c"init")))
    }
}

fn app_delegate_class() -> Class {
    let raw = *APP_DELEGATE_CLASS.get_or_init(|| {
        // SAFETY: `NSObject` is a valid superclass and `OFWAppDelegate` registers once.
        let cls =
            unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWAppDelegate".as_ptr(), 0) };
        assert!(!cls.is_null(), "OFWAppDelegate class pair allocates");
        // SAFETY: `cls` is un-registered and each IMP matches its ObjC type encoding.
        unsafe {
            assert!(add_method(
                cls,
                c"applicationDidFinishLaunching:",
                on_did_finish_launching as *const c_void,
                c"v@:@",
            ));
            assert!(add_method(
                cls,
                c"applicationShouldTerminateAfterLastWindowClosed:",
                on_should_terminate_after_last_window_closed as *const c_void,
                ENC_BOOL_1,
            ));
            objc_registerClassPair(cls);
        }
        cls as usize
    });
    raw as Class
}

extern "C" fn on_did_finish_launching(_this: Id, _cmd: Sel, _notif: Id) {
    catch_panic((), || {
        // SAFETY: `NSApplication.sharedApplication` returns the live main application.
        let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
        if let Some((_, win)) = active_handles() {
            window::order_front(win);
        }
        activate_app(ns_app);
    });
}

extern "C" fn on_should_terminate_after_last_window_closed(
    _this: Id,
    _cmd: Sel,
    _sender: Id,
) -> Bool {
    YES
}
