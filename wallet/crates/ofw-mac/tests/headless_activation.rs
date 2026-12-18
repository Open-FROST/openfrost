//! Regression tests proving that the headless host's activation runs the window and app delegate
//! paths, so deactivating the app ends a composition as the native delegates do, also while the
//! window stays key. Each test starts from an active host and checks both flags at every step.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::mem::transmute;

    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{msg_bool, sel, Id, Range2, Sel};
    use super::common::a11y_sem_text::ns_str;
    use super::common::probe::{Probe, ProbeHandle};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::text_input::NS_NOT_FOUND;
    use ofw_ui::{App, Column, Event, Role, Theme};

    #[link(name = "objc")]
    extern "C" {
        fn objc_msgSend();
    }

    type SetMarkedFn = extern "C" fn(Id, Sel, Id, Range2, Range2);

    const NO_REPLACEMENT: Range2 = Range2 {
        location: NS_NOT_FOUND,
        length: 0,
    };

    /// `set_marked_text` sends `setMarkedText:selectedRange:replacementRange:` to `view` with the
    /// caret after `text`.
    fn set_marked_text(view: Id, text: &str) {
        let selected = Range2 {
            location: text.encode_utf16().count(),
            length: 0,
        };
        // SAFETY: `OFWView` implements this `NSTextInputClient` method with an `NSString` and two
        // `NSRange` parameters and no result, which the cast matches.
        unsafe {
            let send: SetMarkedFn = transmute(objc_msgSend as *const ());
            let name = sel(c"setMarkedText:selectedRange:replacementRange:");
            send(view, name, ns_str(text), selected, NO_REPLACEMENT);
        }
    }

    /// `flags` reads whether the window is key and whether the app is active.
    fn flags(host: &HeadlessA11y) -> (bool, bool) {
        (host.is_window_key(), host.is_app_active())
    }

    /// `active_host` activates a host that starts inactive, focuses its field and clears the
    /// field's setup events.
    fn active_host() -> (HeadlessA11y, ProbeHandle) {
        let (widget, probe) = Probe::new(Role::TextField, "");
        let root = Column::new().push(widget);
        let mut host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        assert_eq!(flags(&host), (false, false), "the host starts inactive");
        host.set_active(true);
        assert_eq!(flags(&host), (true, true));
        assert!(host.with_app(|app| app.set_focus(Some(probe.id)).0));
        probe.events.borrow_mut().clear();
        (host, probe)
    }

    fn set_active_runs_the_window_and_app_paths() {
        let (mut host, probe) = active_host();
        set_marked_text(host.view(), "x");
        assert!(msg_bool(host.view(), c"hasMarkedText"));
        host.set_active(false);
        assert_eq!(flags(&host), (false, false));
        assert!(!msg_bool(host.view(), c"hasMarkedText"));
        host.set_active(true);
        assert_eq!(flags(&host), (true, true));
        let events = probe.events.borrow();
        let cancel = |ev: &Event| matches!(ev, Event::ImePreedit { text, .. } if text.is_empty());
        assert!(
            events.iter().any(cancel),
            "the composition must be cancelled"
        );
        assert!(events.contains(&Event::FocusWindow(false)));
        assert!(events.contains(&Event::FocusWindow(true)));
    }

    fn app_deactivation_alone_ends_a_composition() {
        let (mut host, probe) = active_host();
        set_marked_text(host.view(), "x");
        host.set_app_active(false);
        assert_eq!(flags(&host), (true, false), "the window stays key");
        assert!(!msg_bool(host.view(), c"hasMarkedText"));
        host.set_app_active(true);
        assert_eq!(flags(&host), (true, true));
        let events = probe.events.borrow();
        let cancel = |ev: &Event| matches!(ev, Event::ImePreedit { text, .. } if text.is_empty());
        assert!(
            events.iter().any(cancel),
            "the app path cancels the composition"
        );
        let blur = |ev: &Event| matches!(ev, Event::FocusWindow(_));
        assert!(!events.iter().any(blur), "the window stayed key");
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "set_active_runs_the_window_and_app_paths",
            set_active_runs_the_window_and_app_paths,
        ),
        (
            "app_deactivation_alone_ends_a_composition",
            app_deactivation_alone_ends_a_composition,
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
