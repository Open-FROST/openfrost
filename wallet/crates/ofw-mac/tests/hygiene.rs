//! These tests verify finite geometry sanitization, scale clamping and drag button filtering.

use ofw_mac::effects::{run_effects, EffectHost};
use ofw_mac::events::{
    cursor_selector_name, initial_window_size, is_control_only, sanitize_backing_scale,
    sanitize_min_window_size, translate_other_mouse_drag, translate_scroll_deltas,
    view_point_to_logical, viewport_resize,
};
use ofw_mac::menu::MacMenuItem;
use ofw_mac::text_input::{first_rect_from_snapshot, Utf16Range};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Cursor,
    Event, EventCx, Handled, LayoutCx, MenuEntry, MenuSpec, Mods, NodeId, PaintCx, Point, Rect,
    Role, Size, States, TextInfo, Theme, Widget,
};

#[test]
fn scroll_deltas_and_backing_scale_check_finiteness_after_f32_cast() {
    assert_eq!(
        translate_scroll_deltas(f64::MAX, -f64::MAX, true),
        (0.0, 0.0)
    );
    assert_eq!(translate_scroll_deltas(1e38, -1e38, false), (0.0, 0.0));
    assert_eq!(sanitize_backing_scale(f64::MAX), 1.0);
    assert_eq!(
        viewport_resize(f64::MAX, f64::MAX, f64::MAX),
        (Size::ZERO, 1.0)
    );
    assert_eq!(
        view_point_to_logical(f64::MAX, f64::MAX, 600.0, true),
        Point::ZERO
    );
}

#[test]
fn min_window_size_sanitizes_non_finite_and_non_positive_sides() {
    assert_eq!(
        sanitize_min_window_size(Size::new(f32::INFINITY, 240.0)),
        Size::new(1.0, 240.0)
    );
    assert_eq!(
        sanitize_min_window_size(Size::new(f32::NAN, -10.0)),
        Size::new(1.0, 1.0)
    );
    assert_eq!(
        sanitize_min_window_size(Size::new(320.0, 200.0)),
        Size::new(320.0, 200.0)
    );
    assert_eq!(
        initial_window_size(Size::new(400.0, 300.0), Size::new(f32::INFINITY, 240.0)),
        Size::new(400.0, 300.0)
    );
}

#[test]
fn backing_scale_clamps_extreme_finite_values_so_resize_stays_settled() {
    assert_eq!(sanitize_backing_scale(1e30), 8.0);
    assert_eq!(sanitize_backing_scale(0.05), 0.25);
    assert_eq!(sanitize_backing_scale(f64::NAN), 1.0);
    assert_eq!(sanitize_backing_scale(2.0), 2.0);

    let mut app = App::new(Box::new(Column::new()), Theme::light());
    let (size, factor) = viewport_resize(640.0, 480.0, 1e30);
    app.resize(size, factor);
    assert_eq!(app.scale(), factor);
}

struct BoundsField {
    id: NodeId,
    bounds: Vec<Rect>,
}

impl Widget for BoundsField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 24.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "Field",
            Rect::new(12.0, 16.0, 120.0, 24.0),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.text = Some(TextInfo {
            value: "ab".into(),
            selection: (0, 0),
            caret: 0,
            marked_range: None,
            char_bounds: self.bounds.clone(),
            attributes: Vec::new(),
        });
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

#[test]
fn ime_rect_union_falls_back_when_edges_or_span_overflow_to_infinity() {
    let fallback = Rect::new(12.0, 16.0, 120.0, 24.0);
    for bounds in [
        vec![
            Rect::new(f32::MAX, 0.0, f32::MAX, 16.0),
            Rect::new(f32::MAX, 0.0, f32::MAX, 16.0),
        ],
        vec![
            Rect::new(-f32::MAX, 0.0, 10.0, 16.0),
            Rect::new(f32::MAX - 20.0, 0.0, 10.0, 16.0),
        ],
    ] {
        let id = NodeId::next();
        let mut app = App::new(Box::new(BoundsField { id, bounds }), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        let (rect, actual) = first_rect_from_snapshot(&app.a11y_snapshot(), Utf16Range::new(0, 2));
        assert!(rect.origin().is_finite() && rect.size().is_finite());
        assert_eq!((rect, actual), (fallback, Utf16Range::new(0, 2)));
    }
}

struct MenuCoordHost(Vec<Point>);

impl EffectHost for MenuCoordHost {
    fn is_secure_focus(&self) -> bool {
        false
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, _text: &str) {}
    fn popup_context_menu(&mut self, _items: &[MacMenuItem], at: Point) -> bool {
        self.0.push(at);
        true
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

#[test]
fn context_menu_rejects_non_finite_coordinates_before_popup() {
    let spec = MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Copy".into(),
            key: None,
            enabled: true,
        }],
    };
    let fx = [
        Point::new(f32::NAN, 10.0),
        Point::new(10.0, f32::INFINITY),
        Point::new(f32::NEG_INFINITY, 10.0),
        Point::new(24.0, 32.0),
    ]
    .into_iter()
    .map(|at| AppEffect::ShowMenu {
        opener: None,
        spec: spec.clone(),
        at,
    })
    .collect();
    let mut host = MenuCoordHost(Vec::new());
    run_effects(&mut host, fx);
    assert_eq!(host.0, vec![Point::new(24.0, 32.0)]);
}

#[test]
fn mouse_buttons_above_two_are_ignored_on_drags() {
    let at = Point::new(40.0, 50.0);
    assert_eq!(
        translate_other_mouse_drag(2, at, Mods::NONE),
        Some(Event::MouseMove {
            at,
            mods: Mods::NONE
        })
    );
    assert_eq!(translate_other_mouse_drag(3, at, Mods::NONE), None);
    assert_eq!(translate_other_mouse_drag(4, at, Mods::NONE), None);
    assert_eq!(translate_other_mouse_drag(-1, at, Mods::NONE), None);
}

#[test]
fn control_text_and_cursor_selectors_translate_safely() {
    assert!(is_control_only("") && is_control_only("\r\n\t\x1b"));
    assert!(!is_control_only("a") && !is_control_only(" "));
    assert_eq!(cursor_selector_name(Cursor::Default), "arrowCursor");
    assert_eq!(cursor_selector_name(Cursor::Pointer), "pointingHandCursor");
    assert_eq!(cursor_selector_name(Cursor::Text), "IBeamCursor");
    assert_eq!(
        cursor_selector_name(Cursor::ResizeCol),
        "resizeLeftRightCursor"
    );
    assert_eq!(
        cursor_selector_name(Cursor::NotAllowed),
        "operationNotAllowedCursor"
    );
}
