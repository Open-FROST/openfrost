//! Regression tests proving that the IME driver wipes the text it holds when the host's `with_ime`
//! unwinds before that text reaches `ImeState`, at every `with_ime` call of each driver step, and
//! that the scanner fails a run it cannot fully track.

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::host::ProbeHost;
use common::probe::Probe;
use ofw_mac::secure::RecoveryHost;
use ofw_mac::text_input::{
    drive_ime_begin_key_down, drive_ime_finish_key_down, drive_ime_insert_text,
    drive_ime_set_marked_text, Utf16Range,
};
use ofw_ui::Role;
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

mod common;
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

/// `UNTRACKABLE_SECRETS` exceeds the 8 secrets the scanner tracks for one test thread.
const UNTRACKABLE_SECRETS: usize = 9;

/// `Step` is one part of a test that drives the host.
type Step = fn(&mut ProbeHost);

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

/// `run` runs `setup`, then `step` with its `with_ime` call after `fail_at` earlier ones unwinding,
/// if set, and then the panic recovery of the app's panic boundary when the step unwound. Nothing
/// has focus, so no widget keeps or publishes a copy of the text, and the host outlives the scan,
/// so the scan checks the driver.
fn run(fail_at: Option<usize>, setup: Step, step: Step) -> Run {
    let (widget, field) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![widget], field.id);
    assert!(host.app.set_focus(None).0);
    let (mut calls, mut unwound, mut kept) = (0, false, false);
    let leaked = frees_unwiped_secret(|| {
        setup(&mut host);
        (host.ime_calls, host.ime_calls_before_panic) = (0, fail_at);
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

#[test]
fn ime_driver_wipes_text_when_any_with_ime_call_unwinds() {
    let cases: [(&str, Step, Step); 4] = [
        ("insert", |_| {}, insert_secret),
        ("preedit", |_| {}, mark_secret),
        ("flush", buffer_secret, flush_secret),
        ("key up", buffer_secret, finish_secret),
    ];
    for (name, setup, step) in cases {
        let clean = run(None, setup, step);
        assert!(clean.calls > 0 && !clean.unwound && !clean.leaked, "{name}");
        assert!(!clean.kept, "{name} keeps a copy of the text");
        for fail_at in 0..clean.calls {
            let failed = run(Some(fail_at), setup, step);
            assert!(failed.unwound, "{name}, call {fail_at} must unwind");
            assert_eq!(failed.calls, fail_at + 1, "{name}, call {fail_at}");
            assert!(!failed.leaked, "{name}, call {fail_at}");
            assert!(
                !failed.kept,
                "{name}, call {fail_at} keeps the text after recovery"
            );
        }
    }
}

#[test]
fn buffered_key_text_wipes_the_buffer_it_outgrows() {
    let (widget, field) = Probe::new(Role::TextField, "");
    let mut host = ProbeHost::new(vec![widget], field.id);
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
