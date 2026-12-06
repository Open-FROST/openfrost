//! These tests verify the pure translation layer of `ofw-mac` without opening a window.

use ofw_mac::events::{
    clamp_click_count, cursor_selector_name, drain_a11y_destroyed, initial_window_size,
    is_control_only, key_to_equivalent, mods_to_flags, sanitize_backing_scale, translate_key,
    translate_key_event, translate_mods, translate_mouse_button, translate_scroll_deltas,
    view_point_to_logical, viewport_resize, MOD_ALT, MOD_CMD, MOD_CTRL, MOD_SHIFT, VK_BACKSPACE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6,
    VK_F7, VK_F8, VK_F9, VK_FORWARD_DELETE, VK_HOME, VK_KEYPAD_ENTER, VK_LEFT, VK_MENU,
    VK_PAGE_DOWN, VK_PAGE_UP, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};
use ofw_ui::{
    A11yKey, App, Cursor, Event, Key, Mods, MouseButton, NodeIdMap, Point, Rect, Role, Row, Size,
    Theme,
};

#[test]
fn tab_keycode_48_with_shift_maps_to_tab_and_shift() {
    let ev = translate_key_event(48, Some("\u{19}"), MOD_SHIFT, true);
    assert_eq!(
        ev,
        Some(Event::Key {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ctrl: false,
                alt: false,
                cmd: false,
            },
            down: true,
        })
    );
    assert_eq!(translate_key(VK_TAB, None), Some(Key::Tab));
}

#[test]
fn command_modifier_flag_maps_to_cmd_and_round_trips() {
    let cmd_only = translate_mods(MOD_CMD);
    assert_eq!(
        cmd_only,
        Mods {
            shift: false,
            ctrl: false,
            alt: false,
            cmd: true,
        }
    );
    assert_eq!(mods_to_flags(cmd_only), MOD_CMD);

    let all_flags = MOD_SHIFT | MOD_CTRL | MOD_ALT | MOD_CMD;
    let all = translate_mods(all_flags | (1 << 16) | (1 << 23));
    assert_eq!(
        all,
        Mods {
            shift: true,
            ctrl: true,
            alt: true,
            cmd: true,
        }
    );
    assert_eq!(mods_to_flags(all), all_flags);
    assert_eq!(translate_mods(0), Mods::NONE);
    assert_eq!(mods_to_flags(Mods::NONE), 0);
}

#[test]
fn view_point_in_flipped_and_unflipped_coordinates_maps_at_2x() {
    // AppKit view points stay in logical points on a 2x Retina display.
    let (size, scale) = viewport_resize(900.0, 600.0, 2.0);
    assert_eq!(size, Size::new(900.0, 600.0));
    assert_eq!(scale, 2.0);

    let flipped = view_point_to_logical(120.5, 44.25, f64::from(size.h), true);
    assert_eq!(flipped, Point::new(120.5, 44.25));

    let unflipped = view_point_to_logical(120.5, 555.75, f64::from(size.h), false);
    assert_eq!(unflipped, Point::new(120.5, 44.25));

    let mut app = App::new(Box::new(Row::new()), Theme::light());
    app.resize(size, scale);
    let canvas = app.render();
    assert_eq!((canvas.width(), canvas.height()), (1800, 1200));

    let device = Rect::new(flipped.x, flipped.y, 10.0, 10.0).to_device(scale);
    assert_eq!((device.x, device.y), (241.0, 89.0));
}

#[test]
fn special_and_function_keycodes_translate_to_expected_keys() {
    let cases = [
        (VK_RETURN, Key::Enter),
        (VK_KEYPAD_ENTER, Key::Enter),
        (VK_TAB, Key::Tab),
        (VK_SPACE, Key::Space),
        (VK_BACKSPACE, Key::Backspace),
        (VK_ESCAPE, Key::Escape),
        (VK_FORWARD_DELETE, Key::Delete),
        (VK_LEFT, Key::Left),
        (VK_RIGHT, Key::Right),
        (VK_UP, Key::Up),
        (VK_DOWN, Key::Down),
        (VK_HOME, Key::Home),
        (VK_END, Key::End),
        (VK_PAGE_UP, Key::PageUp),
        (VK_PAGE_DOWN, Key::PageDown),
        (VK_MENU, Key::Menu),
        (VK_F1, Key::F1),
        (VK_F2, Key::F2),
        (VK_F3, Key::F3),
        (VK_F4, Key::F4),
        (VK_F5, Key::F5),
        (VK_F6, Key::F6),
        (VK_F7, Key::F7),
        (VK_F8, Key::F8),
        (VK_F9, Key::F9),
        (VK_F10, Key::F10),
        (VK_F11, Key::F11),
        (VK_F12, Key::F12),
    ];
    for (code, expected) in cases {
        assert_eq!(translate_key(code, None), Some(expected));
    }
}

