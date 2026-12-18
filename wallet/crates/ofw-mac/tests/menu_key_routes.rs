//! Regression tests proving that every menu item the app builds passes a key equivalent through
//! the one key-admission call: a standard AppKit action and a context menu item each track their
//! press, so its letter held after Command lifts never types into the next focus, and a standard
//! action still reaches AppKit when its press is admitted or the choice is a mouse click.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_char;
    use std::mem::transmute;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{msg_id, sel, Bool, Id, Sel, NIL, YES};
    use super::common::ns_keys::{
        focus, key_down_event, mouse_event, press, release, secure_and_plain, KeyCap, COMMAND_X,
        KEY_A, KEY_X,
    };
    use super::common::probe::{Act, On, ProbeHandle, MENU_ITEM};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::menu::MenuAction::Standard;
    use ofw_mac::menu::StandardAction::Zoom;
    use ofw_ui::{Event, Key};

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
        fn class_addMethod(cls: Id, name: Sel, imp: *const (), types: *const c_char) -> Bool;
        fn objc_registerClassPair(cls: Id);
        fn objc_msgSend();
    }

    static ZOOMS: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn on_zoom(_this: Id, _cmd: Sel, _sender: Id) {
        ZOOMS.fetch_add(1, Ordering::SeqCst);
    }

    fn set_app_delegate(delegate: Id) {
        let ns_app = msg_id(
            // SAFETY: `NSApplication` is a registered class.
            unsafe { objc_getClass(c"NSApplication".as_ptr()) },
            c"sharedApplication",
        );
        // SAFETY: `NSApp` answers `setDelegate:` with no result.
        unsafe {
            let f: extern "C" fn(Id, Sel, Id) = transmute(objc_msgSend as *const ());
            f(ns_app, sel(c"setDelegate:"), delegate);
        }
    }

    /// `zoom_counter` builds an object that counts the `performZoom:` actions it receives.
    fn zoom_counter() -> Id {
        // SAFETY: `NSObject` is a valid superclass, the class name is unused elsewhere in this
        // process, and `on_zoom` matches `void (id, SEL, id)`.
        unsafe {
            let cls = objc_allocateClassPair(
                objc_getClass(c"NSObject".as_ptr()),
                c"MenuRoutesZoomCounter".as_ptr(),
                0,
            );
            let cls = if cls.is_null() {
                objc_getClass(c"MenuRoutesZoomCounter".as_ptr())
            } else {
                let added = class_addMethod(
                    cls,
                    sel(c"performZoom:"),
                    on_zoom as *const (),
                    c"v@:@".as_ptr(),
                );
                assert_eq!(added, YES, "the new class takes performZoom:");
                objc_registerClassPair(cls);
                cls
            };
            msg_id(msg_id(cls, c"alloc"), c"init")
        }
    }

    /// `zooms_during` counts the `performZoom:` actions that reach `NSApp`'s delegate, the last
    /// stop of a nil-targeted action on a host with no window, while `run` runs.
    fn zooms_during(run: impl FnOnce()) -> usize {
        let delegate = zoom_counter();
        set_app_delegate(delegate);
        let before = ZOOMS.load(Ordering::SeqCst);
        run();
        let zooms = ZOOMS.load(Ordering::SeqCst) - before;
        set_app_delegate(NIL);
        let _ = msg_id(delegate, c"autorelease");
        zooms
    }

    /// `x_never_follows` lifts Command while X stays down, with focus moved to `plain`, and checks
    /// that the repeat and the release of X never reach it.
    fn x_never_follows(host: &HeadlessA11y, plain: &ProbeHandle) {
        press(host, KEY_X, true);
        release(host, KEY_X);
        assert!(plain.events.borrow().is_empty() && plain.text.borrow().is_empty());
    }

    fn standard_action_key_equivalent_is_tracked() {
        let (mut host, _secure, plain) = secure_and_plain();
        // SAFETY: `key_down_event` returns a live autoreleased key `NSEvent`.
        let choose =
            || unsafe { host.choose_menu_item(key_down_event(COMMAND_X, false), Standard(Zoom)) };
        assert_eq!(zooms_during(choose), 1, "the admitted press zooms");
        focus(&mut host, plain.id);
        x_never_follows(&host, &plain);
    }

    fn refused_standard_action_press_never_reaches_appkit() {
        let (mut host, _secure, _plain) = secure_and_plain();
        // SAFETY: `key_down_event` returns a live autoreleased key `NSEvent`.
        let choose =
            || unsafe { host.choose_menu_item(key_down_event(KEY_A, false), Standard(Zoom)) };
        assert_eq!(
            zooms_during(choose),
            0,
            "unconfirmed secure input refuses A"
        );
    }

    fn mouse_choice_of_standard_action_reaches_appkit() {
        let (mut host, _secure, _plain) = secure_and_plain();
        let event = mouse_event();
        assert!(!event.is_null());
        // SAFETY: `event` is a live autoreleased mouse `NSEvent`.
        let choose = || unsafe { host.choose_menu_item(event, Standard(Zoom)) };
        assert_eq!(zooms_during(choose), 1);
    }

    fn context_item_key_equivalent_is_tracked() {
        let (mut host, secure, plain) = secure_and_plain();
        secure.on(On::Menu, Act::Focus(plain.id));
        let event = key_down_event(COMMAND_X, false);
        // SAFETY: `event` is a live autoreleased key `NSEvent`.
        unsafe { host.choose_context_item(event, secure.id, MENU_ITEM) };
        let focused = host.with_app(|app| app.a11y_snapshot().focus);
        assert_eq!(focused, Some(plain.id), "the command runs and moves focus");
        x_never_follows(&host, &plain);
        assert_eq!(
            super::common::ns_keys::presses_of(&secure, Key::Char('x')),
            0
        );
    }

    /// `RETURN` is `kVK_Return`, which chooses the highlighted item of an open menu.
    const RETURN: KeyCap = KeyCap {
        code: 36,
        chars: "\r",
        flags: 0,
    };

    fn keyboard_menu_choice_inside_a_press_stops_its_text() {
        let (mut host, secure, _plain) = secure_and_plain();
        host.set_active(true);
        secure.on(On::KeyDown, Act::OpenMenu);
        let event = key_down_event(RETURN, false);
        // SAFETY: `event` is a live autoreleased key `NSEvent` until this test's pool drains.
        unsafe { host.script_context_choice(event, MENU_ITEM) };
        press(&host, KEY_A, false);
        let commands = secure.events.borrow();
        let ran = commands
            .iter()
            .filter(|ev| matches!(ev, Event::MenuCommand(_)));
        assert_eq!(
            ran.count(),
            1,
            "the menu chosen inside the press runs its command"
        );
        assert_eq!(
            *secure.text.borrow(),
            "",
            "the interrupted press types nothing"
        );
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "standard_action_key_equivalent_is_tracked",
            standard_action_key_equivalent_is_tracked,
        ),
        (
            "refused_standard_action_press_never_reaches_appkit",
            refused_standard_action_press_never_reaches_appkit,
        ),
        (
            "mouse_choice_of_standard_action_reaches_appkit",
            mouse_choice_of_standard_action_reaches_appkit,
        ),
        (
            "context_item_key_equivalent_is_tracked",
            context_item_key_equivalent_is_tracked,
        ),
        (
            "keyboard_menu_choice_inside_a_press_stops_its_text",
            keyboard_menu_choice_inside_a_press_stops_its_text,
        ),
    ];

    pub fn run() {
        run_main_thread_tests(TESTS);
    }
}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}
