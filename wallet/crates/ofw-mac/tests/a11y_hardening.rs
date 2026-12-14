//! Regression tests for AX table UAF, zombie proxies, canvas isolation, reentrancy and allowlists.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::rc::Rc;

    use super::common::a11y_hard_widgets::{EffectEmitWidget, VanishMode, VanishingTable};
    use super::common::a11y_iso_widgets::DisabledField;
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{
        msg_bool, msg_cell, msg_hit_test, msg_id, msg_range, msg_selector_allowed, msg_str,
        read_array, release_obj, retain_obj, Point2, Range2, NIL,
    };
    use super::common::a11y_text_mock::TextMock;
    use super::common::a11y_widgets::{PressWidget, SecureMock};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::text_input::NS_NOT_FOUND;
    use ofw_ui::{
        A11yKey, App, Column, Event, Key, Mods, NodeId, NodeIdMap, Row, TextField, Theme,
    };

    fn table_cell_query_retains_receiver_when_scroll_removes_or_locks_table() {
        for mode in [VanishMode::Lock, VanishMode::Remove] {
            let (table_id, dup_id) = (NodeId::next(), NodeId::next());
            let vanished = Rc::new(Cell::new(false));
            let widget = VanishingTable {
                table_id,
                dup_id,
                vanished: vanished.clone(),
                mode,
            };
            let host = HeadlessA11y::new(App::new(Box::new(widget), Theme::light()));
            let tbl = host.element(table_id);
            assert!(!tbl.is_null());
            assert!(msg_cell(tbl, 0, 5).is_null());
            assert!(vanished.get());
            assert!(host.element(table_id).is_null());
        }
    }

    fn unlock_posts_layout_change_and_rebuilds_elements() {
        let (table_id, vanished) = (NodeId::next(), Rc::new(Cell::new(false)));
        let widget = VanishingTable {
            table_id,
            dup_id: NodeId::next(),
            vanished: vanished.clone(),
            mode: VanishMode::Lock,
        };
        let mut host = HeadlessA11y::new(App::new(Box::new(widget), Theme::light()));
        vanished.set(true);
        host.dispatch_event(Event::FocusWindow(true));
        assert!(host.with_app(|app| app.is_locked()) && host.element(table_id).is_null());
        let _ = host.take_posted_notifications();
        vanished.set(false);
        host.dispatch_event(Event::FocusWindow(true));
        assert!(!host.with_app(|app| app.is_locked()) && !host.element(table_id).is_null());
        assert!(host
            .take_posted_notifications()
            .contains(&"AXLayoutChanged"));
    }

    fn mount_press_with_key(key: &A11yKey, presses: Rc<Cell<u32>>) -> (NodeId, HeadlessA11y) {
        let mut ids = NodeIdMap::new();
        let btn_id = ids.id_for_key(key.clone());
        let first = PressWidget {
            id: btn_id,
            presses,
        };
        let app = App::with_id_map(Box::new(Column::new().push(first)), Theme::light(), ids);
        (btn_id, HeadlessA11y::new(app))
    }

    fn retired_proxy_stays_inert_after_node_id_reused_on_remount() {
        let key = A11yKey::widget("reused-btn");
        let presses = Rc::new(Cell::new(0));
        let (btn_id, mut host) = mount_press_with_key(&key, presses.clone());
        let old_elem = retain_obj(host.element(btn_id));
        host.with_app(|app| {
            let _ = app.set_root(Box::new(Row::new()));
        });
        host.sync();
        let reused_id = host.with_app(|app| app.id_for_key(key));
        assert_eq!(reused_id, btn_id);
        let second = PressWidget {
            id: reused_id,
            presses: presses.clone(),
        };
        host.with_app(|app| {
            let _ = app.set_root(Box::new(Column::new().push(second)));
        });
        host.sync();
        let new_elem = host.element(reused_id);
        assert!(!new_elem.is_null() && new_elem != old_elem);
        assert!(!msg_bool(old_elem, c"isAccessibilityElement"));
        assert!(msg_id(old_elem, c"accessibilityRole").is_null());
        assert!(!msg_bool(old_elem, c"accessibilityPerformPress") && presses.get() == 0);
        assert!(msg_bool(new_elem, c"accessibilityPerformPress") && presses.get() == 1);
        release_obj(old_elem);
    }

    fn stale_canvas_view_cannot_expose_replacement_host_tree() {
        let old_view = {
            let host_a = HeadlessA11y::new(App::new(Box::new(Row::new()), Theme::light()));
            retain_obj(host_a.view())
        };
        let btn_id = NodeId::next();
        let mut app_b = App::new(
            Box::new(Column::new().push(PressWidget {
                id: btn_id,
                presses: Rc::new(Cell::new(0)),
            })),
            Theme::light(),
        );
        assert!(app_b.set_focus(Some(btn_id)).0);
        let host_b = HeadlessA11y::new(app_b);
        assert!(read_array(msg_id(old_view, c"accessibilityChildren")).is_empty());
        assert!(msg_id(old_view, c"accessibilityFocusedUIElement").is_null());
        assert_eq!(msg_hit_test(old_view, Point2 { x: 20.0, y: 588.0 }), NIL);
        assert_eq!(
            msg_str(host_b.element(btn_id), c"accessibilityLabel").as_deref(),
            Some("Send")
        );
        release_obj(old_view);
    }

    fn headless_a11y_rejects_worker_thread_and_nested_overwrite() {
        let worker = std::thread::spawn(|| {
            let _host = HeadlessA11y::new(App::new(Box::new(Row::new()), Theme::light()));
        })
        .join();
        assert!(worker.is_err());

        let _active = HeadlessA11y::new(App::new(Box::new(Row::new()), Theme::light()));
        let nested = catch_unwind(AssertUnwindSafe(|| {
            let _second = HeadlessA11y::new(App::new(Box::new(Row::new()), Theme::light()));
        }));
        assert!(nested.is_err());
    }

    fn headless_a11y_suppresses_live_effects_and_closes_on_drop() {
        let id = NodeId::next();
        let mut app = App::new(Box::new(EffectEmitWidget { id }), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        let (view, elem) = {
            let mut host = HeadlessA11y::new(app);
            let enter = Event::Key {
                key: Key::Enter,
                mods: Mods::NONE,
                down: true,
            };
            let _ = host.dispatch_event(enter);
            assert_eq!(host.suppressed_side_effects(), 3);
            (retain_obj(host.view()), retain_obj(host.element(id)))
        };
        assert!(read_array(msg_id(view, c"accessibilityChildren")).is_empty());
        assert!(!msg_bool(elem, c"isAccessibilityElement"));
        release_obj(elem);
        release_obj(view);
    }

    fn reentrant_a11y_query_and_action_during_with_app_fail_closed() {
        let (btn_id, presses) = (NodeId::next(), Rc::new(Cell::new(0)));
        let root = Column::new().push(PressWidget {
            id: btn_id,
            presses: presses.clone(),
        });
        let mut host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        let (view, elem) = (host.view(), host.element(btn_id));
        host.with_app(|_app| {
            assert!(msg_id(elem, c"accessibilityRole").is_null());
            assert!(read_array(msg_id(view, c"accessibilityChildren")).is_empty());
            assert!(!msg_bool(elem, c"accessibilityPerformPress"));
        });
        assert_eq!(presses.get(), 0);
        assert!(msg_bool(elem, c"accessibilityPerformPress"));
        assert_eq!(presses.get(), 1);
    }

    const DENIED_UNIMPLEMENTED: &[&std::ffi::CStr] = &[
        c"accessibilitySelectedTextRanges",
        c"accessibilityAttributedStringForRange:",
        c"accessibilityRTFForRange:",
        c"accessibilityStyleRangeForIndex:",
        c"accessibilityPerformDelete",
        c"accessibilityPerformRaise",
    ];

    fn unrecognized_inherited_text_and_action_selectors_are_denied() {
        let (sec_id, dis_id) = (NodeId::next(), NodeId::next());
        let (dis_mock, _) = TextMock::plain(dis_id, "abc", false);
        let sec_mock = SecureMock {
            id: sec_id,
            read_backs: Rc::new(Cell::new(0)),
            queued: Vec::new(),
        };
        let root = Column::new()
            .push(sec_mock)
            .push(DisabledField { inner: dis_mock });
        let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        let (sec, dis) = (host.element(sec_id), host.element(dis_id));
        for sel_name in [
            c"accessibilityRangeForLine:",
            c"accessibilityRangeForIndex:",
        ] {
            assert!(!msg_selector_allowed(sec, sel_name) && msg_selector_allowed(dis, sel_name));
        }
        for elem in [sec, dis] {
            for s in DENIED_UNIMPLEMENTED {
                assert!(!msg_selector_allowed(elem, s), "{s:?} must be denied");
            }
        }
    }

    fn closed_window_ime_queries_fail_closed_on_live_view() {
        let field_id = NodeId::next();
        let field = TextField::new().with_id(field_id).with_name("Memo");
        let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
        assert!(app.set_focus(Some(field_id)).0);
        let mut host = HeadlessA11y::new(app);
        let view = host.view();
        let zero = Range2 {
            location: 0,
            length: 0,
        };
        let nf = Range2 {
            location: NS_NOT_FOUND,
            length: 0,
        };
        assert_eq!(msg_range(view, c"selectedRange"), zero);
        host.teardown();
        assert!(!msg_bool(view, c"hasMarkedText"));
        assert_eq!(msg_range(view, c"selectedRange"), nf);
        assert_eq!(msg_range(view, c"markedRange"), nf);
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "unlock_posts_layout_change_and_rebuilds_elements",
            unlock_posts_layout_change_and_rebuilds_elements,
        ),
        (
            "table_cell_query_retains_receiver_when_scroll_removes_or_locks_table",
            table_cell_query_retains_receiver_when_scroll_removes_or_locks_table,
        ),
        (
            "retired_proxy_stays_inert_after_node_id_reused_on_remount",
            retired_proxy_stays_inert_after_node_id_reused_on_remount,
        ),
        (
            "stale_canvas_view_cannot_expose_replacement_host_tree",
            stale_canvas_view_cannot_expose_replacement_host_tree,
        ),
        (
            "headless_a11y_rejects_worker_thread_and_nested_overwrite",
            headless_a11y_rejects_worker_thread_and_nested_overwrite,
        ),
        (
            "headless_a11y_suppresses_live_effects_and_closes_on_drop",
            headless_a11y_suppresses_live_effects_and_closes_on_drop,
        ),
        (
            "reentrant_a11y_query_and_action_during_with_app_fail_closed",
            reentrant_a11y_query_and_action_during_with_app_fail_closed,
        ),
        (
            "unrecognized_inherited_text_and_action_selectors_are_denied",
            unrecognized_inherited_text_and_action_selectors_are_denied,
        ),
        (
            "closed_window_ime_queries_fail_closed_on_live_view",
            closed_window_ime_queries_fail_closed_on_live_view,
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
