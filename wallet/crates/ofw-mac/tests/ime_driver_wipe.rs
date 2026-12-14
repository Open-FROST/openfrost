//! Regression tests proving that the IME driver wipes the text it holds when the host's `with_ime`
//! unwinds before that text reaches `ImeState` or after `ImeState` handed text back, at every
//! `with_ime` call of each driver step, and that the scanner fails a run it cannot fully track.

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::host::ProbeHost;
use ofw_mac::menu::CMD_COPY;
use ofw_mac::secure::RecoveryHost;
use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_menu_bar_command, drive_ime_set_marked_text, drive_ime_unmark_text, Utf16Range,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, States, Widget,
};
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

mod common;
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

/// `UNTRACKABLE_SECRETS` exceeds the 8 secrets the scanner tracks for one test thread.
const UNTRACKABLE_SECRETS: usize = 9;

/// `Step` is one part of a test that drives the host.
type Step = fn(&mut ProbeHost);

/// `Case` names a driver step, whether the field has focus, the setup and the step.
type Case = (&'static str, bool, Step, Step);

/// `Fail` names the `with_ime` call that unwinds, and whether it unwinds after its closure ran.
#[derive(Clone, Copy)]
struct Fail {
    at: usize,
    after: bool,
}

const SINK_SIZE: Size = Size::new(160.0, 32.0);

/// `Sink` is an editable field that takes every event and keeps and publishes none of its text,
/// so the scan checks only the driver.
struct Sink(NodeId);

impl Widget for Sink {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        SINK_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.0, Role::TextField, "Sink", b.bounds(SINK_SIZE));
        node.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `Run` records one driver step under the scanner.
struct Run {
    /// This count holds the step's `with_ime` calls, the one that panicked included.
    calls: usize,
    unwound: bool,
    /// This flag reports the text still live when the step, and the panic recovery after an
    /// unwound one, ended.
    kept: bool,
    leaked: bool,
}

/// `run` runs `setup`, then `step` with the `with_ime` call `fail` names unwinding, if set, and
/// then the panic recovery of the app's panic boundary when the step unwound. The field has focus
/// only when `focused`, and it keeps and publishes no copy of the text. The host outlives the
/// scan, so the scan checks the driver.
fn run(fail: Option<Fail>, focused: bool, setup: Step, step: Step) -> Run {
    let id = NodeId::next();
    let mut host = ProbeHost::with_root(Box::new(Sink(id)), id);
    if !focused {
        assert!(host.app.set_focus(None).0);
    }
    host.ime_panic_after_closure = fail.is_some_and(|f| f.after);
    let (mut calls, mut unwound, mut kept) = (0, false, false);
    let leaked = frees_unwiped_secret(|| {
        setup(&mut host);
        (host.ime_calls, host.ime_calls_before_panic) = (0, fail.map(|f| f.at));
        unwound = catch_unwind(AssertUnwindSafe(|| step(&mut host))).is_err();
        (calls, host.ime_calls_before_panic) = (host.ime_calls, None);
        if unwound {
            host.republish_and_clear_ime();
        }
        kept = secret_is_live();
    });
    Run {
        calls,
        unwound,
        kept,
        leaked,
    }
}

fn insert_secret(host: &mut ProbeHost) {
    drive_ime_insert_text(host, secret_string(), Utf16Range::NOT_FOUND);
}

fn mark_secret(host: &mut ProbeHost) {
    let caret = Utf16Range::new(1, 0);
    drive_ime_set_marked_text(host, secret_string(), caret, Utf16Range::NOT_FOUND);
}

/// `buffer_secret` leaves the secret buffered as the pending text of an open key press.
fn buffer_secret(host: &mut ProbeHost) {
    assert!(drive_ime_begin_key_down(host));
    insert_secret(host);
}

/// `flush_secret` sends a replacement, which flushes the buffered secret first.
fn flush_secret(host: &mut ProbeHost) {
    drive_ime_insert_text(host, "y".into(), Utf16Range::new(0, 1));
}

/// `finish_secret` ends the key press, which sends the buffered secret.
fn finish_secret(host: &mut ProbeHost) {
    drive_ime_finish_key_down(host, None);
}

/// `copy_secret` runs Copy, which commits the marked secret first.
fn copy_secret(host: &mut ProbeHost) {
    drive_ime_menu_bar_command(host, CMD_COPY, None);
}

const CASES: [Case; 6] = [
    ("insert", false, |_| {}, insert_secret),
    ("preedit", false, |_| {}, mark_secret),
    ("flush", false, buffer_secret, flush_secret),
    ("key up", false, buffer_secret, finish_secret),
    ("commit", true, mark_secret, drive_ime_unmark_text),
    ("edit command", true, mark_secret, copy_secret),
];

/// `check_failures` fails every `with_ime` call of a step that made `calls` calls, before or after
/// its closure ran, and checks that the driver and the recovery wipe the text.
fn check_failures((name, focused, setup, step): Case, calls: usize, after: bool) {
    for at in 0..calls {
        let failed = run(Some(Fail { at, after }), focused, setup, step);
        let call = format!("{name}, call {at}, after the closure: {after}");
        assert!(failed.unwound, "{call} must unwind");
        assert_eq!(failed.calls, at + 1, "{call}");
        assert!(!failed.leaked, "{call}");
        assert!(!failed.kept, "{call} keeps the text after recovery");
    }
}

#[test]
fn ime_driver_wipes_text_when_any_with_ime_call_unwinds() {
    for case in CASES {
        let (name, focused, setup, step) = case;
        let clean = run(None, focused, setup, step);
        assert!(clean.calls > 0 && !clean.unwound && !clean.leaked, "{name}");
        assert!(!clean.kept, "{name} keeps a copy of the text");
        check_failures(case, clean.calls, false);
        check_failures(case, clean.calls, true);
    }
}

#[test]
fn buffered_key_text_wipes_the_buffer_it_outgrows() {
    let id = NodeId::next();
    let mut host = ProbeHost::with_root(Box::new(Sink(id)), id);
    assert!(host.app.set_focus(None).0);
    let leaked = frees_unwiped_secret(|| {
        buffer_secret(&mut host);
        drive_ime_insert_text(&mut host, "z".into(), Utf16Range::NOT_FOUND);
    });
    assert!(!leaked);
}

#[test]
#[should_panic(expected = "ran out of secret slots")]
fn the_scanner_fails_a_test_holding_more_secrets_than_it_tracks() {
    let _ = frees_unwiped_secret(|| {
        let secrets: Vec<String> = (0..UNTRACKABLE_SECRETS).map(|_| secret_string()).collect();
        drop(secrets);
    });
}
