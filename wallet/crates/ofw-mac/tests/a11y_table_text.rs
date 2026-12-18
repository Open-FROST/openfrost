//! Headless macOS `NSAccessibility` tests for virtualized tables and UTF-16 text ranges.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::common::a11y_main::run_main_thread_tests;
    use super::common::a11y_objc::{
        msg_bool, msg_cell, msg_frame_for_range, msg_id, msg_id_range, msg_isize, msg_isize_1,
        msg_range, msg_range_for_pos, msg_selector_allowed, msg_set_range, msg_str, read_array,
        read_str, Id, Point2, Range2, Rect2,
    };
    use super::common::a11y_text_mock::{make_thousand_row_table, TextMock};
    use super::common::a11y_widgets::SecureMock;
    use ofw_mac::a11y::HeadlessA11y;
    use ofw_mac::text_input::NS_NOT_FOUND;
    use ofw_ui::{A11yAction, App, Column, NodeId, Theme};

    const NOT_FOUND: Range2 = Range2 {
        location: NS_NOT_FOUND,
        length: 0,
    };

    const fn rng(location: usize, length: usize) -> Range2 {
        Range2 { location, length }
    }

    fn str_for(elem: Id, location: usize, length: usize) -> Option<String> {
        read_str(msg_id_range(
            elem,
            c"accessibilityStringForRange:",
            rng(location, length),
        ))
    }

    fn thousand_row_table_exposes_counts_headers_selection_and_sort() {
        let table_id = NodeId::next();
        let app = App::new(Box::new(make_thousand_row_table(table_id)), Theme::light());
        let host = HeadlessA11y::new(app);
        let tbl = host.element(table_id);

        assert_eq!(msg_isize(tbl, c"accessibilityRowCount"), 1000);
        assert_eq!(msg_isize(tbl, c"accessibilityColumnCount"), 2);
        assert!(!msg_id(tbl, c"accessibilityHeader").is_null());

        let headers = read_array(msg_id(tbl, c"accessibilityColumnHeaderUIElements"));
        assert_eq!(headers.len(), 2);
        assert_eq!(
            msg_str(headers[0], c"accessibilityLabel").as_deref(),
            Some("Name")
        );
        assert_eq!(msg_isize(headers[0], c"accessibilitySortDirection"), 0);
        assert!(msg_bool(headers[0], c"accessibilityPerformPress"));
        assert_eq!(msg_isize(headers[0], c"accessibilitySortDirection"), 1);
        assert!(msg_id(headers[0], c"accessibilityValue").is_null());
        assert!(!msg_selector_allowed(headers[0], c"accessibilityValue"));

        let rows = read_array(msg_id(tbl, c"accessibilityRows"));
        assert!(!rows.is_empty() && msg_bool(rows[0], c"accessibilityPerformPick"));
        let selected = read_array(msg_id(tbl, c"accessibilitySelectedRows"));
        assert_eq!(selected, vec![rows[0]]);
        assert!(msg_bool(rows[0], c"isAccessibilitySelected"));
    }

    fn table_cell_for_column_row_scrolls_and_materializes_row_500_on_demand() {
        let table_id = NodeId::next();
        let app = App::new(Box::new(make_thousand_row_table(table_id)), Theme::light());
        let host = HeadlessA11y::new(app);
        let tbl = host.element(table_id);

        let cell = msg_cell(tbl, 1, 500);
        assert!(!cell.is_null());
        assert_eq!(
            msg_str(cell, c"accessibilityRole").as_deref(),
            Some("AXCell")
        );
        assert_eq!(
            msg_str(cell, c"accessibilityValue").as_deref(),
            Some("Val-500")
        );
        assert_eq!(msg_range(cell, c"accessibilityRowIndexRange"), rng(500, 1));
        assert_eq!(msg_range(cell, c"accessibilityColumnIndexRange"), rng(1, 1));
        assert!(msg_cell(tbl, 1, 5000).is_null());
        assert!(msg_cell(tbl, -1, 0).is_null());
    }

    fn utf16_text_reads_bmp_currency_supplementary_emoji_and_lines() {
        let id = NodeId::next();
        let (mock, _) = TextMock::plain(id, "₿10😀\nz", false);
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(mock)), Theme::light()));
        let elem = host.element(id);

        assert_eq!(msg_isize(elem, c"accessibilityNumberOfCharacters"), 7);
        assert_eq!(str_for(elem, 0, 3).as_deref(), Some("₿10"));
        assert_eq!(str_for(elem, 3, 2).as_deref(), Some("😀"));
        assert_eq!(str_for(elem, 3, 1).as_deref(), Some("😀"));
        assert_eq!(str_for(elem, 4, 1).as_deref(), Some("😀"));
        assert!(str_for(elem, 99, 1).is_none());
        assert_eq!(msg_isize_1(elem, c"accessibilityLineForIndex:", 6), 1);
        assert_eq!(
            msg_range(elem, c"accessibilityVisibleCharacterRange"),
            rng(0, 7)
        );
    }

    fn utf16_text_selection_setter_maps_to_caret_and_selection_actions() {
        let id = NodeId::next();
        let (mock, log) = TextMock::plain(id, "₿10😀\nz", false);
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(mock)), Theme::light()));
        let elem = host.element(id);

        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(5, 0));
        assert_eq!(
            msg_range(elem, c"accessibilitySelectedTextRange"),
            rng(5, 0)
        );
        assert_eq!(msg_isize(elem, c"accessibilityInsertionPointLineNumber"), 0);

        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(1, 4));
        assert_eq!(
            msg_range(elem, c"accessibilitySelectedTextRange"),
            rng(1, 4)
        );
        assert_eq!(
            msg_str(elem, c"accessibilitySelectedText").as_deref(),
            Some("10😀")
        );
        assert_eq!(
            *log.borrow(),
            vec![A11yAction::SetCaret(4), A11yAction::SetSelection(1, 4)]
        );
    }

    fn selection_setter_keeps_composed_characters_whole() {
        let id = NodeId::next();
        let (mock, log) = TextMock::plain(id, "e\u{0301}x", false);
        let host = HeadlessA11y::new(App::new(Box::new(Column::new().push(mock)), Theme::light()));
        let elem = host.element(id);
        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(1, 0));
        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(1, 1));
        let want = vec![A11yAction::SetCaret(0), A11yAction::SetSelection(0, 2)];
        assert_eq!(*log.borrow(), want);
    }

    fn read_only_text_blocks_selection_setter() {
        let (ro_id, ed_id) = (NodeId::next(), NodeId::next());
        let (ro_mock, ro_log) = TextMock::plain(ro_id, "a😀b", true);
        let (ed_mock, _) = TextMock::plain(ed_id, "a😀b", false);
        let root = Column::new().push(ro_mock).push(ed_mock);
        let host = HeadlessA11y::new(App::new(Box::new(root), Theme::light()));
        let (ro, ed) = (host.element(ro_id), host.element(ed_id));

        assert!(msg_selector_allowed(ro, c"accessibilityNumberOfCharacters"));
        let set_sel = c"setAccessibilitySelectedTextRange:";
        assert!(!msg_selector_allowed(ro, set_sel));
        assert!(msg_selector_allowed(ed, set_sel));
        msg_set_range(ro, set_sel, rng(1, 2));
        assert!(ro_log.borrow().is_empty());
    }

    fn utf16_text_geometry_flips_offscreen_and_guards_oob_ranges() {
        let ro_id = NodeId::next();
        let (ro_mock, _) = TextMock::plain(ro_id, "a😀b", true);
        let host = HeadlessA11y::new(App::new(
            Box::new(Column::new().push(ro_mock)),
            Theme::light(),
        ));
        let ro = host.element(ro_id);

        let frame = msg_frame_for_range(ro, rng(1, 2));
        assert_eq!(frame.origin, Point2 { x: 20.0, y: 570.0 });
        assert_eq!(frame.size.width, 10.0);
        let center = Point2 {
            x: frame.origin.x + frame.size.width * 0.5,
            y: frame.origin.y + frame.size.height * 0.5,
        };
        assert_eq!(msg_range_for_pos(ro, center), rng(1, 2));
        assert_eq!(msg_frame_for_range(ro, rng(9999, 1)), Rect2::default());
        assert_eq!(
            msg_frame_for_range(ro, rng(usize::MAX, 0)),
            Rect2::default()
        );
    }

    fn secure_host(sec_id: NodeId) -> HeadlessA11y {
        let widget = SecureMock {
            id: sec_id,
            read_backs: Rc::new(Cell::new(0)),
            queued: Vec::new(),
        };
        HeadlessA11y::new(App::new(
            Box::new(Column::new().push(widget)),
            Theme::light(),
        ))
    }

    fn secure_text_field_blocks_text_selector_gating_and_counts() {
        let sec_id = NodeId::next();
        let host = secure_host(sec_id);
        let elem = host.element(sec_id);

        assert!(!msg_selector_allowed(
            elem,
            c"accessibilityNumberOfCharacters"
        ));
        assert!(!msg_selector_allowed(elem, c"accessibilityStringForRange:"));
        assert!(!msg_selector_allowed(
            elem,
            c"setAccessibilitySelectedTextRange:"
        ));
        assert_eq!(msg_isize(elem, c"accessibilityNumberOfCharacters"), 0);
        assert!(msg_id(elem, c"accessibilitySelectedText").is_null());
        assert_eq!(msg_isize(elem, c"accessibilityInsertionPointLineNumber"), 0);
        assert_eq!(msg_isize_1(elem, c"accessibilityLineForIndex:", 0), 0);
    }

    fn secure_text_field_returns_empty_ranges_strings_and_frames() {
        let sec_id = NodeId::next();
        let host = secure_host(sec_id);
        let elem = host.element(sec_id);

        assert_eq!(
            msg_range(elem, c"accessibilitySelectedTextRange"),
            NOT_FOUND
        );
        assert_eq!(
            msg_range(elem, c"accessibilityVisibleCharacterRange"),
            NOT_FOUND
        );
        assert!(str_for(elem, 0, 1).is_none());
        assert_eq!(
            msg_range_for_pos(elem, Point2 { x: 15.0, y: 585.0 }),
            NOT_FOUND
        );
        assert_eq!(msg_frame_for_range(elem, rng(0, 1)), Rect2::default());
        msg_set_range(elem, c"setAccessibilitySelectedTextRange:", rng(0, 1));
    }

    const TESTS: &[(&str, fn())] = &[
        (
            "thousand_row_table_exposes_counts_headers_selection_and_sort",
            thousand_row_table_exposes_counts_headers_selection_and_sort,
        ),
        (
            "table_cell_for_column_row_scrolls_and_materializes_row_500_on_demand",
            table_cell_for_column_row_scrolls_and_materializes_row_500_on_demand,
        ),
        (
            "utf16_text_reads_bmp_currency_supplementary_emoji_and_lines",
            utf16_text_reads_bmp_currency_supplementary_emoji_and_lines,
        ),
        (
            "utf16_text_selection_setter_maps_to_caret_and_selection_actions",
            utf16_text_selection_setter_maps_to_caret_and_selection_actions,
        ),
        (
            "selection_setter_keeps_composed_characters_whole",
            selection_setter_keeps_composed_characters_whole,
        ),
        (
            "read_only_text_blocks_selection_setter",
            read_only_text_blocks_selection_setter,
        ),
        (
            "utf16_text_geometry_flips_offscreen_and_guards_oob_ranges",
            utf16_text_geometry_flips_offscreen_and_guards_oob_ranges,
        ),
        (
            "secure_text_field_blocks_text_selector_gating_and_counts",
            secure_text_field_blocks_text_selector_gating_and_counts,
        ),
        (
            "secure_text_field_returns_empty_ranges_strings_and_frames",
            secure_text_field_returns_empty_ranges_strings_and_frames,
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
