//! This module lays out and paints [`super::Menu`] panels, separators, check marks and submenus.

use ofw_font::{display_safe, ellipsize};

use super::actions::{is_selectable, spec_at};
use super::Menu;
use crate::event::{MenuEntry, MenuSpec};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{FocusRingStyle, TextStyle, CORNER_RADIUS, MIN_TARGET_SIZE};
use crate::widget::LayoutCx;
use crate::widgets::icons::{paint_check, paint_chevron_right, paint_filled_dot};

const PANEL_PAD_Y: f32 = 4.0;
const ROW_PAD_X: f32 = 10.0;
const MARK_W: f32 = 16.0;
const SUB_ICON_W: f32 = 14.0;
const MIN_PANEL_W: f32 = 168.0;
const MAX_PANEL_W: f32 = 340.0;
const SEP_H: f32 = 9.0;
const MAX_TITLE_CHARS: usize = 160;

#[derive(Clone, Debug, Default)]
pub(super) struct PanelLayout {
    pub(super) rect: Rect,
    pub(super) row_rects: Vec<Rect>,
}

impl Menu {
    pub(super) fn layout_menu(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_theme = *cx.theme();
        self.ensure_valid_active();
        let max_w = non_neg(max.w);
        let max_h = non_neg(max.h);
        self.item_height = (non_neg(cx.line_height(TextStyle::Body)) + 10.0)
            .ceil()
            .max(MIN_TARGET_SIZE);
        self.panels.clear();
        if self.hidden || max_w <= 0.0 || max_h <= 0.0 {
            self.size = Size::ZERO;
            return self.size;
        }
        let open_depth = self.active_path.len().max(1);
        for depth in 0..open_depth {
            let prefix = &self.active_path[..depth];
            let Some(spec) = spec_at(&self.spec, prefix) else {
                break;
            };
            let panel = self.place_panel(cx, spec, depth, Size::new(max_w, max_h));
            self.panels.push(panel);
        }
        let union = self
            .panels
            .iter()
            .fold(Rect::ZERO, |acc, p| acc.union(p.rect));
        self.size = Size::new(union.right().min(max_w), union.bottom().min(max_h));
        self.size
    }

    fn place_panel(&self, cx: &LayoutCx, spec: &MenuSpec, depth: usize, max: Size) -> PanelLayout {
        let (pw, ph) = self.measure_panel(cx, spec, max);
        let (x, y) = if depth == 0 {
            (
                self.anchor.x.clamp(0.0, (max.w - pw).max(0.0)),
                self.anchor.y.clamp(0.0, (max.h - ph).max(0.0)),
            )
        } else {
            let parent = &self.panels[depth - 1];
            let p_idx = self.active_path[depth - 1];
            let row = parent.row_rects.get(p_idx).copied().unwrap_or(parent.rect);
            let right_x = parent.rect.right() - 2.0;
            let px = if right_x + pw <= max.w {
                right_x
            } else {
                (parent.rect.x - pw + 2.0).max(0.0)
            };
            let py = (row.y - PANEL_PAD_Y).clamp(0.0, (max.h - ph).max(0.0));
            (px, py)
        };
        let rect = Rect::new(x, y, pw, ph);
        let row_rects = build_row_rects(rect, spec, self.item_height);
        PanelLayout { rect, row_rects }
    }

    fn measure_panel(&self, cx: &LayoutCx, spec: &MenuSpec, max: Size) -> (f32, f32) {
        let mut widest = MIN_PANEL_W * cx.theme().text_scale;
        let mut h = PANEL_PAD_Y * 2.0;
        for entry in &spec.items {
            if let Some(title) = entry_title(entry) {
                let safe = display_safe(title, MAX_TITLE_CHARS);
                let w = non_neg(cx.measure_line(&safe, TextStyle::Strong).w)
                    + ROW_PAD_X * 2.0
                    + MARK_W
                    + SUB_ICON_W
                    + 12.0;
                widest = widest.max(w);
                h += self.item_height;
            } else {
                h += SEP_H;
            }
        }
        let pw = widest.min(MAX_PANEL_W * cx.theme().text_scale).min(max.w);
        (pw, h.min(max.h))
    }

