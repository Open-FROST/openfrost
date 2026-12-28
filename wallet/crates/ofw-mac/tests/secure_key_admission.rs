//! Regression tests proving that a secure key press is admitted once, at the press, and that its
//! auto-repeats and its release follow that decision: a press that unconfirmed secure input
//! refused stays refused after Carbon confirms, an admitted press ends at a blur, and a menu key
//! equivalent is tracked like a `keyDown:` press while a mouse menu choice tracks nothing.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::ns_keys::{
        assert_typed, focus, key_down_event, key_events, mouse_event, press, presses_of, release,
        secure_and_plain, COMMAND_X, KEY_A, KEY_X,
    };
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::menu::MenuAction::MenuBar;
    use ofw_mac::menu::{CMD_CUT, CMD_SELECT_ALL};
    use ofw_ui::Key;

    fn a_refused_secure_press_stays_refused_after_carbon_confirms() {
        let (mut host, secure, _plain) = secure_and_plain();
        press(&host, KEY_A, false);
        host.set_active(true);
        press(&host, KEY_A, true);
        release(&host, KEY_A);
        assert_typed(&secure, 'a', 0, "");
        assert_eq!(
            key_events(&secure, Key::Char('a'), false),
            0,
            "the release must drop"
        );
        press(&host, KEY_A, false);
        // A fresh press under confirmed secure input types its key and its text.
        assert_typed(&secure, 'a', 1, "a");
    }

    /// `Blur` names what switches away and back: the app and its window, the app alone while its
    /// window stays key, or the window alone while the app stays active.
    #[derive(Clone, Copy, Debug)]
    enum Blur {
        Both,
        App,
        Window,
    }

    fn switch(host: &mut HeadlessA11y, blur: Blur, active: bool) {
        match blur {
            Blur::Both => host.set_active(active),
            Blur::App => host.set_app_active(active),
            Blur::Window => host.set_window_key(active),
        }
    }

    fn an_admitted_secure_press_ends_at_a_blur() {
        for blur in [Blur::Both, Blur::App, Blur::Window] {
            let (mut host, secure, _plain) = secure_and_plain();
            host.set_active(true);
            assert!(host.is_window_key() && host.is_app_active());
            press(&host, KEY_A, false);
            assert_typed(&secure, 'a', 1, "a");
            switch(&mut host, blur, false);
            switch(&mut host, blur, true);
            press(&host, KEY_A, true);
            release(&host, KEY_A);
            assert_typed(&secure, 'a', 1, "a");
            assert_eq!(key_events(&secure, Key::Char('a'), false), 0, "{blur:?}");
        }
    }

    fn menu_key_equivalent_repeat_never_types_into_the_next_focus() {
        let (mut host, secure, plain) = secure_and_plain();
        // SAFETY: `key_down_event` returns a live autoreleased key `NSEvent`.
        unsafe { host.choose_menu_item(key_down_event(COMMAND_X, false), MenuBar(CMD_CUT)) };
        assert_eq!(
            presses_of(&secure, Key::Char('x')),
            1,
            "Cut reaches the secure field"
        );
        // Command lifts while X stays down, and focus moves to the plain field.
        focus(&mut host, plain.id);
        press(&host, KEY_X, true);
        release(&host, KEY_X);
        assert!(plain.events.borrow().is_empty() && plain.text.borrow().is_empty());
    }

    fn mouse_menu_choice_runs_its_command_and_tracks_no_key() {
        let (mut host, secure, plain) = secure_and_plain();
        let event = mouse_event();
        assert!(!event.is_null(), "AppKit builds the mouse event");
        // SAFETY: `event` is a live autoreleased mouse `NSEvent`.
        unsafe { host.choose_menu_item(event, MenuBar(CMD_SELECT_ALL)) };
        // Select All reaches the secure field as a Command key and types nothing there.
        assert_typed(&secure, 'a', 1, "");
        focus(&mut host, plain.id);
        // A repeat and a release with no fresh press: a press tracked in the secure field would
        // stop both, while an untracked key repeats and releases in the plain field.
        press(&host, KEY_A, true);
        release(&host, KEY_A);
        assert_typed(&plain, 'a', 1, "a");
        assert_eq!(
            key_events(&plain, Key::Char('a'), false),
            1,
            "the release lands"
        );
    }

    fn activation_menu_keys_require_a_new_press() {
        use super::common::ns_keys::KeyCap;
        use super::common::probe::Probe;
        use ofw_ui::{App, Role, Theme};
        const RETURN: KeyCap = KeyCap {
            code: 36,
            chars: "\r",
            flags: 0,
        };
        const SPACE: KeyCap = KeyCap {
            code: 49,
            chars: " ",
            flags: 0,
        };
        for key in [SPACE, RETURN] {
            let (widget, probe) = Probe::new(Role::TextField, "");
            let app = App::new(Box::new(widget), Theme::light()).with_single_press_buttons();
            let mut host = HeadlessA11y::new(app);
            focus(&mut host, probe.id);
            for repeat in [false, true] {
                let event = key_down_event(key, repeat);
                // SAFETY: The key event is live in this headless host's autorelease pool.
                unsafe { host.choose_menu_item(event, MenuBar(CMD_SELECT_ALL)) };
            }
            assert_eq!(presses_of(&probe, Key::Char('a')), 1);
        }
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "activation_menu_keys_require_a_new_press",
            activation_menu_keys_require_a_new_press,
        ),
        (
            "a_refused_secure_press_stays_refused_after_carbon_confirms",
            a_refused_secure_press_stays_refused_after_carbon_confirms,
        ),
        (
            "an_admitted_secure_press_ends_at_a_blur",
            an_admitted_secure_press_ends_at_a_blur,
        ),
        (
            "menu_key_equivalent_repeat_never_types_into_the_next_focus",
            menu_key_equivalent_repeat_never_types_into_the_next_focus,
        ),
        (
            "mouse_menu_choice_runs_its_command_and_tracks_no_key",
            mouse_menu_choice_runs_its_command_and_tracks_no_key,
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
