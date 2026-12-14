//! Regression tests proving that auto-repeat of a key held down in a secure field repeats only in
//! that field while focus never moved, and never types into a field that gains focus later, also
//! after panic recovery, that a key held down outside a secure field never repeats or releases into
//! one, and that a press refused for unconfirmed secure input releases nothing.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_char;
    use std::mem::transmute;

    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{sel, Bool, Id, Point2, Sel, NIL, NO, YES};
    use super::common::a11y_sem_text::{msg_set_id, ns_str};
    use super::common::probe::{Act, On, Probe, ProbeHandle};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_ui::{App, Column, Event, Key, NodeId, Role, Theme};

    const NS_EVENT_TYPE_KEY_DOWN: u64 = 10;
    const NS_EVENT_TYPE_KEY_UP: u64 = 11;

    /// `KeyCap` names one physical key and the characters AppKit reports for it.
    #[derive(Clone, Copy)]
    struct KeyCap {
        code: u16,
        chars: &'static str,
    }

    /// `KEY_A` is `kVK_ANSI_A`, the physical key that types `a`.
    const KEY_A: KeyCap = KeyCap {
        code: 0,
        chars: "a",
    };
    /// `KEY_DELETE` is `kVK_Delete`, the Backspace key on Mac keyboards.
    const KEY_DELETE: KeyCap = KeyCap {
        code: 51,
        chars: "\u{7f}",
    };

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn objc_msgSend();
    }

    type KeyEventFn =
        extern "C" fn(Id, Sel, u64, Point2, u64, f64, isize, Id, Id, Id, Bool, u16) -> Id;

    /// `key_event` builds an autoreleased `NSEvent` for `cap` without a window.
    fn key_event(cap: KeyCap, event_type: u64, repeat: bool) -> Id {
        let chars = ns_str(cap.chars);
        // SAFETY: `NSEvent` answers this class method with an autoreleased key event, and the
        // cast matches its `NSEventType`, `NSPoint`, flags, time, window, context, two strings,
        // `BOOL` and `unsigned short` parameters.
        unsafe {
            let make: KeyEventFn = transmute(objc_msgSend as *const ());
            make(
                objc_getClass(c"NSEvent".as_ptr()),
                sel(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"),
                event_type,
                Point2 { x: 0.0, y: 0.0 },
                0,
                0.0,
                0,
                NIL,
                chars,
                chars,
                if repeat { YES } else { NO },
                cap.code,
            )
        }
    }

    fn press(host: &HeadlessA11y, cap: KeyCap, repeat: bool) {
        let ev = key_event(cap, NS_EVENT_TYPE_KEY_DOWN, repeat);
        msg_set_id(host.view(), c"keyDown:", ev);
    }

    fn release(host: &HeadlessA11y, cap: KeyCap) {
        let ev = key_event(cap, NS_EVENT_TYPE_KEY_UP, false);
        msg_set_id(host.view(), c"keyUp:", ev);
    }

    fn focus(host: &mut HeadlessA11y, id: NodeId) {
        assert!(host.with_app(|app| app.set_focus(Some(id)).0));
    }

    fn key_events(probe: &ProbeHandle, want: Key, pressed: bool) -> usize {
        let events = probe.events.borrow();
        let hit = |ev: &&Event| matches!(ev, Event::Key { key, down, .. } if (*key, *down) == (want, pressed));
        events.iter().filter(hit).count()
    }

    fn presses_of(probe: &ProbeHandle, want: Key) -> usize {
        key_events(probe, want, true)
    }

    /// `secure_and_plain` mounts a secure field and a plain field and focuses the secure one.
    fn secure_and_plain() -> (HeadlessA11y, ProbeHandle, ProbeHandle) {
        let (secure_widget, secure) = Probe::new(Role::SecureTextField, "");
        let (plain_widget, plain) = Probe::new(Role::TextField, "");
        let root = Column::new().push(secure_widget).push(plain_widget);
        let mut host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        focus(&mut host, secure.id);
        (host, secure, plain)
    }

    fn held_secure_key_repeat_never_reaches_the_next_focus() {
        let (mut host, _secure, plain) = secure_and_plain();
        press(&host, KEY_A, false);
        focus(&mut host, plain.id);
        press(&host, KEY_A, true);
        press(&host, KEY_A, true);
        assert!(plain.events.borrow().is_empty() && plain.text.borrow().is_empty());
        release(&host, KEY_A);
        assert!(plain.events.borrow().is_empty());
        press(&host, KEY_A, false);
        let typed = presses_of(&plain, Key::Char('a'));
        assert_eq!(
            typed, 1,
            "a fresh press after the release must type normally"
        );
    }

    fn held_secure_key_repeat_stays_dropped_across_a_blur() {
        let (mut host, _secure, plain) = secure_and_plain();
        press(&host, KEY_A, false);
        host.set_active(false);
        focus(&mut host, plain.id);
        press(&host, KEY_A, true);
        assert!(plain.events.borrow().is_empty() && plain.text.borrow().is_empty());
    }

    fn held_backspace_repeats_in_its_own_secure_field() {
        let (host, secure, _plain) = secure_and_plain();
        press(&host, KEY_DELETE, false);
        press(&host, KEY_DELETE, true);
        press(&host, KEY_DELETE, true);
        assert_eq!(presses_of(&secure, Key::Backspace), 3);
        release(&host, KEY_DELETE);
        assert_eq!(key_events(&secure, Key::Backspace, false), 1);
    }

    fn repeat_after_focus_leaves_and_returns_stays_dropped() {
        let (mut host, secure, plain) = secure_and_plain();
        press(&host, KEY_DELETE, false);
        focus(&mut host, plain.id);
        focus(&mut host, secure.id);
        press(&host, KEY_DELETE, true);
        assert_eq!(presses_of(&secure, Key::Backspace), 1);
        assert!(plain.events.borrow().is_empty());
        release(&host, KEY_DELETE);
        assert_eq!(
            key_events(&secure, Key::Backspace, false),
            0,
            "a stale release must drop"
        );
    }

    fn repeat_after_blur_and_refocus_stays_dropped() {
        let (mut host, secure, _plain) = secure_and_plain();
        press(&host, KEY_DELETE, false);
        host.set_active(false);
        host.set_active(true);
        press(&host, KEY_DELETE, true);
        assert_eq!(presses_of(&secure, Key::Backspace), 1);
        release(&host, KEY_DELETE);
        assert_eq!(
            key_events(&secure, Key::Backspace, false),
            0,
            "a stale release must drop"
        );
    }

    fn plain_held_key_repeat_never_reaches_a_secure_field() {
        let (mut host, secure, plain) = secure_and_plain();
        focus(&mut host, plain.id);
        press(&host, KEY_DELETE, false);
        focus(&mut host, secure.id);
        press(&host, KEY_DELETE, true);
        press(&host, KEY_DELETE, true);
        assert_eq!(presses_of(&secure, Key::Backspace), 0);
        release(&host, KEY_DELETE);
        assert_eq!(
            key_events(&secure, Key::Backspace, false),
            0,
            "a dropped repeat must not be recorded as a secure press"
        );
    }

    fn plain_held_key_release_never_reaches_a_secure_field() {
        let (mut host, secure, plain) = secure_and_plain();
        focus(&mut host, plain.id);
        press(&host, KEY_DELETE, false);
        focus(&mut host, secure.id);
        release(&host, KEY_DELETE);
        assert_eq!(key_events(&secure, Key::Backspace, false), 0);
        press(&host, KEY_DELETE, false);
        assert_eq!(
            presses_of(&secure, Key::Backspace),
            1,
            "a fresh press in the secure field must type normally"
        );
    }

    fn held_secure_key_stays_dropped_after_panic_recovery() {
        let (mut host, secure, plain) = secure_and_plain();
        secure.on(On::KeyDown, Act::Panic);
        press(&host, KEY_DELETE, false);
        focus(&mut host, plain.id);
        press(&host, KEY_DELETE, true);
        release(&host, KEY_DELETE);
        assert!(
            plain.events.borrow().is_empty(),
            "recovery must keep the held key tracked"
        );
    }

    fn unprotected_secure_typing_releases_nothing() {
        let (host, secure, _plain) = secure_and_plain();
        // The headless window is not key, so Carbon secure input stays off and typing stops.
        press(&host, KEY_A, false);
        release(&host, KEY_A);
        assert_eq!(presses_of(&secure, Key::Char('a')), 0);
        assert_eq!(
            key_events(&secure, Key::Char('a'), false),
            0,
            "the release of a refused press must drop"
        );
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "held_secure_key_stays_dropped_after_panic_recovery",
            held_secure_key_stays_dropped_after_panic_recovery,
        ),
        (
            "unprotected_secure_typing_releases_nothing",
            unprotected_secure_typing_releases_nothing,
        ),
        (
            "plain_held_key_repeat_never_reaches_a_secure_field",
            plain_held_key_repeat_never_reaches_a_secure_field,
        ),
        (
            "plain_held_key_release_never_reaches_a_secure_field",
            plain_held_key_release_never_reaches_a_secure_field,
        ),
        (
            "held_secure_key_repeat_never_reaches_the_next_focus",
            held_secure_key_repeat_never_reaches_the_next_focus,
        ),
        (
            "held_secure_key_repeat_stays_dropped_across_a_blur",
            held_secure_key_repeat_stays_dropped_across_a_blur,
        ),
        (
            "held_backspace_repeats_in_its_own_secure_field",
            held_backspace_repeats_in_its_own_secure_field,
        ),
        (
            "repeat_after_focus_leaves_and_returns_stays_dropped",
            repeat_after_focus_leaves_and_returns_stays_dropped,
        ),
        (
            "repeat_after_blur_and_refocus_stays_dropped",
            repeat_after_blur_and_refocus_stays_dropped,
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