    pub(super) fn paint_menu(&self, cx: &mut PaintCx) {
        if self.panels.is_empty() {
            return;
        }
        for (depth, panel) in self.panels.iter().enumerate() {
            let Some(spec) = spec_at(&self.spec, &self.active_path[..depth]) else {
                continue;
            };
            self.paint_panel(cx, spec, panel, depth);
        }
        if cx.is_focused(self.id) {
            if let Some(rect) = self.active_item_rect() {
                cx.record_focus_rect(rect, FocusRingStyle::Default);
            }
        }
    }

    fn paint_panel(&self, cx: &mut PaintCx, spec: &MenuSpec, panel: &PanelLayout, depth: usize) {
        let theme = *cx.theme();
        cx.fill_rounded_rect(panel.rect, CORNER_RADIUS, theme.surface);
        cx.stroke_rect(panel.rect, 1.0, theme.ink);
        cx.push_clip(panel.rect);
        let active_here = self.active_path.get(depth).copied();
        for (idx, (entry, &rect)) in spec.items.iter().zip(&panel.row_rects).enumerate() {
            let is_active = active_here == Some(idx);
            paint_entry(cx, entry, rect, is_active);
        }
        cx.pop_clip();
    }

    pub(super) fn hit_path(&self, at: Point) -> Option<Vec<usize>> {
        for (depth, panel) in self.panels.iter().enumerate().rev() {
            if !panel.rect.contains(at) {
                continue;
            }
            if let Some(row) = panel.row_rects.iter().position(|r| r.contains(at)) {
                let mut path = self.active_path[..depth].to_vec();
                path.push(row);
                return Some(path);
            }
        }
        None
    }

    pub(super) fn contains_point(&self, at: Point) -> bool {
        self.panels.iter().any(|p| p.rect.contains(at))
    }

    fn active_item_rect(&self) -> Option<Rect> {
        let depth = self.active_path.len().checked_sub(1)?;
        let idx = *self.active_path.get(depth)?;
        self.panels.get(depth)?.row_rects.get(idx).copied()
    }
}

fn build_row_rects(panel: Rect, spec: &MenuSpec, item_h: f32) -> Vec<Rect> {
    let mut y = panel.y + PANEL_PAD_Y;
    let mut rects = Vec::with_capacity(spec.items.len());
    for entry in &spec.items {
        let h = if matches!(entry, MenuEntry::Separator) {
            SEP_H
        } else {
            item_h
        };
        rects.push(Rect::new(panel.x + 2.0, y, (panel.w - 4.0).max(0.0), h));
        y += h;
    }
    rects
}

fn paint_entry(cx: &mut PaintCx, entry: &MenuEntry, rect: Rect, active: bool) {
    let theme = *cx.theme();
    if matches!(entry, MenuEntry::Separator) {
        let y = rect.y + rect.h * 0.5;
        let line = Rect::new(rect.x + 6.0, y, (rect.w - 12.0).max(0.0), 1.0);
        cx.fill_rect(line, theme.line);
        return;
    }
    let enabled = is_selectable(entry);
    if active && enabled {
        cx.fill_rounded_rect(rect, CORNER_RADIUS * 0.5, theme.accent);
    }
    paint_entry_marks(cx, entry, rect);
    paint_entry_title(cx, entry, rect, active && enabled, enabled);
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

fn paint_entry_title(cx: &mut PaintCx, entry: &MenuEntry, rect: Rect, strong: bool, enabled: bool) {
    let Some(title) = entry_title(entry) else {
        return;
    };
    let theme = *cx.theme();
    let style = if strong {
        TextStyle::Strong
    } else {
        TextStyle::Body
    };
    let color = if enabled { theme.ink } else { theme.muted_text };
    let tx = rect.x + ROW_PAD_X + MARK_W;
    let max_w = (rect.right() - ROW_PAD_X - SUB_ICON_W - tx).max(0.0);
    let safe = display_safe(title, MAX_TITLE_CHARS);
    let pt = theme.font_size(style);
    let shown = ellipsize(cx.fonts().for_style(style), &safe, pt, max_w);
    let lh = cx.fonts().for_style(style).line_metrics(pt).height();
    cx.draw_text(
        &shown,
        Point::new(tx, rect.y + (rect.h - lh).max(0.0) * 0.5),
        style,
        color,
    );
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
