//! These tests verify the pure translation layer of `ofw-mac` without opening a window.

use ofw_mac::events::*;
use ofw_mac::menu::*;
use ofw_ui::{
    App, Event, Key, MenuEntry, MenuSpec, Mods, MouseButton, Point, Rect, Row, Size, Theme,
};

const CMD: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: false,
    cmd: true,
};

fn key_down(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

#[test]
fn tab_keycode_48_with_shift_maps_to_tab_and_shift() {
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    assert_eq!(
        translate_key_event(48, Some("\u{19}"), MOD_SHIFT, true),
        Some(key_down(Key::Tab, shift))
    );
    assert_eq!(translate_key(VK_TAB, None), Some(Key::Tab));
}

#[test]
fn command_modifier_flag_maps_to_cmd_and_round_trips() {
    let cmd_only = translate_mods(MOD_CMD);
    assert_eq!(cmd_only, CMD);
    assert_eq!(mods_to_flags(cmd_only), MOD_CMD);

    let all_flags = MOD_SHIFT | MOD_CTRL | MOD_ALT | MOD_CMD;
    let all = translate_mods(all_flags | (1 << 16) | (1 << 23));
    assert!(all.shift && all.ctrl && all.alt && all.cmd);
    assert_eq!(mods_to_flags(all), all_flags);
    assert_eq!(translate_mods(0), Mods::NONE);
    assert_eq!(mods_to_flags(Mods::NONE), 0);
}

#[test]
fn view_point_in_flipped_and_unflipped_coordinates_maps_at_2x() {
    let (size, scale) = viewport_resize(900.0, 600.0, 2.0);
    assert_eq!((size, scale), (Size::new(900.0, 600.0), 2.0));
    let flipped = view_point_to_logical(120.5, 44.25, f64::from(size.h), true);
    let unflipped = view_point_to_logical(120.5, 555.75, f64::from(size.h), false);
    assert_eq!(flipped, Point::new(120.5, 44.25));
    assert_eq!(unflipped, flipped);

    let mut app = App::new(Box::new(Row::new()), Theme::light());
    app.resize(size, scale);
    let canvas = app.render();
    assert_eq!((canvas.width(), canvas.height()), (1800, 1200));
    let device = Rect::new(flipped.x, flipped.y, 10.0, 10.0).to_device(scale);
    assert_eq!((device.x, device.y), (241.0, 89.0));
}

#[test]
fn navigation_and_editing_keycodes_translate_to_expected_keys() {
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
    ];
    for (code, expected) in cases {
        assert_eq!(translate_key(code, None), Some(expected));
    }
}

