//! Regression tests for window-lock speech, immediate lock teardown and modal isolation.

#![cfg(target_os = "macos")]

mod common;

use std::cell::Cell;
use std::rc::Rc;

use common::a11y_iso_widgets::{DisabledField, ExpandMock, LockTrigger, ModalToggle};
use common::a11y_objc::{
    msg_bool, msg_hit_test, msg_id, msg_rect, msg_selector_allowed, msg_set_bool, msg_set_range,
    msg_str, read_array, release_obj, retain_obj, Point2, Range2,
};
use common::a11y_text_mock::TextMock;
use common::a11y_widgets::{AnnounceRecorder, PressWidget};
use ofw_mac::a11y::HeadlessA11y;
use ofw_mac::effects::{run_effect_batch, EffectBatch};
use ofw_ui::{Announcement, App, AppEffect, Column, Event, Key, Mods, NodeId, Row, Size, Theme};

fn lock_pair_snapshots() -> (ofw_ui::A11ySnapshot, ofw_ui::A11ySnapshot) {
    let dup = NodeId::next();
    let one = || PressWidget {
        id: dup,
        presses: Rc::new(Cell::new(0)),
    };
    let unlocked = App::new(Box::new(one()), Theme::light()).a11y_snapshot();
    let locked =
        App::new(Box::new(Row::new().push(one()).push(one())), Theme::light()).a11y_snapshot();
    assert!(!unlocked.locked && locked.locked);
    (unlocked, locked)
}

#[test]
fn locked_effect_batch_suppresses_announcements() {
    let (unlocked, locked) = lock_pair_snapshots();
    let mut rec = AnnounceRecorder(Vec::new());
    let fx = vec![AppEffect::Announce(Announcement::polite("secret status"))];
    run_effect_batch(
        &mut rec,
        EffectBatch::from_snapshots(&unlocked, &locked, fx.clone()),
    );
    run_effect_batch(
        &mut rec,
        EffectBatch::from_snapshots(&locked, &unlocked, fx),
    );
    assert!(rec.0.is_empty());
}

#[test]
fn input_triggered_lock_tears_down_elements_without_waiting_for_draw() {
    let (id, dup, locked) = (NodeId::next(), NodeId::next(), Rc::new(Cell::new(false)));
    let mut app = App::new(Box::new(LockTrigger { id, dup, locked }), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let mut host = HeadlessA11y::new(app);
    assert_eq!(host.element_count(), 1);

    let enter = Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: true,
    };
    let _ = host.dispatch_event(enter);
    assert!(host.with_app(|a| a.is_locked()));
    assert_eq!(host.element_count(), 0);
    assert!(read_array(msg_id(host.view(), c"accessibilityChildren")).is_empty());
}

fn assert_proxy_hidden(cached: common::a11y_objc::Id) {
    assert!(!msg_bool(cached, c"isAccessibilityElement"));
    assert!(msg_id(cached, c"accessibilityRole").is_null());
    assert!(msg_id(cached, c"accessibilitySelectedText").is_null());
    assert!(!msg_selector_allowed(
        cached,
        c"setAccessibilitySelectedTextRange:"
    ));
    let r = Range2 {
        location: 0,
        length: 3,
    };
    msg_set_range(cached, c"setAccessibilitySelectedTextRange:", r);
}

#[test]
fn modal_inaccessible_cached_proxies_fail_closed_and_resume_on_close() {
    let (bg_id, modal_id, open) = (NodeId::next(), NodeId::next(), Rc::new(Cell::new(false)));
    let (bg_mock, bg_log) = TextMock::plain(bg_id, "secret-behind-modal", false);
    let root = Column::new().push(bg_mock).push(ModalToggle {
        id: modal_id,
        open: open.clone(),
    });
    let mut host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
    let cached = retain_obj(host.element(bg_id));

    open.set(true);
    host.with_app(|a| a.resize(Size::new(600.0, 400.0), 1.0));
    host.sync();
    assert_proxy_hidden(cached);
    assert!(bg_log.borrow().is_empty());

    open.set(false);
    host.with_app(|a| a.resize(Size::new(620.0, 400.0), 1.0));
    host.sync();
    assert_eq!(host.element(bg_id), cached);
    assert_eq!(
        msg_str(cached, c"accessibilityLabel").as_deref(),
        Some("Text")
    );
    release_obj(cached);
}

#[test]
fn disabled_text_field_blocks_selection_setter_and_actions() {
    let id = NodeId::next();
    let (inner, log) = TextMock::plain(id, "abc", false);
    let root = Column::new().push(DisabledField { inner });
    let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
    let elem = host.element(id);

    assert!(!msg_selector_allowed(
        elem,
        c"setAccessibilitySelectedTextRange:"
    ));
    assert!(!msg_selector_allowed(elem, c"accessibilityPerformPress"));
    msg_set_range(
        elem,
        c"setAccessibilitySelectedTextRange:",
        Range2 {
            location: 0,
            length: 2,
        },
    );
    assert!(log.borrow().is_empty());
}

#[test]
fn offscreen_frame_round_trips_into_hit_test() {
    let id = NodeId::next();
    let root = Column::new().push(ExpandMock {
        id,
        expanded: Rc::new(Cell::new(false)),
        disabled: false,
    });
    let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
    let elem = host.element(id);
    let frame = msg_rect(elem, c"accessibilityFrame");
    let center = Point2 {
        x: frame.origin.x + frame.size.width * 0.5,
        y: frame.origin.y + frame.size.height * 0.5,
    };
    assert_eq!(msg_hit_test(host.view(), center), elem);
}

#[test]
fn expand_setter_toggles_and_respects_disabled() {
    let (exp_id, dis_id) = (NodeId::next(), NodeId::next());
    let (expanded, dis_exp) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let root = Column::new()
        .push(ExpandMock {
            id: exp_id,
            expanded: expanded.clone(),
            disabled: false,
        })
        .push(ExpandMock {
            id: dis_id,
            expanded: dis_exp.clone(),
            disabled: true,
        });
    let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
    let (elem, dis) = (host.element(exp_id), host.element(dis_id));

    assert!(msg_selector_allowed(elem, c"setAccessibilityExpanded:"));
    assert!(!msg_selector_allowed(dis, c"setAccessibilityExpanded:"));
    msg_set_bool(dis, c"setAccessibilityExpanded:", true);
    assert!(!dis_exp.get());
    msg_set_bool(elem, c"setAccessibilityExpanded:", true);
    assert!(expanded.get() && msg_bool(elem, c"isAccessibilityExpanded"));
    msg_set_bool(elem, c"setAccessibilityExpanded:", false);
    assert!(!expanded.get() && !msg_bool(elem, c"isAccessibilityExpanded"));
}