#[test]
fn character_keys_prefer_layout_text_and_fall_back_to_ansi_codes() {
    // QWERTZ puts 'y' on physical key 0x06 (ANSI Z).
    assert_eq!(translate_key(0x06, Some("y")), Some(Key::Char('y')));
    assert_eq!(translate_key(0x08, Some("C")), Some(Key::Char('c')));
    assert_eq!(translate_key(0x08, None), Some(Key::Char('c')));
    assert_eq!(translate_key(0x2B, None), Some(Key::Char(',')));
    // Apple private-use function characters fall back to the virtual key code.
    assert_eq!(translate_key(0x00, Some("\u{F704}")), Some(Key::Char('a')));
    // Pure modifier keys produce no logical key.
    assert_eq!(translate_key(0x37, None), None);
}

#[test]
fn key_equivalents_map_characters_and_special_keys() {
    assert_eq!(key_to_equivalent(Key::Char('q')).as_deref(), Some("q"));
    assert_eq!(key_to_equivalent(Key::Char(',')).as_deref(), Some(","));
    assert_eq!(key_to_equivalent(Key::Enter).as_deref(), Some("\r"));
    assert_eq!(key_to_equivalent(Key::Tab).as_deref(), Some("\t"));
    assert_eq!(key_to_equivalent(Key::Escape).as_deref(), Some("\u{1b}"));
    assert_eq!(key_to_equivalent(Key::F1).as_deref(), Some("\u{F704}"));
    assert_eq!(key_to_equivalent(Key::Menu), None);
}

#[test]
fn mouse_buttons_clicks_scroll_and_scales_sanitize_safely() {
    assert_eq!(translate_mouse_button(0), Some(MouseButton::Left));
    assert_eq!(translate_mouse_button(1), Some(MouseButton::Right));
    assert_eq!(translate_mouse_button(2), Some(MouseButton::Middle));
    assert_eq!(translate_mouse_button(3), None);

    assert_eq!(clamp_click_count(-2), 1);
    assert_eq!(clamp_click_count(0), 1);
    assert_eq!(clamp_click_count(2), 2);
    assert_eq!(clamp_click_count(999), 255);

    assert_eq!(translate_scroll_deltas(3.5, -12.0, true), (3.5, -12.0));
    assert_eq!(translate_scroll_deltas(1.0, -2.0, false), (24.0, -48.0));
    assert_eq!(
        translate_scroll_deltas(f64::NAN, f64::INFINITY, true),
        (0.0, 0.0)
    );

    assert_eq!(sanitize_backing_scale(2.0), 2.0);
    assert_eq!(sanitize_backing_scale(0.0), 1.0);
    assert_eq!(sanitize_backing_scale(-1.0), 1.0);
    assert_eq!(sanitize_backing_scale(f64::NAN), 1.0);
    assert_eq!(
        view_point_to_logical(f64::NAN, f64::INFINITY, 600.0, false),
        Point::ZERO
    );

    assert_eq!(
        initial_window_size(Size::new(300.0, 200.0), Size::new(400.0, 320.0)),
        Size::new(400.0, 320.0)
    );
    assert_eq!(
        initial_window_size(Size::new(900.0, 600.0), Size::new(400.0, 320.0)),
        Size::new(900.0, 600.0)
    );
    assert_eq!(
        initial_window_size(Size::new(f32::NAN, -5.0), Size::new(0.0, -1.0)),
        Size::new(1.0, 1.0)
    );

    assert!(is_control_only(""));
    assert!(is_control_only("\r\n\t\x1b"));
    assert!(!is_control_only("a"));
    assert!(!is_control_only(" "));
}

#[test]
fn cursors_map_to_expected_appkit_selectors() {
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

#[test]
fn frame_drain_clears_pending_a11y_events_and_releases_destroyed_ids() {
    let mut ids = NodeIdMap::new();
    let panel_key = A11yKey::widget("panel");
    let panel_id = ids.id_for_key(panel_key.clone());
    let root = Row::new().with_id(panel_id).with_a11y(Role::Group, "Panel");
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    let _ = app.set_root(Box::new(Row::new()));
    assert!(!app.a11y_snapshot().events.is_empty());

    let released = drain_a11y_destroyed(&mut app);
    assert_eq!(released, 1);
    assert!(app.a11y_snapshot().events.is_empty());
    // Releasing the retired id lets the same persistent key reclaim its original id.
    assert_eq!(app.id_for_key(panel_key), panel_id);
}
