//! Regression tests for window-lock speech, immediate lock teardown and modal isolation.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::common::a11y_ax::ax_is_settable;
    use super::common::a11y_iso_widgets::{
        DisabledField, ExpandMock, GroupWrap, LockTrigger, ModalToggle,
    };
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{
        msg_bool, msg_hit_test, msg_id, msg_rect, msg_selector_allowed, msg_set_bool,
        msg_set_range, msg_str, read_array, release_obj, retain_obj, Point2, Range2,
    };
    use super::common::a11y_text_mock::TextMock;
    use super::common::a11y_widgets::{
        AnnounceRecorder, LockedAnnounceRecorder, PressWidget, SecureMock,
    };
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::effects::{run_effect_batch, run_effects, EffectBatch};
    use ofw_ui::{
        Announcement, App, AppEffect, Column, Event, Key, Mods, NodeId, Row, Size, Theme,
    };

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
            EffectBatch::from_snapshots(&locked, &unlocked, fx.clone()),
        );
        assert!(rec.0.is_empty());

        let mut locked_host = LockedAnnounceRecorder(Vec::new());
        run_effects(&mut locked_host, fx);
        assert!(locked_host.0.is_empty());
    }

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

    fn assert_proxy_hidden(cached: super::common::a11y_objc::Id) {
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

    fn modal_inaccessible_cached_proxies_fail_closed_and_resume_on_close() {
        let (bg_id, modal_id, open) = (NodeId::next(), NodeId::next(), Rc::new(Cell::new(false)));
        let (bg_mock, bg_log) = TextMock::plain(bg_id, "secret-behind-modal", false);
        let root = Column::new().push(bg_mock).push(ModalToggle {
            id: modal_id,
            open: open.clone(),
            owns: None,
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
        assert!(ax_is_settable(elem, c"AXExpanded"));
        assert!(!ax_is_settable(dis, c"AXExpanded"));
    }

    fn appkit_settable_blocks_secure_readonly_and_disabled_attributes() {
        let (ed_id, ro_id) = (NodeId::next(), NodeId::next());
        let (dis_id, sec_id) = (NodeId::next(), NodeId::next());
        let (ed_m, _) = TextMock::plain(ed_id, "abc", false);
        let (ro_m, _) = TextMock::plain(ro_id, "abc", true);
        let (dis_m, _) = TextMock::plain(dis_id, "abc", false);
        let sec_m = SecureMock {
            id: sec_id,
            read_backs: Rc::new(Cell::new(0)),
            queued: Vec::new(),
        };
        let root = Column::new()
            .push(ed_m)
            .push(ro_m)
            .push(DisabledField { inner: dis_m })
            .push(sec_m);
        let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        let sel_attr = c"AXSelectedTextRange";
        let (dis, sec) = (host.element(dis_id), host.element(sec_id));
        assert!(ax_is_settable(host.element(ed_id), sel_attr));
        assert!(!ax_is_settable(host.element(ro_id), sel_attr));
        assert!(!ax_is_settable(dis, sel_attr) && !ax_is_settable(dis, c"AXFocused"));
        assert!(!ax_is_settable(sec, sel_attr) && !ax_is_settable(sec, c"AXValue"));
    }

    fn owned_modal_node_resolves_accessible_parent_past_inaccessible_container() {
        let (grp_id, owned_id, modal_id) = (NodeId::next(), NodeId::next(), NodeId::next());
        let btn = PressWidget {
            id: owned_id,
            presses: Rc::new(Cell::new(0)),
        };
        let modal = ModalToggle {
            id: modal_id,
            open: Rc::new(Cell::new(true)),
            owns: Some(owned_id),
        };
        let root = Column::new()
            .push(GroupWrap {
                id: grp_id,
                child: Box::new(btn),
            })
            .push(modal);
        let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        let (owned, modal_elem) = (host.element(owned_id), host.element(modal_id));
        assert!(!owned.is_null() && !modal_elem.is_null());
        assert_eq!(msg_id(owned, c"accessibilityParent"), modal_elem);
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "locked_effect_batch_suppresses_announcements",
            locked_effect_batch_suppresses_announcements,
        ),
        (
            "input_triggered_lock_tears_down_elements_without_waiting_for_draw",
            input_triggered_lock_tears_down_elements_without_waiting_for_draw,
        ),
        (
            "modal_inaccessible_cached_proxies_fail_closed_and_resume_on_close",
            modal_inaccessible_cached_proxies_fail_closed_and_resume_on_close,
        ),
        (
            "disabled_text_field_blocks_selection_setter_and_actions",
            disabled_text_field_blocks_selection_setter_and_actions,
        ),
        (
            "offscreen_frame_round_trips_into_hit_test",
            offscreen_frame_round_trips_into_hit_test,
        ),
        (
            "expand_setter_toggles_and_respects_disabled",
            expand_setter_toggles_and_respects_disabled,
        ),
        (
            "appkit_settable_blocks_secure_readonly_and_disabled_attributes",
            appkit_settable_blocks_secure_readonly_and_disabled_attributes,
        ),
        (
            "owned_modal_node_resolves_accessible_parent_past_inaccessible_container",
            owned_modal_node_resolves_accessible_parent_past_inaccessible_container,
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
