//! This module translates macOS AppKit input values into platform-free `ofw-ui` types.

use ofw_ui::{wipe_string, A11yEvent, App, Cursor, Event, Key, Mods, MouseButton, Point, Size};

use crate::keycodes::{ANSI_CHARS, KEY_EQUIVALENTS, SPECIAL_KEYS};
pub use crate::keycodes::{
    VK_BACKSPACE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4,
    VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_FORWARD_DELETE, VK_HOME, VK_KEYPAD_ENTER, VK_LEFT,
    VK_MENU, VK_PAGE_DOWN, VK_PAGE_UP, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};

/// This flag matches `NSEventModifierFlagShift`.
pub const MOD_SHIFT: u64 = 1 << 17;
/// This flag matches `NSEventModifierFlagControl`.
pub const MOD_CTRL: u64 = 1 << 18;
/// This flag matches `NSEventModifierFlagOption`.
pub const MOD_ALT: u64 = 1 << 19;
/// This flag matches `NSEventModifierFlagCommand`.
pub const MOD_CMD: u64 = 1 << 20;

/// Logical point step applied to each line tick of a notched mouse wheel.
const LINE_SCROLL_POINTS: f64 = 24.0;
const DEFAULT_BACKING_SCALE: f32 = 1.0;
const MIN_BACKING_SCALE: f32 = 0.25;
const MAX_BACKING_SCALE: f32 = 8.0;
const MIN_WINDOW_SIDE: f32 = 1.0;
/// AppKit puts non-character function key scalars in this Private Use Area range.
const APPKIT_FUNCTION_KEY_START: u32 = 0xF700;
const APPKIT_FUNCTION_KEY_END: u32 = 0xF8FF;

/// `translate_mods` converts an AppKit `NSEventModifierFlags` bit mask into [`Mods`].
pub fn translate_mods(flags: u64) -> Mods {
    Mods {
        shift: (flags & MOD_SHIFT) != 0,
        ctrl: (flags & MOD_CTRL) != 0,
        alt: (flags & MOD_ALT) != 0,
        cmd: (flags & MOD_CMD) != 0,
    }
}

/// `mods_to_flags` converts [`Mods`] into an AppKit `NSEventModifierFlags` bit mask.
pub fn mods_to_flags(mods: Mods) -> u64 {
    let mut flags = 0;
    if mods.shift {
        flags |= MOD_SHIFT;
    }
    if mods.ctrl {
        flags |= MOD_CTRL;
    }
    if mods.alt {
        flags |= MOD_ALT;
    }
    if mods.cmd {
        flags |= MOD_CMD;
    }
    flags
}

/// `translate_key` converts a macOS virtual key code and optional unmodified text into a [`Key`].
pub fn translate_key(key_code: u16, chars_ignoring_mods: Option<&str>) -> Option<Key> {
    if let Some((_, key)) = SPECIAL_KEYS.iter().find(|(code, _)| *code == key_code) {
        return Some(*key);
    }
    let ch = chars_ignoring_mods.and_then(first_printable_key_char);
    if let Some(ascii) = ch.filter(char::is_ascii) {
        return Some(Key::char(ascii));
    }
    if let Some((_, ansi)) = ANSI_CHARS.iter().find(|(code, _)| *code == key_code) {
        return Some(Key::char(*ansi));
    }
    ch.map(Key::char)
}

fn first_printable_key_char(text: &str) -> Option<char> {
    let ch = text.chars().next()?;
    let scalar = ch as u32;
    let is_pua = (APPKIT_FUNCTION_KEY_START..=APPKIT_FUNCTION_KEY_END).contains(&scalar);
    if ch.is_control() || is_pua {
        return None;
    }
    Some(ch)
}

/// `press_types_text` reports whether a press of the physical key `key_code` holding `mods` can
/// type text. It reads the key code, never a translated character, so a dead key or a key with no
/// ANSI character counts as typing. Command or Control makes a shortcut, and a named key other
/// than Space types nothing.
pub fn press_types_text(key_code: u16, mods: Mods) -> bool {
    let named = SPECIAL_KEYS
        .iter()
        .any(|&(code, key)| code == key_code && key != Key::Space);
    !mods.cmd && !mods.ctrl && !named
}

/// `translate_key_event` builds an [`Event::Key`] from AppKit key code, text and modifier flags.
pub fn translate_key_event(
    key_code: u16,
    chars_ignoring_mods: Option<&str>,
    modifier_flags: u64,
    down: bool,
) -> Option<Event> {
    let key = translate_key(key_code, chars_ignoring_mods)?;
    Some(Event::Key {
        key,
        mods: translate_mods(modifier_flags),
        down,
    })
}

/// `key_to_equivalent` converts a logical [`Key`] into an AppKit menu key equivalent string.
pub fn key_to_equivalent(key: Key) -> Option<String> {
    if let Key::Char(ch) = key {
        return Some(ch.to_ascii_lowercase().to_string());
    }
    KEY_EQUIVALENTS
        .iter()
        .find(|(entry, _)| *entry == key)
        .map(|(_, text)| (*text).to_string())
}

/// `translate_mouse_button` maps an AppKit `NSEvent.buttonNumber` value to a [`MouseButton`].
pub fn translate_mouse_button(button_number: isize) -> Option<MouseButton> {
    match button_number {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Right),
        2 => Some(MouseButton::Middle),
        _ => None,
    }
}

