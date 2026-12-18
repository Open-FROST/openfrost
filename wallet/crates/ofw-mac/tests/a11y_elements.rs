//! Headless macOS `NSAccessibility` tests using an offscreen `OFWView` with no `NSWindow`.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::ffi::CStr;
    use std::rc::Rc;

    use super::common::a11y_ax::{ax_attr_names, ax_is_settable, ax_str_attr};
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{
        msg_bool, msg_bool_1_id, msg_hit_test, msg_id, msg_selector_allowed, msg_str, read_array,
        read_str, release_obj, retain_obj, Id, Point2, NIL,
    };
    use super::common::a11y_widgets::{AnnounceRecorder, PressWidget, SecureMock};
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::effects::{run_effect_batch, EffectBatch};
    use ofw_ui::{
        A11yKey, Announcement, App, AppEffect, Column, NodeId, NodeIdMap, Priority, Row, Size,
        Theme,
    };

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        fn NSAccessibilityUnignoredAncestor(element: Id) -> Id;
        fn NSAccessibilityRoleDescriptionForUIElement(element: Id) -> Id;
    }

    fn assert_str(obj: Id, name: &CStr, want: &str) {
        assert_eq!(msg_str(obj, name).as_deref(), Some(want));
    }

    fn press_host(btn_id: NodeId, presses: Rc<Cell<u32>>) -> HeadlessA11y {
        let root = Column::new().push(PressWidget {
            id: btn_id,
            presses,
        });
        let mut app = App::new(Box::new(root), Theme::light());
        assert!(app.set_focus(Some(btn_id)).0);
        HeadlessA11y::new(app)
    }

    fn pointer_identity_survives_relayout_and_appkit_recognizes_element() {
        let mut ids = NodeIdMap::new();
        let btn_id = ids.id_for_key(A11yKey::widget("send-btn"));
        let widget = PressWidget {
            id: btn_id,
            presses: Rc::new(Cell::new(0)),
        };
        let app = App::with_id_map(Box::new(Column::new().push(widget)), Theme::light(), ids);
        let mut host = HeadlessA11y::new(app);
        let elem = host.element(btn_id);

        assert!(msg_bool(elem, c"isAccessibilityElement"));
        assert!(msg_bool(elem, c"accessibilityNotifiesWhenDestroyed"));
        assert_str(elem, c"accessibilityRole", "AXButton");
        assert_str(elem, c"accessibilityLabel", "Send");
        assert_str(elem, c"accessibilityTitle", "Send");
        // SAFETY: `elem` is a live `OFAccessibilityElement` inside `HeadlessA11y`'s pool.
        unsafe {
            assert_eq!(NSAccessibilityUnignoredAncestor(elem), elem);
            assert!(read_str(NSAccessibilityRoleDescriptionForUIElement(elem)).is_some());
        }
        host.with_app(|app| app.resize(Size::new(640.0, 480.0), 2.0));
        host.sync();
        assert_eq!(host.element(btn_id), elem);
    }

    fn destroyed_element_fails_closed_and_releases_node_id() {
        let mut ids = NodeIdMap::new();
        let key = A11yKey::widget("ephemeral-btn");
        let btn_id = ids.id_for_key(key.clone());
        let root = Column::new().push(PressWidget {
            id: btn_id,
            presses: Rc::new(Cell::new(0)),
        });
        let mut host = HeadlessA11y::new(App::with_id_map(Box::new(root), Theme::light(), ids));

        let retained = retain_obj(host.element(btn_id));
        host.with_app(|app| {
            let _ = app.set_root(Box::new(Row::new()));
        });
        host.sync();
        assert!(host.element(btn_id).is_null());
        assert!(!msg_bool(retained, c"isAccessibilityElement"));
        assert!(msg_bool(retained, c"accessibilityNotifiesWhenDestroyed"));
        assert!(msg_id(retained, c"accessibilityRole").is_null());
        assert!(!msg_bool(retained, c"accessibilityPerformPress"));
        assert_eq!(host.with_app(|app| app.id_for_key(key)), btn_id);
        release_obj(retained);
    }

    fn press_action_canvas_queries_and_hit_test_work_on_offscreen_view() {
        let (btn_id, presses) = (NodeId::next(), Rc::new(Cell::new(0)));
        let host = press_host(btn_id, presses.clone());
        let (view, elem) = (host.view(), host.element(btn_id));

        assert!(!msg_bool(view, c"isAccessibilityElement"));
        assert_eq!(
            msg_str(view, c"accessibilityRole").as_deref(),
            Some("AXGroup")
        );
        assert_eq!(
            read_array(msg_id(view, c"accessibilityChildren")),
            vec![elem]
        );
        assert_eq!(msg_id(view, c"accessibilityFocusedUIElement"), elem);
        assert_eq!(msg_id(elem, c"accessibilityParent"), view);
        assert_eq!(msg_hit_test(view, Point2 { x: 20.0, y: 588.0 }), elem);
        assert_eq!(msg_hit_test(view, Point2 { x: 400.0, y: 20.0 }), view);

        assert!(msg_selector_allowed(elem, c"accessibilityPerformPress"));
        assert!(!msg_selector_allowed(
            elem,
            c"accessibilityPerformIncrement"
        ));
        assert!(msg_bool(elem, c"accessibilityPerformPress"));
        assert_eq!(presses.get(), 1);
    }

    fn secure_field_hides_value_marks_protected_and_runs_read_back() {
        let (sec_id, read_backs) = (NodeId::next(), Rc::new(Cell::new(0)));
        let widget = SecureMock {
            id: sec_id,
            read_backs: read_backs.clone(),
            queued: Vec::new(),
        };
        let host = HeadlessA11y::new(App::new(
            Box::new(Column::new().push(widget)),
            Theme::light(),
        ));
        let elem = host.element(sec_id);

        assert_str(elem, c"accessibilityRole", "AXTextField");
        assert_str(elem, c"accessibilitySubrole", "AXSecureTextField");
        assert!(msg_bool(elem, c"isAccessibilityProtectedContent"));
        assert!(msg_id(elem, c"accessibilityValue").is_null());
        assert!(!msg_selector_allowed(elem, c"accessibilityValue"));
        assert_str(elem, c"accessibilityHelp", "7 characters");

        let actions = read_array(msg_id(elem, c"accessibilityCustomActions"));
        assert_eq!(actions.len(), 1);
        assert_str(actions[0], c"name", "Read character count");
        assert!(msg_bool_1_id(elem, c"ofwPerformCustomAction:", actions[0]));
        assert_eq!(read_backs.get(), 1);
    }

    fn effect_batch_routes_announcement_to_host() {
        let mut rec = AnnounceRecorder(Vec::new());
        let batch = EffectBatch::new(
            true,
            vec![AppEffect::Announce(Announcement::polite("7 chars"))],
        );
        run_effect_batch(&mut rec, batch);
        assert_eq!(rec.0, vec![("7 chars".to_string(), Priority::Polite)]);
    }

    fn ambiguous_duplicate_id_lock_tears_down_elements_and_empties_canvas() {
        let dup = NodeId::next();
        let mut host = press_host(dup, Rc::new(Cell::new(0)));
        let old_elem = retain_obj(host.element(dup));
        assert!(!old_elem.is_null());
        assert_eq!(host.element_count(), 1);

        let bad = Row::new()
            .push(PressWidget {
                id: dup,
                presses: Rc::new(Cell::new(0)),
            })
            .push(PressWidget {
                id: dup,
                presses: Rc::new(Cell::new(0)),
            });
        host.with_app(|app| {
            let _ = app.set_root(Box::new(bad));
        });
        assert!(host.with_app(|app| app.is_locked()));
        host.sync();

        assert_eq!(host.element_count(), 0);
        assert!(read_array(msg_id(host.view(), c"accessibilityChildren")).is_empty());
        assert!(msg_id(host.view(), c"accessibilityFocusedUIElement").is_null());
        assert_eq!(msg_hit_test(host.view(), Point2 { x: 10.0, y: 588.0 }), NIL);
        assert!(!msg_bool(old_elem, c"isAccessibilityElement"));
        assert!(msg_id(old_elem, c"accessibilityRole").is_null());
        release_obj(old_elem);
    }

    fn appkit_entry_points_expose_role_description_frame_and_read_only_attrs() {
        let btn_id = NodeId::next();
        let host = press_host(btn_id, Rc::new(Cell::new(0)));
        let elem = host.element(btn_id);

        let names = ax_attr_names(elem);
        for expected in ["AXRoleDescription", "AXFrame", "AXPosition", "AXSize"] {
            assert!(
                names.iter().any(|n| n == expected),
                "missing {expected}: {names:?}"
            );
        }
        let desc = ax_str_attr(elem, c"AXRoleDescription");
        assert!(desc.as_deref().is_some_and(|s| !s.is_empty()));
        assert!(!ax_is_settable(elem, c"AXRole"));
        assert!(!ax_is_settable(elem, c"AXValue"));
        assert!(!ax_is_settable(elem, c"AXTitle"));
        assert!(!ax_is_settable(elem, c"AXExpanded"));
        assert!(ax_is_settable(elem, c"AXFocused"));
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "pointer_identity_survives_relayout_and_appkit_recognizes_element",
            pointer_identity_survives_relayout_and_appkit_recognizes_element,
        ),
        (
            "destroyed_element_fails_closed_and_releases_node_id",
            destroyed_element_fails_closed_and_releases_node_id,
        ),
        (
            "press_action_canvas_queries_and_hit_test_work_on_offscreen_view",
            press_action_canvas_queries_and_hit_test_work_on_offscreen_view,
        ),
        (
            "secure_field_hides_value_marks_protected_and_runs_read_back",
            secure_field_hides_value_marks_protected_and_runs_read_back,
        ),
        (
            "effect_batch_routes_announcement_to_host",
            effect_batch_routes_announcement_to_host,
        ),
        (
            "ambiguous_duplicate_id_lock_tears_down_elements_and_empties_canvas",
            ambiguous_duplicate_id_lock_tears_down_elements_and_empties_canvas,
        ),
        (
            "appkit_entry_points_expose_role_description_frame_and_read_only_attrs",
            appkit_entry_points_expose_role_description_frame_and_read_only_attrs,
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
