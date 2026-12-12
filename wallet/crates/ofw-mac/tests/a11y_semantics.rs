//! Regression tests for Commit 3 AX custom action ids, dialogs, modal hierarchy and tables.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::common::a11y_iso_widgets::{GroupWrap, ModalToggle};
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{
        msg_bool_1_id, msg_hit_test, msg_id, msg_rect, msg_selector_allowed, read_array,
        release_obj, retain_obj, Point2,
    };
    use super::common::a11y_sem_widgets::{DupCustomWidget, EmptyStatusTable, LeafListWidget};
    use super::common::a11y_text_mock::make_thousand_row_table;
    use super::common::a11y_widgets::PressWidget;
    use ofw_mac::a11y::map::ns_role;
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_ui::{App, Column, NodeId, Role, Size, Theme};

    fn duplicate_custom_action_labels_dispatch_stable_ids_and_reject_stale() {
        let (id, include_second) = (NodeId::next(), Rc::new(Cell::new(true)));
        let log = Rc::new(RefCell::new(Vec::new()));
        let w = DupCustomWidget {
            id,
            include_second: include_second.clone(),
            log: log.clone(),
        };
        let mut host = HeadlessA11y::new(App::new(Box::new(Column::new().push(w)), Theme::light()));
        let elem = host.element(id);
        let actions = read_array(msg_id(elem, c"accessibilityCustomActions"));
        assert_eq!(actions.len(), 2);
        let second = retain_obj(actions[1]);
        assert!(msg_bool_1_id(elem, c"ofwPerformCustomAction:", second));
        assert_eq!(*log.borrow(), vec!["edit_b"]);

        include_second.set(false);
        host.with_app(|a| a.resize(Size::new(610.0, 400.0), 1.0));
        host.sync();
        assert!(!msg_bool_1_id(elem, c"ofwPerformCustomAction:", second));
        assert_eq!(*log.borrow(), vec!["edit_b"]);
        release_obj(second);
    }

    fn dialogs_map_to_group_subroles_not_nested_windows() {
        assert_eq!(ns_role(Role::Dialog), ("AXGroup", Some("AXDialog")));
        assert_eq!(
            ns_role(Role::AlertDialog),
            ("AXGroup", Some("AXSystemDialog"))
        );
    }

    fn rect_center(f: super::common::a11y_objc::Rect2) -> Point2 {
        Point2 {
            x: f.origin.x + f.size.width * 0.5,
            y: f.origin.y + f.size.height * 0.5,
        }
    }

    fn modal_owned_host(owned_id: NodeId, modal_id: NodeId) -> HeadlessA11y {
        let btn = PressWidget {
            id: owned_id,
            presses: Rc::new(Cell::new(0)),
        };
        let grp = GroupWrap {
            id: NodeId::next(),
            child: Box::new(btn),
        };
        let modal = ModalToggle {
            id: modal_id,
            open: Rc::new(Cell::new(true)),
            owns: Some(owned_id),
        };
        HeadlessA11y::new(App::new(
            Box::new(Column::new().push(grp).push(modal)),
            Theme::light(),
        ))
    }

    fn modal_owned_child_appears_in_modal_children_and_hit_test() {
        let (owned_id, modal_id) = (NodeId::next(), NodeId::next());
        let host = modal_owned_host(owned_id, modal_id);
        let (owned, modal_elem) = (host.element(owned_id), host.element(modal_id));
        assert_eq!(msg_id(owned, c"accessibilityParent"), modal_elem);
        assert_eq!(
            read_array(msg_id(modal_elem, c"accessibilityChildren")),
            vec![owned]
        );
        let pt = rect_center(msg_rect(owned, c"accessibilityFrame"));
        assert_eq!(msg_hit_test(host.view(), pt), owned);
    }

    fn table_suppresses_columns_alias_and_excludes_status_rows() {
        let tid = NodeId::next();
        let host = HeadlessA11y::new(App::new(
            Box::new(make_thousand_row_table(tid)),
            Theme::light(),
        ));
        let tbl = host.element(tid);
        assert!(!msg_selector_allowed(tbl, c"accessibilityColumns"));
        assert!(!msg_selector_allowed(tbl, c"accessibilityVisibleColumns"));
        assert!(msg_selector_allowed(
            tbl,
            c"accessibilityColumnHeaderUIElements"
        ));
        drop(host);

        let (etid, srid, stid) = (NodeId::next(), NodeId::next(), NodeId::next());
        let empty = EmptyStatusTable {
            table_id: etid,
            status_row_id: srid,
            status_text_id: stid,
        };
        let host2 = HeadlessA11y::new(App::new(Box::new(empty), Theme::light()));
        assert!(read_array(msg_id(host2.element(etid), c"accessibilityRows")).is_empty());
    }

    fn leaf_list_item_appears_in_visible_rows_and_selected_children() {
        let (lid, iid) = (NodeId::next(), NodeId::next());
        let list_w = LeafListWidget {
            list_id: lid,
            item_id: iid,
        };
        let host = HeadlessA11y::new(App::new(Box::new(list_w), Theme::light()));
        let (list, item) = (host.element(lid), host.element(iid));
        assert_eq!(
            read_array(msg_id(list, c"accessibilityVisibleRows")),
            vec![item]
        );
        assert_eq!(
            read_array(msg_id(list, c"accessibilitySelectedChildren")),
            vec![item]
        );
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "duplicate_custom_action_labels_dispatch_stable_ids_and_reject_stale",
            duplicate_custom_action_labels_dispatch_stable_ids_and_reject_stale,
        ),
        (
            "dialogs_map_to_group_subroles_not_nested_windows",
            dialogs_map_to_group_subroles_not_nested_windows,
        ),
        (
            "modal_owned_child_appears_in_modal_children_and_hit_test",
            modal_owned_child_appears_in_modal_children_and_hit_test,
        ),
        (
            "table_suppresses_columns_alias_and_excludes_status_rows",
            table_suppresses_columns_alias_and_excludes_status_rows,
        ),
        (
            "leaf_list_item_appears_in_visible_rows_and_selected_children",
            leaf_list_item_appears_in_visible_rows_and_selected_children,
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
