//! Regression tests proving that secure key admission reads the event's own key code and modifier
//! flags, not its translated character: a dead key or a key with no ANSI character is judged as
//! typing, a Command press keeps Command on its record when the key does not translate, a press
//! that types no text never carries its characters into a secure field, a release that no longer
//! translates still ends its press, and a menu key equivalent that does not translate fails
//! closed.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::ns_keys::{
        assert_typed, key_down_event, press, press_typing, presses_of, release, secure_and_plain,
        KeyCap, NS_EVENT_MODIFIER_FLAG_COMMAND,
    };
    use ofw_mac::events::press_types_text;
    use ofw_mac::menu::MenuAction::MenuBar;
    use ofw_mac::menu::CMD_SELECT_ALL;
    use ofw_ui::{Key, Mods};

    /// `NS_EVENT_MODIFIER_FLAG_SHIFT` is `NSEventModifierFlagShift`.
    const NS_EVENT_MODIFIER_FLAG_SHIFT: u64 = 1 << 17;
    /// `NS_EVENT_MODIFIER_FLAG_OPTION` is `NSEventModifierFlagOption`.
    const NS_EVENT_MODIFIER_FLAG_OPTION: u64 = 1 << 19;

    /// `ISO_DEAD` is `kVK_ISO_Section`, a key outside the ANSI table, pressed as a dead key:
    /// AppKit reports no characters, so the press does not translate.
    const ISO_DEAD: KeyCap = KeyCap {
        code: 0x0A,
        chars: "",
        flags: 0,
    };
    /// `ISO_TYPED` is the same key reporting the character it types.
    const ISO_TYPED: KeyCap = KeyCap {
        chars: "§",
        ..ISO_DEAD
    };
    /// `COMMAND_ISO_DEAD` is the dead key held with Command.
    const COMMAND_ISO_DEAD: KeyCap = KeyCap {
        flags: NS_EVENT_MODIFIER_FLAG_COMMAND,
        ..ISO_DEAD
    };
    /// `SHIFT_ISO` is the key held with Shift, typing `°` on a German layout.
    const SHIFT_ISO: KeyCap = KeyCap {
        chars: "°",
        flags: NS_EVENT_MODIFIER_FLAG_SHIFT,
        ..ISO_DEAD
    };

    /// `COMMAND_K` is `kVK_ANSI_K` held with Command, a shortcut that runs no edit command.
    const COMMAND_K: KeyCap = KeyCap {
        code: 40,
        chars: "k",
        flags: NS_EVENT_MODIFIER_FLAG_COMMAND,
    };
    /// `F1` is `kVK_F1`, a named key that types nothing.
    const F1: KeyCap = KeyCap {
        code: 0x7A,
        chars: "\u{F704}",
        flags: 0,
    };
    /// `OPTION_F1` is the same key held with Option, which a custom layout can map to text.
    const OPTION_F1: KeyCap = KeyCap {
        flags: NS_EVENT_MODIFIER_FLAG_OPTION,
        ..F1
    };

    fn press_types_text_reads_the_key_code_and_modifiers() {
        let cmd = Mods {
            cmd: true,
            ..Mods::NONE
        };
        let ctrl = Mods {
            ctrl: true,
            ..Mods::NONE
        };
        assert!(
            press_types_text(ISO_DEAD.code, Mods::NONE),
            "an unmapped key"
        );
        assert!(press_types_text(49, Mods::NONE), "Space");
        assert!(!press_types_text(ISO_DEAD.code, cmd));
        assert!(!press_types_text(ISO_DEAD.code, ctrl));
        assert!(!press_types_text(36, Mods::NONE), "Return");
        assert!(!press_types_text(48, Mods::NONE), "Tab");
        assert!(!press_types_text(51, Mods::NONE), "Delete");
    }

    fn dead_key_press_never_types_on_repeat_under_unconfirmed_carbon() {
        let (host, secure, _plain) = secure_and_plain();
        press(&host, ISO_DEAD, false);
        press(&host, ISO_TYPED, true);
        release(&host, ISO_TYPED);
        assert_typed(&secure, '§', 0, "");
    }

    fn command_dead_key_repeat_never_types_after_command_lifts() {
        for confirmed in [false, true] {
            let (mut host, secure, _plain) = secure_and_plain();
            if confirmed {
                host.set_active(true);
            }
            press(&host, COMMAND_ISO_DEAD, false);
            press(&host, ISO_TYPED, true);
            assert_typed(&secure, '§', 0, "");
        }
    }

    fn command_dead_key_repeat_never_types_while_command_is_held() {
        let (host, secure, _plain) = secure_and_plain();
        press(&host, COMMAND_ISO_DEAD, false);
        press_typing(&host, COMMAND_ISO_DEAD, "§", true);
        assert_typed(&secure, '§', 0, "");
    }

    fn command_press_never_types_under_confirmed_carbon() {
        let (mut host, secure, _plain) = secure_and_plain();
        host.set_active(true);
        press_typing(&host, COMMAND_ISO_DEAD, "§", false);
        press_typing(&host, COMMAND_ISO_DEAD, "§", true);
        press(&host, COMMAND_K, false);
        assert_eq!(presses_of(&secure, Key::Char('k')), 1, "the shortcut lands");
        assert_typed(&secure, '§', 0, "");
    }

    fn named_key_repeat_never_types_under_unconfirmed_carbon() {
        let (host, secure, _plain) = secure_and_plain();
        press(&host, F1, false);
        press_typing(&host, OPTION_F1, "a", true);
        assert_eq!(
            presses_of(&secure, Key::F1),
            2,
            "the repeat follows its press"
        );
        assert_typed(&secure, 'a', 0, "");
    }

    fn untranslated_release_ends_its_press() {
        let (mut host, secure, _plain) = secure_and_plain();
        host.set_active(true);
        press(&host, SHIFT_ISO, false);
        assert_typed(&secure, '°', 1, "°");
        release(&host, ISO_DEAD);
        // A repeat after the release has no press to follow, so it drops in the secure field.
        press(&host, SHIFT_ISO, true);
        assert_typed(&secure, '°', 1, "°");
    }

    fn untranslated_menu_key_equivalent_fails_closed() {
        let (mut host, secure, _plain) = secure_and_plain();
        let event = key_down_event(ISO_DEAD, false);
        // SAFETY: `event` is a live autoreleased key `NSEvent`.
        unsafe { host.choose_menu_item(event, MenuBar(CMD_SELECT_ALL)) };
        assert_eq!(
            presses_of(&secure, Key::Char('a')),
            0,
            "Select All must not run"
        );
        press(&host, ISO_TYPED, true);
        assert_typed(&secure, '§', 0, "");
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "press_types_text_reads_the_key_code_and_modifiers",
            press_types_text_reads_the_key_code_and_modifiers,
        ),
        (
            "dead_key_press_never_types_on_repeat_under_unconfirmed_carbon",
            dead_key_press_never_types_on_repeat_under_unconfirmed_carbon,
        ),
        (
            "command_dead_key_repeat_never_types_after_command_lifts",
            command_dead_key_repeat_never_types_after_command_lifts,
        ),
        (
            "command_dead_key_repeat_never_types_while_command_is_held",
            command_dead_key_repeat_never_types_while_command_is_held,
        ),
        (
            "command_press_never_types_under_confirmed_carbon",
            command_press_never_types_under_confirmed_carbon,
        ),
        (
            "named_key_repeat_never_types_under_unconfirmed_carbon",
            named_key_repeat_never_types_under_unconfirmed_carbon,
        ),
        (
            "untranslated_release_ends_its_press",
            untranslated_release_ends_its_press,
        ),
        (
            "untranslated_menu_key_equivalent_fails_closed",
            untranslated_menu_key_equivalent_fails_closed,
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
