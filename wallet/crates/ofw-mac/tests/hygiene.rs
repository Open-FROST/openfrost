//! These tests verify `f32` overflow sanitization and mouse button filtering on drags.

use ofw_mac::events::{
    cursor_selector_name, is_control_only, sanitize_backing_scale, translate_other_mouse_drag,
    translate_scroll_deltas, view_point_to_logical, viewport_resize,
};
use ofw_ui::{Cursor, Event, Mods, Point, Size};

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
