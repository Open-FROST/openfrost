//! This module paints individual [`super::Menu`] rows, check and radio marks, submenus and
//! keyboard shortcut labels.

use crate::access_escape::paint_label;
use ofw_font::layout_line;

use super::actions::is_selectable_at;
use crate::event::{Key, MenuEntry, Mods};
use crate::fonts::ellipsize;
use crate::geometry::{non_neg, Point, Rect};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widget::LayoutCx;
use crate::widgets::icons::{paint_check, paint_chevron_right, paint_filled_dot};

pub(super) const ROW_PAD_X: f32 = 10.0;
pub(super) const MARK_W: f32 = 16.0;
pub(super) const SUB_ICON_W: f32 = 14.0;
pub(super) const SHORTCUT_GAP: f32 = 14.0;
const MAX_TITLE_CHARS: usize = 160;
const DASH_LEN: f32 = 4.0;
const DASH_GAP: f32 = 3.0;

pub(super) fn paint_entry(
    cx: &mut PaintCx,
    entry: &MenuEntry,
    rect: Rect,
    depth: usize,
    active: bool,
) {
    let theme = *cx.theme();
    if matches!(entry, MenuEntry::Separator) {
        let y = rect.y + rect.h * 0.5;
        let line = Rect::new(rect.x + 6.0, y, (rect.w - 12.0).max(0.0), 1.0);
        cx.fill_rect(line, theme.line);
        return;
    }
    let enabled = is_selectable_at(entry, depth);
    if active && enabled {
        cx.fill_rounded_rect(rect, CORNER_RADIUS * 0.5, theme.accent);
        cx.stroke_rect(rect, 2.0, theme.ink);
    } else if !enabled {
        let border = rect.inset(1.0);
        if !border.is_empty() {
            cx.stroke_dashed_rect(border, 1.0, DASH_LEN, DASH_GAP, theme.ink);
        }
    }
    paint_entry_marks(cx, entry, rect);
    paint_entry_title(cx, entry, rect, active && enabled);
}

fn paint_entry_marks(cx: &mut PaintCx, entry: &MenuEntry, rect: Rect) {
    let ink = cx.theme().ink;
    let mark = Rect::new(
        rect.x + ROW_PAD_X,
        rect.y + (rect.h - 12.0) * 0.5,
        12.0,
        12.0,
    );
    match entry {
        MenuEntry::CheckItem { checked: true, .. } => paint_check(cx, mark, ink),
        MenuEntry::RadioItem { checked: true, .. } => paint_filled_dot(cx, mark, ink),
        MenuEntry::Submenu { .. } => {
            let ch = Rect::new(
                rect.right() - ROW_PAD_X - 10.0,
                rect.y + (rect.h - 10.0) * 0.5,
                10.0,
                10.0,
            );
            paint_chevron_right(cx, ch, ink);
        }
        _ => {}
    }
}

fn paint_entry_title(cx: &mut PaintCx, entry: &MenuEntry, rect: Rect, strong: bool) {
    let Some(title) = entry_title(entry) else {
        return;
    };
    let theme = *cx.theme();
    let style = if strong {
        TextStyle::Strong
    } else {
        TextStyle::Body
    };
    let icon = if matches!(entry, MenuEntry::Submenu { .. }) {
        SUB_ICON_W
    } else {
        0.0
    };
    let right_limit = rect.right() - ROW_PAD_X - icon;
    let tx = rect.x + ROW_PAD_X + MARK_W;
    let max_w = (right_limit - tx).max(0.0);
    let safe = paint_label(title, MAX_TITLE_CHARS);
    let pt = theme.font_size(style);
    let font = cx.fonts().for_style(style);
    let shown = ellipsize(font, &safe, pt, max_w);
    let lh = font.line_metrics(pt).height();
    let title_end = tx + non_neg(layout_line(font, &shown, pt).width);
    let at = Point::new(tx, rect.y + (rect.h - lh).max(0.0) * 0.5);
    cx.draw_text(&shown, at, style, theme.ink);
    if shown == safe {
        paint_shortcut(cx, entry, rect, title_end);
    }
}

fn paint_shortcut(cx: &mut PaintCx, entry: &MenuEntry, rect: Rect, title_end: f32) {
    let Some(hint) = painted_shortcut(entry) else {
        return;
    };
    let style = TextStyle::Small;
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let w = non_neg(layout_line(font, &hint, pt).width);
    let sx = rect.right() - ROW_PAD_X - w;
    // A partial chord could suggest a different binding.
    if sx < title_end + SHORTCUT_GAP {
        return;
    }
    let lh = font.line_metrics(pt).height();
    let sy = rect.y + (rect.h - lh).max(0.0) * 0.5;
    cx.draw_text(&hint, Point::new(sx, sy), style, cx.theme().ink);
}

pub(super) fn measure_entry_width(cx: &LayoutCx, entry: &MenuEntry) -> Option<f32> {
    let title = entry_title(entry)?;
    let safe = paint_label(title, MAX_TITLE_CHARS);
    let mut w = non_neg(cx.measure_line(&safe, TextStyle::Strong).w)
        + ROW_PAD_X * 2.0
        + MARK_W
        + SUB_ICON_W
        + 12.0;
    if let Some(hint) = painted_shortcut(entry) {
        w += non_neg(cx.measure_line(&hint, TextStyle::Small).w) + SHORTCUT_GAP;
    }
    Some(w)
}

