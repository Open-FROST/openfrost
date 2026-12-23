//! Regression tests proving that auto-repeat of a key held down in a secure field repeats only in
//! that field while focus never moved, and never types into a field that gains focus later, also
//! after panic recovery, that a key held down outside a secure field never repeats or releases into
//! one, that a press refused for unconfirmed secure input releases nothing, and that a shortcut
//! still releases when its modifier lifts first.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::ns_keys::{
        assert_typed, focus, key_events, press, presses_of, release, secure_and_plain, KeyCap,
        CONTROL_K, KEY_A, KEY_DELETE,
    };
    use super::common::probe::{Act, On};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_ui::Key;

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

    /// `activate` makes the headless window key and its app active, so a blur is a real
    /// active-to-inactive change.
    fn activate(host: &mut HeadlessA11y) {
        host.set_active(true);
        assert!(host.is_window_key() && host.is_app_active());
    }

    fn held_secure_key_repeat_stays_dropped_across_a_blur() {
        let (mut host, secure, plain) = secure_and_plain();
        activate(&mut host);
        press(&host, KEY_A, false);
        assert_typed(&secure, 'a', 1, "a");
        // The blur must keep the press tracked, so its repeat stays out of the next focus.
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
        activate(&mut host);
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

    fn held_secure_key_stays_dropped_in_its_field_after_panic_recovery() {
        let (host, secure, _plain) = secure_and_plain();
        secure.on(On::KeyDown, Act::Panic);
        press(&host, KEY_DELETE, false);
        assert_eq!(presses_of(&secure, Key::Backspace), 1);
        // Focus stays put, so only the recovery itself can end the held press.
        press(&host, KEY_DELETE, true);
        release(&host, KEY_DELETE);
        assert_eq!(
            presses_of(&secure, Key::Backspace),
            1,
            "recovery must stop the held key repeating"
        );
        assert_eq!(key_events(&secure, Key::Backspace, false), 0);
    }

    fn unprotected_secure_typing_releases_nothing() {
        let (host, secure, _plain) = secure_and_plain();
        // The headless window is not key, so Carbon secure input stays off and typing stops.
        press(&host, KEY_A, false);
        release(&host, KEY_A);
        assert_typed(&secure, 'a', 0, "");
        assert_eq!(
            key_events(&secure, Key::Char('a'), false),
            0,
            "the release of a refused press must drop"
        );
    }

    fn secure_shortcut_release_after_its_modifier_reaches_the_field() {
        let (host, secure, _plain) = secure_and_plain();
        // Carbon secure input stays off, which stops typing but not a Control shortcut.
        press(&host, CONTROL_K, false);
        assert_eq!(presses_of(&secure, Key::Char('k')), 1);
        let lifted_control = KeyCap {
            flags: 0,
            ..CONTROL_K
        };
        release(&host, lifted_control);
        assert_eq!(
            key_events(&secure, Key::Char('k'), false),
            1,
            "a shortcut whose modifier lifts first must still release"
        );
    }

    fn from_text_field(
        check: ofw_ui::NodeId,
        selected: std::rc::Rc<std::cell::Cell<bool>>,
    ) -> HeadlessA11y {
        use ofw_ui::{App, Column, NodeId, SignerTile, TextField, Theme};
        let field = NodeId::next();
        let tile = SignerTile::choice(
            1,
            "Desk",
            Column::new(),
            check,
            false,
            move |_, checked, _| selected.set(checked),
        );
        let root = Column::new()
            .push(TextField::new().with_id(field))
            .push(tile);
        let app = App::new(Box::new(root), Theme::light()).with_single_press_buttons();
        let mut host = HeadlessA11y::new(app);
        focus(&mut host, field);
        host.dispatch_event(ofw_ui::Event::Key {
            key: Key::Space,
            mods: ofw_ui::Mods::NONE,
            down: true,
        });
        host
    }

    fn space_held_in_a_text_field_cannot_toggle_a_signer() {
        use std::{cell::Cell, rc::Rc};
        const SPACE: KeyCap = KeyCap {
            code: 49,
            chars: " ",
            flags: 0,
        };
        let selected = Rc::new(Cell::new(false));
        let check = ofw_ui::NodeId::next();
        let mut host = from_text_field(check, selected.clone());
        focus(&mut host, check);
        press(&host, SPACE, true);
        assert!(!selected.get());
        // A fresh press still works if the input method consumed the release.
        press(&host, SPACE, false);
        assert!(selected.get());
        release(&host, SPACE);
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "space_held_in_a_text_field_cannot_toggle_a_signer",
            space_held_in_a_text_field_cannot_toggle_a_signer,
        ),
        (
            "held_secure_key_stays_dropped_after_panic_recovery",
            held_secure_key_stays_dropped_after_panic_recovery,
        ),
        (
            "held_secure_key_stays_dropped_in_its_field_after_panic_recovery",
            held_secure_key_stays_dropped_in_its_field_after_panic_recovery,
        ),
        (
            "unprotected_secure_typing_releases_nothing",
            unprotected_secure_typing_releases_nothing,
        ),
        (
            "secure_shortcut_release_after_its_modifier_reaches_the_field",
            secure_shortcut_release_after_its_modifier_reaches_the_field,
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