/// `translate_other_mouse_drag` builds a drag move only for supported mouse buttons (`0..=2`).
pub fn translate_other_mouse_drag(button_number: isize, at: Point, mods: Mods) -> Option<Event> {
    translate_mouse_button(button_number).map(|_| Event::MouseMove { at, mods })
}

/// `clamp_click_count` bounds an AppKit click count to the `1..=255` range.
pub fn clamp_click_count(clicks: isize) -> u8 {
    clicks.clamp(1, isize::from(u8::MAX)) as u8
}

/// `translate_scroll_deltas` converts AppKit scroll deltas into logical points, negating vertical
/// motion so downward macOS scrolling advances toolkit scroll views downward.
pub fn translate_scroll_deltas(dx: f64, dy: f64, precise: bool) -> (f32, f32) {
    let factor = if precise { 1.0 } else { LINE_SCROLL_POINTS };
    (finite_scaled(dx, factor), finite_scaled(-dy, factor))
}

fn finite_scaled(value: f64, factor: f64) -> f32 {
    let cast = (value * factor) as f32;
    if !cast.is_finite() || cast == 0.0 {
        0.0
    } else {
        cast
    }
}

/// `view_point_to_logical` maps an AppKit view coordinate into a top-left logical [`Point`].
pub fn view_point_to_logical(x: f64, y: f64, view_height: f64, is_flipped: bool) -> Point {
    if !x.is_finite() || !y.is_finite() || (!is_flipped && !view_height.is_finite()) {
        return Point::ZERO;
    }
    let logical_y = if is_flipped { y } else { view_height - y };
    let (px, py) = (x as f32, logical_y as f32);
    if px.is_finite() && py.is_finite() {
        Point::new(px, py)
    } else {
        Point::ZERO
    }
}

/// `sanitize_backing_scale` keeps a display backing scale factor finite and inside `[0.25, 8.0]`.
pub fn sanitize_backing_scale(scale: f64) -> f32 {
    let cast = scale as f32;
    if cast.is_finite() && cast > 0.0 {
        cast.clamp(MIN_BACKING_SCALE, MAX_BACKING_SCALE)
    } else {
        DEFAULT_BACKING_SCALE
    }
}

/// `viewport_resize` converts AppKit view bounds and backing scale for `App::resize`.
pub fn viewport_resize(width: f64, height: f64, backing_scale: f64) -> (Size, f32) {
    let w_cast = width as f32;
    let h_cast = height as f32;
    let w = if w_cast.is_finite() && w_cast > 0.0 {
        w_cast
    } else {
        0.0
    };
    let h = if h_cast.is_finite() && h_cast > 0.0 {
        h_cast
    } else {
        0.0
    };
    (Size::new(w, h), sanitize_backing_scale(backing_scale))
}

/// `sanitize_min_window_size` bounds `min_size` to positive finite logical dimensions.
pub fn sanitize_min_window_size(min_size: Size) -> Size {
    let side = |m: f32| {
        if m.is_finite() && m > MIN_WINDOW_SIDE {
            m
        } else {
            MIN_WINDOW_SIDE
        }
    };
    Size::new(side(min_size.w), side(min_size.h))
}

/// `initial_window_size` picks a finite starting window size that respects `min_size`.
pub fn initial_window_size(app_size: Size, min_size: Size) -> Size {
    let min = sanitize_min_window_size(min_size);
    let side = |a: f32, lo: f32| {
        let hi = if a.is_finite() && a > 0.0 { a } else { lo };
        hi.max(lo)
    };
    Size::new(side(app_size.w, min.w), side(app_size.h, min.h))
}

/// `is_control_only` reports whether `text` holds only ASCII control characters.
pub fn is_control_only(text: &str) -> bool {
    text.chars().all(|ch| ch.is_ascii_control())
}

/// `clean_typed_text` strips AppKit function-key scalars and drops control-only strings.
pub fn clean_typed_text(text: &str) -> Option<String> {
    // The copy is sized up front, so no growing buffer frees part of the text unwiped.
    let mut cleaned = String::with_capacity(text.len());
    let function_keys = APPKIT_FUNCTION_KEY_START..=APPKIT_FUNCTION_KEY_END;
    let kept = text
        .chars()
        .filter(|&ch| !function_keys.contains(&(ch as u32)));
    cleaned.extend(kept);
    if cleaned.is_empty() || cleaned.chars().all(char::is_control) {
        wipe_string(&mut cleaned);
        None
    } else {
        Some(cleaned)
    }
}

/// `cursor_selector_name` maps a toolkit [`Cursor`] to an AppKit `NSCursor` class selector name.
pub fn cursor_selector_name(cursor: Cursor) -> &'static str {
    match cursor {
        Cursor::Default => "arrowCursor",
        Cursor::Pointer => "pointingHandCursor",
        Cursor::Text => "IBeamCursor",
        Cursor::ResizeCol => "resizeLeftRightCursor",
        Cursor::NotAllowed => "operationNotAllowedCursor",
    }
}

/// `drain_a11y_destroyed` drains pending accessibility events and releases retired node ids.
pub fn drain_a11y_destroyed(app: &mut App) -> usize {
    let events = app.take_a11y_events();
    let destroyed: Vec<_> = events
        .into_iter()
        .filter_map(|ev| match ev {
            A11yEvent::Destroyed(id) => Some(id),
            _ => None,
        })
        .collect();
    let count = destroyed.len();
    if count > 0 {
        app.release_destroyed_a11y(&destroyed);
    }
    count
}
