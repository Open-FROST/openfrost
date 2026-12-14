//! Regression tests for Commit 3 AX control capabilities, modal ancestors and text geometry.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::common::a11y_ax::ax_is_settable;
    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{
        msg_bool, msg_bool_1_id, msg_frame_for_range, msg_id, msg_isize, msg_isize_1, msg_range,
        msg_range_for_pos, msg_selector_allowed, msg_set_range, msg_str, read_array, Point2,
        Range2, Rect2,
    };
    use super::common::a11y_sem_text::{
        msg_range_1_i, msg_set_id, ns_f64, ns_str, CapabilityWidget, ClippedTextWidget,
        ModalAncestorText, RangeSlider,
    };
    use super::common::a11y_text_mock::TextMock;
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::text_input::NS_NOT_FOUND;
    use ofw_ui::{A11yAction, App, Column, NodeId, Rect, Theme};

    const fn rng(location: usize, length: usize) -> Range2 {
        Range2 { location, length }
    }

    fn text_info_value_exposes_and_sets_text() {
        let id = NodeId::next();
        let (mock, log) = TextMock::plain(id, "abc", false);
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(mock)), Theme::light()));
        let elem = host.element(id);
        assert!(
            msg_selector_allowed(elem, c"accessibilityValue") && ax_is_settable(elem, c"AXValue")
        );
        assert_eq!(msg_str(elem, c"accessibilityValue").as_deref(), Some("abc"));
        msg_set_id(elem, c"setAccessibilityValue:", ns_str("xyz"));
        assert_eq!(msg_str(elem, c"accessibilityValue").as_deref(), Some("xyz"));
        assert_eq!(*log.borrow(), vec![A11yAction::SetText]);
    }

    fn radio_press_and_multiselect_row_toggle_work() {
        let (rid, row_id, log) = (
            NodeId::next(),
            NodeId::next(),
            Rc::new(RefCell::new(Vec::new())),
        );
        let cap = CapabilityWidget {
            radio_id: rid,
            row_id,
            log: log.clone(),
        };
        let host = HeadlessA11y::new(App::new(Box::new(cap), Theme::light()));
        let (radio, row) = (host.element(rid), host.element(row_id));
        assert!(msg_selector_allowed(radio, c"accessibilityPerformPress"));
        assert_eq!(
            msg_isize(msg_id(radio, c"accessibilityValue"), c"integerValue"),
            1
        );
        assert!(msg_bool(radio, c"accessibilityPerformPress"));
        let actions = read_array(msg_id(row, c"accessibilityCustomActions"));
        assert_eq!(actions.len(), 1);
        assert!(msg_bool_1_id(row, c"ofwPerformCustomAction:", actions[0]));
        assert_eq!(
            *log.borrow(),
            vec![(rid, A11yAction::Select), (row_id, A11yAction::Toggle)]
        );
    }

    fn modal_ancestor_blocks_writable_selection_and_value() {
        let (anc_id, modal_id) = (NodeId::next(), NodeId::next());
        let host = HeadlessA11y::new(App::new(
            Box::new(ModalAncestorText { anc_id, modal_id }),
            Theme::light(),
        ));
        let anc = host.element(anc_id);
        assert!(!msg_selector_allowed(
            anc,
            c"setAccessibilitySelectedTextRange:"
        ));
        assert!(!msg_selector_allowed(anc, c"setAccessibilityValue:"));
        assert!(!ax_is_settable(anc, c"AXSelectedTextRange"));
        assert!(!ax_is_settable(anc, c"AXValue"));
    }

    fn composed_grapheme_cluster_expands_for_position_and_index() {
        let id = NodeId::next();
        let w = ClippedTextWidget {
            id,
            text: "e\u{0301}x".into(),
            char_bounds: vec![
                Rect::new(10.0, 5.0, 10.0, 20.0),
                Rect::new(10.0, 5.0, 10.0, 20.0),
                Rect::new(20.0, 5.0, 10.0, 20.0),
            ],
            clip: None,
        };
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(w)), Theme::light()));
        let elem = host.element(id);
        let f = msg_frame_for_range(elem, rng(0, 1));
        let hit = Point2 {
            x: f.origin.x + 5.0,
            y: f.origin.y + 5.0,
        };
        assert_eq!(msg_range_for_pos(elem, hit), rng(0, 2));
        assert_eq!(
            msg_range_1_i(elem, c"accessibilityRangeForIndex:", 1),
            rng(0, 2)
        );
    }

    fn clipped_text_returns_empty_visible_range_and_rejects_hits() {
        let id = NodeId::next();
        let bounds = (0..5)
            .map(|i| Rect::new(100.0 + i as f32 * 10.0, 5.0, 10.0, 20.0))
            .collect();
        let w = ClippedTextWidget {
            id,
            text: "hello".into(),
            char_bounds: bounds,
            clip: Some(Rect::new(0.0, 0.0, 20.0, 30.0)),
        };
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(w)), Theme::light()));
        let elem = host.element(id);
        assert_eq!(
            msg_range(elem, c"accessibilityVisibleCharacterRange"),
            rng(0, 0)
        );
        let miss = msg_range_for_pos(elem, Point2 { x: 105.0, y: 585.0 });
        assert_eq!(miss, rng(NS_NOT_FOUND, 0));
    }

    fn empty_text_without_char_bounds_returns_zero_frame() {
        let id = NodeId::next();
        let empty = ClippedTextWidget {
            id,
            text: String::new(),
            char_bounds: Vec::new(),
            clip: None,
        };
        let host = HeadlessA11y::new(App::new(
            Box::new(Column::new().push(empty)),
            Theme::light(),
        ));
        assert_eq!(
            msg_frame_for_range(host.element(id), rng(0, 0)),
            Rect2::default()
        );
    }

    fn crlf_cr_lines_and_oob_selection_rejection_work() {
        let id = NodeId::next();
        let (mock, log) = TextMock::plain(id, "a\rb\r\nc", false);
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(mock)), Theme::light()));
        let elem = host.element(id);
        assert_eq!(msg_isize_1(elem, c"accessibilityLineForIndex:", 0), 0);
        assert_eq!(msg_isize_1(elem, c"accessibilityLineForIndex:", 2), 1);
        assert_eq!(msg_isize_1(elem, c"accessibilityLineForIndex:", 5), 2);
        assert_eq!(
            msg_range_1_i(elem, c"accessibilityRangeForLine:", 0),
            rng(0, 2)
        );
        assert_eq!(
            msg_range_1_i(elem, c"accessibilityRangeForLine:", 1),
            rng(2, 3)
        );
        assert_eq!(
            msg_range_1_i(elem, c"accessibilityRangeForLine:", 2),
            rng(5, 1)
        );
        for bad in [rng(999, 0), rng(2, 999), rng(2, usize::MAX), rng(6, 1)] {
            msg_set_range(elem, c"setAccessibilitySelectedTextRange:", bad);
        }
        assert!(log.borrow().is_empty());
        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(6, 0));
        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(5, 1));
        assert_eq!(log.borrow().len(), 2);
    }

    fn range_value_setter_rejects_numbers_outside_bounds() {
        let (id, log) = (NodeId::next(), Rc::new(RefCell::new(Vec::new())));
        let slider = RangeSlider {
            id,
            log: log.clone(),
        };
        let host = HeadlessA11y::new(App::new(
            Box::new(Column::new().push(slider)),
            Theme::light(),
        ));
        let elem = host.element(id);
        for bad in [150.0, -1.0, f64::NAN] {
            msg_set_id(elem, c"setAccessibilityValue:", ns_f64(bad));
        }
        assert!(log.borrow().is_empty());
        msg_set_id(elem, c"setAccessibilityValue:", ns_f64(75.0));
        assert_eq!(log.borrow().len(), 1);
    }

    fn caret_frames_clip_height_and_keep_the_right_edge() {
        let id = NodeId::next();
        let w = ClippedTextWidget {
            id,
            text: "ab".into(),
            char_bounds: vec![
                Rect::new(0.0, 0.0, 10.0, 20.0),
                Rect::new(10.0, 0.0, 10.0, 20.0),
            ],
            clip: Some(Rect::new(0.0, 0.0, 20.0, 10.0)),
        };
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(w)), Theme::light()));
        let elem = host.element(id);
        for caret in [rng(0, 0), rng(2, 0)] {
            let f = msg_frame_for_range(elem, caret);
            assert_eq!((f.size.width, f.size.height), (0.0, 10.0));
        }
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "text_info_value_exposes_and_sets_text",
            text_info_value_exposes_and_sets_text,
        ),
        (
            "radio_press_and_multiselect_row_toggle_work",
            radio_press_and_multiselect_row_toggle_work,
        ),
        (
            "modal_ancestor_blocks_writable_selection_and_value",
            modal_ancestor_blocks_writable_selection_and_value,
        ),
        (
            "composed_grapheme_cluster_expands_for_position_and_index",
            composed_grapheme_cluster_expands_for_position_and_index,
        ),
        (
            "clipped_text_returns_empty_visible_range_and_rejects_hits",
            clipped_text_returns_empty_visible_range_and_rejects_hits,
        ),
        (
            "empty_text_without_char_bounds_returns_zero_frame",
            empty_text_without_char_bounds_returns_zero_frame,
        ),
        (
            "crlf_cr_lines_and_oob_selection_rejection_work",
            crlf_cr_lines_and_oob_selection_rejection_work,
        ),
        (
            "range_value_setter_rejects_numbers_outside_bounds",
            range_value_setter_rejects_numbers_outside_bounds,
        ),
        (
            "caret_frames_clip_height_and_keep_the_right_edge",
            caret_frames_clip_height_and_keep_the_right_edge,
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
