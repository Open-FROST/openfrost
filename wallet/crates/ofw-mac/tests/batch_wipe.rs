//! Regression tests proving `EventBatch` wipes typed text on drop, unwind and secure filtering,
//! that hosts and the `App` text input host wipe text they route or drop, and that effect batches
//! and menu commands wipe clipboard text they release.

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use common::probe::{Act, On, Probe};
use ofw_mac::effects::{run_effect_batch, run_effects, EffectBatch, EffectHost};
use ofw_mac::menu::{
    menu_action_event, menu_command_event, MacMenuItem, MenuAction, StandardAction, CMD_COPY,
    CMD_CUT, CMD_PASTE, CMD_SELECT_ALL, CMD_SETTINGS,
};
use ofw_mac::secure::{filter_direct_batch, SecureInputState};
use ofw_mac::text_input::{drive_batch, EventBatch, TextInputHost};
use ofw_ui::{
    A11ySnapshot, App, AppEffect, Column, Cursor, Event, Handled, Key, Mods, NodeId, Point, Role,
    Theme,
};
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

mod common;
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

fn secret_text() -> Event {
    Event::Text(secret_string())
}

#[test]
fn scanner_detects_an_unwiped_secret() {
    assert!(frees_unwiped_secret(|| drop(secret_string())));
}

#[test]
fn scanner_detects_an_unwiped_copy_of_a_secret() {
    assert!(frees_unwiped_secret(|| {
        let mut secret = secret_string();
        drop(secret.clone());
        ofw_ui::wipe_string(&mut secret);
    }));
}

#[test]
fn scanner_detects_a_secret_freed_unwiped_on_another_thread() {
    assert!(frees_unwiped_secret(|| {
        let secret = secret_string();
        std::thread::spawn(move || drop(secret)).join().unwrap();
    }));
}

#[test]
fn scanner_tracks_whether_a_secret_made_in_the_run_is_live() {
    let leaked = frees_unwiped_secret(|| {
        let mut secret = secret_string();
        assert!(secret_is_live());
        ofw_ui::wipe_string(&mut secret);
        drop(secret);
        assert!(!secret_is_live());
    });
    assert!(!leaked);
}

#[test]
fn dropped_event_batch_wipes_text() {
    let batch = EventBatch::new(Some(NodeId::next()), vec![secret_text()]);
    assert!(!frees_unwiped_secret(|| drop(batch)));
}

#[test]
fn unwinding_past_an_undelivered_batch_wipes_text() {
    let leaked = frees_unwiped_secret(|| {
        let unwound = catch_unwind(AssertUnwindSafe(|| {
            let _batch = EventBatch::secure(Some(NodeId::next()), vec![secret_text()]);
            resume_unwind(Box::new(0u8));
        }));
        assert!(unwound.is_err());
    });
    assert!(!leaked);
}

#[test]
fn blocked_direct_secure_batch_wipes_text() {
    let mut secure = SecureInputState::new();
    secure.set_secure_focus(true);
    assert!(!secure.allows_secure_typing());
    let leaked = frees_unwiped_secret(|| {
        let batch = EventBatch::secure(Some(NodeId::next()), vec![secret_text()]);
        assert!(filter_direct_batch(&secure, batch).is_none());
    });
    assert!(!leaked);
}

/// `ClipboardHost` accepts every effect and drops what it delivers to a menu opener. It panics on
/// a clipboard write when `panic_on_write` is set, standing in for a host that unwinds while
/// effects remain queued, on a focus query when `panic_on_query` is set and on a lock query when
/// `panic_on_lock` is set.
#[derive(Default)]
struct ClipboardHost {
    panic_on_write: bool,
    panic_on_query: bool,
    panic_on_lock: bool,
}

impl EffectHost for ClipboardHost {
    fn is_secure_focus(&self) -> bool {
        assert!(!self.panic_on_query, "focus query failed");
        false
    }
    fn is_locked(&self) -> bool {
        assert!(!self.panic_on_lock, "lock query failed");
        false
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, _text: &str) {
        assert!(!self.panic_on_write, "clipboard write failed");
    }
    fn popup_context_menu(&mut self, _items: &[MacMenuItem], _at: Point) -> bool {
        false
    }
    fn replace_menu_opener(&mut self, _opener: Option<NodeId>) -> Option<NodeId> {
        None
    }
    fn menu_opener(&self) -> Option<NodeId> {
        None
    }
    fn deliver_to_opener_mut(&mut self, _id: NodeId, _ev: &mut Event) {}
    fn take_right_down_point(&mut self) -> Option<Point> {
        None
    }
    fn dispatch_event(&mut self, _ev: Event) {}
    fn request_redraw(&mut self) {}
}

fn clipboard_batch(block_clipboard: bool, before: Option<&str>) -> EffectBatch {
    let mut effects: Vec<AppEffect> = before
        .map(|t| AppEffect::Clipboard(t.into()))
        .into_iter()
        .collect();
    effects.push(AppEffect::Clipboard(secret_string()));
    EffectBatch::new(block_clipboard, effects)
}

#[test]
fn clipboard_text_is_wiped_when_blocked_written_or_dropped() {
    for block in [true, false] {
        let batch = clipboard_batch(block, None);
        let mut host = ClipboardHost::default();
        assert!(!frees_unwiped_secret(|| run_effect_batch(&mut host, batch)));
    }
    let batch = clipboard_batch(true, None);
    assert!(!frees_unwiped_secret(|| drop(batch)));
}

