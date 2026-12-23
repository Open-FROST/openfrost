//! Regression tests proving that clipboard text a step returned is wiped when a composition cancel
//! unwinds the step, and when panic recovery discards the effects of a composition cancel, and
//! that the substring query callback returns the text and range the snapshot lends it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;
#[cfg(target_os = "macos")]
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

#[cfg(target_os = "macos")]
mod mac {
    use std::mem::transmute;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{msg_bool, msg_id, read_str, sel, Id, Range2, Sel};
    use super::common::a11y_sem_text::ns_str;
    use super::common::probe::{Act, On, Probe, ProbeHandle};
    use super::wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::text_input::NS_NOT_FOUND;
    use ofw_ui::{App, Column, Event, Key, Mods, Role, Theme};

    #[link(name = "objc")]
    extern "C" {
        fn objc_msgSend();
    }

    type SetMarkedFn = extern "C" fn(Id, Sel, Id, Range2, Range2);

    /// `set_marked_text` sends `setMarkedText:selectedRange:replacementRange:` to `view` with the
    /// caret after `text`.
    fn set_marked_text(view: Id, text: &str, replacement: Range2) {
        let selected = Range2 {
            location: text.encode_utf16().count(),
            length: 0,
        };
        // SAFETY: `OFWView` implements this `NSTextInputClient` method with an `NSString` and two
        // `NSRange` parameters and no result, which the cast matches.
        unsafe {
            let send: SetMarkedFn = transmute(objc_msgSend as *const ());
            let name = sel(c"setMarkedText:selectedRange:replacementRange:");
            send(view, name, ns_str(text), selected, replacement);
        }
    }

    type SubstringFn = extern "C" fn(Id, Sel, Range2, *mut Range2) -> Id;

    /// `substring` sends `attributedSubstringForProposedRange:actualRange:` to `view` and returns
    /// the string and the actual range.
    fn substring(view: Id, proposed: Range2) -> (Option<String>, Range2) {
        let mut actual = Range2 {
            location: NS_NOT_FOUND,
            length: 0,
        };
        // SAFETY: `OFWView` implements this `NSTextInputClient` method with an `NSRange` and a
        // writable `NSRangePointer` and returns an autoreleased `NSAttributedString` or nil.
        let attr = unsafe {
            let send: SubstringFn = transmute(objc_msgSend as *const ());
            let name = sel(c"attributedSubstringForProposedRange:actualRange:");
            send(view, name, proposed, &mut actual)
        };
        (read_str(msg_id(attr, c"string")), actual)
    }

    /// `two_fields` mounts two probe fields, the first holding `text`, and focuses the first.
    fn two_fields(text: &str) -> (HeadlessA11y, ProbeHandle, ProbeHandle) {
        let (a_widget, a) = Probe::new(Role::TextField, text);
        let (b_widget, b) = Probe::new(Role::TextField, "");
        let root = Column::new().push(a_widget).push(b_widget);
        let mut host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        assert!(host.with_app(|app| app.set_focus(Some(a.id)).0));
        (host, a, b)
    }

    fn unwinding_cancel_wipes_the_step_clipboard_text() {
        let (mut host, a, b) = two_fields("");
        let no_replacement = Range2 {
            location: NS_NOT_FOUND,
            length: 0,
        };
        set_marked_text(host.view(), "a", no_replacement);
        assert!(msg_bool(host.view(), c"hasMarkedText"));
        a.on(On::KeyDown, Act::Copy(secret_string));
        a.on(On::KeyDown, Act::Focus(b.id));
        a.on(On::Cancel, Act::Panic);
        let key = Event::Key {
            key: Key::Char('k'),
            mods: Mods::NONE,
            down: true,
        };
        let leaked = frees_unwiped_secret(|| {
            let unwound = catch_unwind(AssertUnwindSafe(|| host.dispatch_event(key)));
            assert!(unwound.is_err(), "the cancel must unwind the step");
            assert!(
                !secret_is_live(),
                "the unwound step keeps no clipboard text"
            );
        });
        assert!(!leaked);
    }

    fn recovery_wipes_the_cancel_clipboard_text() {
        let (host, a, _b) = two_fields("e");
        a.on(On::Replace, Act::Panic);
        a.on(On::Cancel, Act::Copy(secret_string));
        let replace_e = Range2 {
            location: 0,
            length: 1,
        };
        let leaked = frees_unwiped_secret(|| {
            set_marked_text(host.view(), "\u{E9}", replace_e);
            assert!(!secret_is_live(), "recovery keeps no clipboard text");
        });
        let cancel = |ev: &Event| matches!(ev, Event::ImePreedit { text, .. } if text.is_empty());
        assert!(
            a.events.borrow().iter().any(cancel),
            "recovery must cancel the composition"
        );
        assert!(!leaked);
        assert!(!msg_bool(host.view(), c"hasMarkedText"));
    }

    fn substring_query_returns_the_lent_text() {
        let (host, _a, _b) = two_fields("a\u{1F600}b");
        let surrogate_half = Range2 {
            location: 2,
            length: 2,
        };
        let (text, actual) = substring(host.view(), surrogate_half);
        assert_eq!(text.as_deref(), Some("\u{1F600}b"));
        assert_eq!((actual.location, actual.length), (1, 3));
    }

    fn native_substring_reads_hidden_scalars_from_the_field() {
        const RAW: &str = "A\u{E0100}BC";
        let field = ofw_ui::TextField::new().with_value(RAW);
        let mut host = HeadlessA11y::new(App::new(Box::new(field), Theme::light()));
        host.with_app(|app| {
            let id = app.root().id();
            assert!(app.set_focus(Some(id)).0);
            let snapshot = app.a11y_snapshot();
            assert_eq!(
                snapshot.node(id).unwrap().text.as_ref().unwrap().value,
                "A◊BC"
            );
        });
        let half = Range2 {
            location: 2,
            length: 2,
        };
        let (text, actual) = substring(host.view(), half);
        assert_eq!(text.as_deref(), Some("\u{E0100}B"));
        assert_eq!((actual.location, actual.length), (1, 3));
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "native_substring_reads_hidden_scalars_from_the_field",
            native_substring_reads_hidden_scalars_from_the_field,
        ),
        (
            "substring_query_returns_the_lent_text",
            substring_query_returns_the_lent_text,
        ),
        (
            "unwinding_cancel_wipes_the_step_clipboard_text",
            unwinding_cancel_wipes_the_step_clipboard_text,
        ),
        (
            "recovery_wipes_the_cancel_clipboard_text",
            recovery_wipes_the_cancel_clipboard_text,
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