pub(super) fn entry_title(entry: &MenuEntry) -> Option<&str> {
    match entry {
        MenuEntry::Item { title, .. }
        | MenuEntry::CheckItem { title, .. }
        | MenuEntry::RadioItem { title, .. }
        | MenuEntry::Submenu { title, .. } => Some(title.as_str()),
        MenuEntry::Separator => None,
    }
}

/// `shortcut_is_reachable` reports whether an entry's shortcut can run. `Escape` and the menu's
/// unmodified navigation and activation keys stay with the menu, so an entry bound to one of them
/// never runs in place of the highlighted entry. `Tab` and `Shift+Tab` stay with focus traversal,
/// which a popup runs by closing, so no menu traps them.
pub(super) fn shortcut_is_reachable(key: Key, mods: Mods) -> bool {
    let key = super::actions::menu_key(key);
    let menu_key = matches!(
        key,
        Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::Home
            | Key::End
            | Key::Enter
            | Key::Space
    );
    if key == Key::Escape || (menu_key && !mods.any()) {
        return false;
    }
    !(key == Key::Tab && !mods.ctrl && !mods.alt && !mods.cmd)
}

fn painted_shortcut(entry: &MenuEntry) -> Option<String> {
    entry_shortcut(entry, |label| paint_label(label, MAX_TITLE_CHARS).into())
        .map(crate::A11yText::into_string)
}

/// Escape the key alone. A combining mark after a modifier would otherwise
/// use the separator as a base and change the visible shortcut.
pub(super) fn entry_shortcut(
    entry: &MenuEntry,
    escape: impl FnOnce(&str) -> crate::A11yText,
) -> Option<crate::A11yText> {
    let (key, mods) = match *entry {
        MenuEntry::Item { key, .. }
        | MenuEntry::CheckItem { key, .. }
        | MenuEntry::RadioItem { key, .. } => key?,
        MenuEntry::Separator | MenuEntry::Submenu { .. } => return None,
    };
    shortcut_is_reachable(key, mods).then(|| format_shortcut(escape(&key_label(key)), mods))
}

fn format_shortcut(label: crate::A11yText, mods: Mods) -> crate::A11yText {
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl".into());
    }
    if mods.alt {
        parts.push("Alt".into());
    }
    if mods.shift {
        parts.push("Shift".into());
    }
    if mods.cmd {
        parts.push("Cmd".into());
    }
    parts.push(label);
    crate::A11yText::join(parts, "+")
}

/// Some marks fall outside the sanitizer's ranges. Speech has no layout
/// context, so check the bundled shortcut face once for both paths.
fn needs_code_point(c: char) -> bool {
    use ofw_font::{Font, GlyphId, REGULAR};
    use std::sync::LazyLock;

    static FACE: LazyLock<Font<'static>> =
        LazyLock::new(|| Font::parse(REGULAR).expect("bundled regular font parses"));
    if c.is_ascii() || crate::access_escape::needs_base(c) {
        return false;
    }
    let id = FACE.glyph(c);
    crate::access_escape::label_space(c)
        || id == GlyphId::NOTDEF
        || FACE.advance(id) == 0.0
        || c.escape_debug().len() > 1
}

fn key_label(key: Key) -> String {
    match key {
        Key::Char(' ') | Key::Space => "Space".to_string(),
        Key::Char(c) if needs_code_point(c) => format!("U+{:04X}", u32::from(c)),
        Key::Char(c) => c.to_ascii_uppercase().to_string(),
        Key::Enter => "Enter".to_string(),
        Key::Escape => "Esc".to_string(),
        Key::Tab => "Tab".to_string(),
        Key::Backspace => "Backspace".to_string(),
        Key::Delete => "Delete".to_string(),
        Key::Left => "Left".to_string(),
        Key::Right => "Right".to_string(),
        Key::Up => "Up".to_string(),
        Key::Down => "Down".to_string(),
        Key::Home => "Home".to_string(),
        Key::End => "End".to_string(),
        Key::PageUp => "PageUp".to_string(),
        Key::PageDown => "PageDown".to_string(),
        Key::Menu => "Menu".to_string(),
        other => fn_key_label(other).to_string(),
    }
}

fn fn_key_label(key: Key) -> &'static str {
    match key {
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_keys_paint_standalone_labels_even_for_unsupported_marks() {
        let mods = Mods {
            ctrl: true,
            ..Mods::NONE
        };
        for (key, label) in [
            ('\u{301}', "◊"),
            ('\u{3099}', "U+3099"),
            ('\u{93E}', "U+093E"),
            ('é', "é"),
        ] {
            let entry = MenuEntry::Item {
                id: 1,
                title: "Open".into(),
                key: Some((Key::Char(key), mods)),
                enabled: true,
            };
            assert_eq!(painted_shortcut(&entry), Some(format!("Ctrl+{label}")));
        }
    }
}