#[test]
fn unwinding_host_wipes_queued_clipboard_text() {
    let leaked = frees_unwiped_secret(|| {
        let batch = clipboard_batch(false, Some("first"));
        let mut host = ClipboardHost {
            panic_on_write: true,
            ..ClipboardHost::default()
        };
        let unwound = catch_unwind(AssertUnwindSafe(|| run_effect_batch(&mut host, batch)));
        assert!(unwound.is_err());
    });
    assert!(!leaked);
}

#[test]
fn app_text_input_host_wipes_discarded_clipboard_text() {
    let (widget, probe) = Probe::new(Role::TextField, "");
    probe.on(On::KeyDown, Act::Copy(secret_string));
    let mut app = App::new(Box::new(Column::new().push(widget)), Theme::light());
    assert!(app.set_focus(Some(probe.id)).0);
    let key = Event::Key {
        key: Key::Char('k'),
        mods: Mods::NONE,
        down: true,
    };
    assert!(!frees_unwiped_secret(|| {
        let _ = TextInputHost::dispatch(&mut app, key);
    }));
}

#[test]
fn run_effects_wipes_clipboard_text_when_a_host_query_unwinds() {
    let leaked = frees_unwiped_secret(|| {
        let mut host = ClipboardHost {
            panic_on_query: true,
            ..ClipboardHost::default()
        };
        let effects = vec![AppEffect::Clipboard(secret_string())];
        let unwound = catch_unwind(AssertUnwindSafe(|| run_effects(&mut host, effects)));
        assert!(unwound.is_err());
    });
    assert!(!leaked);
}

#[test]
fn run_effect_batch_wipes_clipboard_text_when_a_lock_query_unwinds() {
    let leaked = frees_unwiped_secret(|| {
        let mut host = ClipboardHost {
            panic_on_lock: true,
            ..ClipboardHost::default()
        };
        let batch = clipboard_batch(false, None);
        let unwound = catch_unwind(AssertUnwindSafe(|| run_effect_batch(&mut host, batch)));
        assert!(unwound.is_err());
    });
    assert!(!leaked);
}

#[test]
fn menu_commands_wipe_clipboard_text_they_do_not_paste() {
    for id in [CMD_CUT, CMD_COPY, CMD_SELECT_ALL, CMD_SETTINGS, u32::MAX] {
        assert!(!frees_unwiped_secret(|| drop(menu_command_event(
            id,
            Some(secret_string())
        ))));
    }
    let actions = [
        MenuAction::Standard(StandardAction::Quit),
        MenuAction::MenuBar(CMD_COPY),
        MenuAction::Context(7),
    ];
    for action in actions {
        assert!(!frees_unwiped_secret(|| drop(menu_action_event(
            action,
            Some(secret_string())
        ))));
    }
    let empty = || String::with_capacity(8);
    assert_eq!(menu_command_event(CMD_PASTE, Some(empty())), None);
}

#[test]
fn effect_host_wipes_opener_text_it_drops() {
    let mut host = ClipboardHost::default();
    assert!(!frees_unwiped_secret(
        || host.deliver_to_opener(NodeId::next(), secret_text())
    ));
}

/// `DropHost` drops every event it is handed, as a host that rejects input does.
struct DropHost(App);

impl TextInputHost for DropHost {
    fn snapshot(&self) -> A11ySnapshot {
        self.0.a11y_snapshot()
    }
    fn focus(&self) -> Option<NodeId> {
        self.0.focus()
    }
    fn focus_changes(&self) -> u64 {
        self.0.focus_changes()
    }
    fn dispatch_mut(&mut self, _ev: &mut Event) -> Handled {
        Handled::No
    }
    fn deliver_to_mut(&mut self, _id: NodeId, _ev: &mut Event) -> Handled {
        Handled::No
    }
    fn cancel_composition(&mut self, _owner: NodeId) {}
}

/// `focused_probe_app` mounts one focused plain probe field.
fn focused_probe_app() -> (App, NodeId) {
    let (widget, probe) = Probe::new(Role::TextField, "");
    let mut app = App::new(Box::new(Column::new().push(widget)), Theme::light());
    assert!(app.set_focus(Some(probe.id)).0);
    (app, probe.id)
}

#[test]
fn text_input_hosts_wipe_text_they_route_or_drop() {
    let (app, id) = focused_probe_app();
    let mut host = DropHost(app);
    let batch = EventBatch::new(Some(id), vec![secret_text()]);
    assert!(!frees_unwiped_secret(|| drive_batch(&mut host, batch)));
    assert!(!frees_unwiped_secret(|| {
        let _ = host.deliver_to(id, secret_text());
    }));
    // Each case gets a fresh field: a field that already holds a secret frees plain copies of it
    // when it takes more text, which the scan would count against the host.
    let (mut app, _) = focused_probe_app();
    assert!(!frees_unwiped_secret(|| {
        let _ = TextInputHost::dispatch(&mut app, secret_text());
    }));
    let (mut app, id) = focused_probe_app();
    assert!(!frees_unwiped_secret(|| {
        let _ = TextInputHost::deliver_to(&mut app, id, secret_text());
    }));
}