#[test]
fn function_keycodes_translate_to_f1_through_f12() {
    let cases = [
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
fn character_keys_and_equivalents_translate_cleanly() {
    assert_eq!(translate_key(0x06, Some("y")), Some(Key::Char('y')));
    assert_eq!(translate_key(0x08, Some("C")), Some(Key::Char('c')));
    assert_eq!(translate_key(0x08, None), Some(Key::Char('c')));
    assert_eq!(translate_key(0x2B, None), Some(Key::Char(',')));
    assert_eq!(translate_key(0x00, Some("\u{F704}")), Some(Key::Char('a')));
    assert_eq!(translate_key(0x08, Some("с")), Some(Key::Char('c')));
    assert_eq!(translate_key(0x00, Some("å")), Some(Key::Char('a')));
    assert_eq!(translate_key(0x0A, Some("§")), Some(Key::Char('§')));
    assert_eq!(translate_key(0x37, None), None);

    assert_eq!(key_to_equivalent(Key::Char('q')).as_deref(), Some("q"));
    assert_eq!(key_to_equivalent(Key::Char(',')).as_deref(), Some(","));
    assert_eq!(key_to_equivalent(Key::Enter).as_deref(), Some("\r"));
    assert_eq!(key_to_equivalent(Key::Tab).as_deref(), Some("\t"));
    assert_eq!(key_to_equivalent(Key::Escape).as_deref(), Some("\u{1b}"));
    assert_eq!(key_to_equivalent(Key::F1).as_deref(), Some("\u{F704}"));
    assert_eq!(key_to_equivalent(Key::Menu), None);
}

#[test]
fn mouse_buttons_clicks_and_scroll_deltas_sanitize_safely() {
    assert_eq!(translate_mouse_button(0), Some(MouseButton::Left));
    assert_eq!(translate_mouse_button(1), Some(MouseButton::Right));
    assert_eq!(translate_mouse_button(2), Some(MouseButton::Middle));
    assert_eq!(translate_mouse_button(3), None);
    assert_eq!(clamp_click_count(-2), 1);
    assert_eq!(clamp_click_count(0), 1);
    assert_eq!(clamp_click_count(999), 255);
    assert_eq!(translate_scroll_deltas(3.5, -12.0, true), (3.5, -12.0));
    assert_eq!(translate_scroll_deltas(1.0, -2.0, false), (24.0, -48.0));
    assert_eq!(
        translate_scroll_deltas(f64::NAN, f64::INFINITY, true),
        (0.0, 0.0)
    );
}

#[test]
fn scale_and_window_size_helpers_clamp_safely() {
    assert_eq!(sanitize_backing_scale(2.0), 2.0);
    assert_eq!(sanitize_backing_scale(0.0), 1.0);
    assert_eq!(sanitize_backing_scale(f64::NAN), 1.0);
    assert_eq!(
        view_point_to_logical(f64::NAN, f64::INFINITY, 600.0, false),
        Point::ZERO
    );
    let min = Size::new(400.0, 320.0);
    assert_eq!(initial_window_size(Size::new(300.0, 200.0), min), min);
    assert_eq!(
        initial_window_size(Size::new(900.0, 600.0), min),
        Size::new(900.0, 600.0)
    );
    assert_eq!(
        initial_window_size(Size::new(f32::NAN, -5.0), Size::ZERO),
        Size::new(1.0, 1.0)
    );
}

fn action_for(items: &[MacMenuItem], key_eq: &str, mask: u64) -> Option<MenuAction> {
    items.iter().find_map(|item| match item {
        MacMenuItem::Action {
            key_equivalent,
            modifier_mask,
            action,
            ..
        } if key_equivalent == key_eq && *modifier_mask == mask => Some(*action),
        MacMenuItem::Submenu { items: sub, .. } => action_for(sub, key_eq, mask),
        _ => None,
    })
}

#[test]
fn default_menu_bar_contains_six_menus_and_standard_shortcuts() {
    let built = default_menu_bar("OpenFROST Wallet");
    let titles: Vec<&str> = built
        .iter()
        .filter_map(|i| match i {
            MacMenuItem::Submenu { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        vec!["OpenFROST Wallet", "File", "Edit", "View", "Window", "Help"]
    );
    assert_eq!(
        action_for(&built, "q", MOD_CMD),
        Some(MenuAction::Standard(StandardAction::Quit))
    );
    assert_eq!(
        action_for(&built, "w", MOD_CMD),
        Some(MenuAction::Standard(StandardAction::CloseWindow))
    );
    assert!(action_for(&built, "c", MOD_CMD).is_some());
    assert!(action_for(&built, "v", MOD_CMD).is_some());
    assert!(action_for(&built, ",", MOD_CMD).is_some());
}

fn sample_menu_spec() -> MenuSpec {
    MenuSpec {
        items: vec![
            MenuEntry::CheckItem {
                id: 100,
                title: "Freeze".into(),
                key: Some((Key::Char('f'), CMD)),
                enabled: true,
                checked: true,
            },
            MenuEntry::RadioItem {
                id: 101,
                title: "Signet".into(),
                key: None,
                enabled: false,
                checked: false,
            },
            MenuEntry::Separator,
        ],
    }
}

#[test]
fn menu_spec_entries_translate_to_context_actions() {
    let items = translate_menu_spec(&sample_menu_spec());
    assert_eq!(items.len(), 3);
    assert!(matches!(
        &items[0],
        MacMenuItem::Action { action: MenuAction::Context(100), key_equivalent, modifier_mask, enabled: true, checked: true, .. }
            if key_equivalent == "f" && *modifier_mask == MOD_CMD
    ));
    assert!(matches!(
        &items[1],
        MacMenuItem::Action { action: MenuAction::Context(101), key_equivalent, modifier_mask: 0, enabled: false, checked: false, .. }
            if key_equivalent.is_empty()
    ));
    assert_eq!(items[2], MacMenuItem::Separator);
}

fn window_example_binary() -> std::path::PathBuf {
    let exe = std::env::current_exe().expect("test binary path resolves");
    let profile_dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("target profile directory exists");
    let mut cmd = std::process::Command::new(env!("CARGO"));
    cmd.args([
        "build",
        "--offline",
        "--locked",
        "-p",
        "ofw-mac",
        "--example",
        "window",
    ]);
    if profile_dir.file_name().is_some_and(|n| n == "release") {
        cmd.arg("--release");
    }
    let status = cmd.status().expect("cargo build runs");
    assert!(status.success(), "window example builds");
    profile_dir
        .join("examples")
        .join(format!("window{}", std::env::consts::EXE_SUFFIX))
}

#[test]
#[ignore = "opens a native macOS window for manual checks"]
fn opens_a_window() {
    let bin = window_example_binary();
    let mut child = std::process::Command::new(bin)
        .spawn()
        .expect("window example starts");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert!(child.try_wait().expect("child status reads").is_none());
    let _ = child.kill();
    let _ = child.wait();
}
