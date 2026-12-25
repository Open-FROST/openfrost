//! This module lays out and paints [`super::Menu`] panels with per-panel scrolling and hit tests.

use super::actions::spec_at;
use super::paint_entry::{measure_entry_width, paint_entry};
use super::Menu;
use crate::event::{MenuEntry, MenuSpec};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{
    FocusRingStyle, TextStyle, CORNER_RADIUS, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH,
    MIN_TARGET_SIZE,
};
use crate::widget::LayoutCx;

const PANEL_PAD_Y: f32 = 4.0;
const MIN_PANEL_W: f32 = 168.0;
const MAX_PANEL_W: f32 = 340.0;
const MAX_DIALOG_PANEL_HEIGHT: f32 = 480.0;
const SEP_H: f32 = 9.0;

#[derive(Clone, Debug, Default)]
pub(super) struct PanelLayout {
    pub(super) rect: Rect,
    pub(super) row_rects: Vec<Rect>,
    pub(super) content_h: f32,
}

impl PanelLayout {
    fn keep_visible(&self, index: Option<&usize>, height: f32, item_height: f32) -> bool {
        let Some(row) = index.and_then(|&i| self.row_rects.get(i)) else {
            return false;
        };
        (height != self.rect.h || item_height != row.h)
            && row.y >= self.rect.y
            && row.bottom() <= self.rect.bottom()
    }
}

impl Menu {
    pub(super) fn layout_menu(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_theme = *cx.theme();
        self.ensure_valid_active();
        let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
        self.item_height = (non_neg(cx.line_height(TextStyle::Body)) + 10.0)
            .ceil()
            .max(MIN_TARGET_SIZE);
        let old = std::mem::take(&mut self.panels);
        if self.hidden.get() || max_w <= 0.0 || max_h <= 0.0 {
            self.size = Size::ZERO;
            return self.size;
        }
        let size = Size::new(max_w, max_h);
        let open_depth = self.active_path.len().max(1);
        self.scroll_ys.resize(open_depth, 0.0);
        for depth in 0..open_depth {
            let Some(spec) = spec_at(&self.spec, &self.active_path[..depth]) else {
                break;
            };
            let (panel, next_scroll) = self.place_panel(cx, spec, depth, size, old.get(depth));
            self.scroll_ys[depth] = next_scroll;
            self.panels.push(panel);
        }
        self.scroll_to_active = false;
        let u = self.panels.iter().fold(Rect::ZERO, |a, p| a.union(p.rect));
        self.size = Size::new(u.right().min(max_w), u.bottom().min(max_h));
        self.size
    }

    pub(crate) fn reveal_entry(&mut self) -> bool {
        let mut moved = false;
        let levels = self.active_path.len().min(self.scroll_ys.len());
        for (depth, panel) in self.panels.iter().take(levels).enumerate() {
            let Some(spec) = spec_at(&self.spec, &self.active_path[..depth]) else {
                break;
            };
            let next = self.resolve_panel_scroll(depth, spec, panel.rect.h, panel.content_h, true);
            moved |= next != self.scroll_ys[depth];
            self.scroll_ys[depth] = next;
        }
        moved
    }

    fn place_panel(
        &self,
        cx: &LayoutCx,
        spec: &MenuSpec,
        depth: usize,
        max: Size,
        old: Option<&PanelLayout>,
    ) -> (PanelLayout, f32) {
        let (pw, content_h) = self.measure_panel(cx, spec, max);
        let limit = if cx.is_dialog_content() && self.modal_popup.get() {
            max.h.min(MAX_DIALOG_PANEL_HEIGHT)
        } else {
            max.h
        };
        let ph = content_h.min(limit);
        let (x, y) = self.panel_origin(depth, pw, ph, max);
        let rect = Rect::new(x, y, pw, ph);
        let keep =
            old.is_some_and(|p| p.keep_visible(self.active_path.get(depth), ph, self.item_height));
        let scroll_y = self.resolve_panel_scroll(depth, spec, ph, content_h, keep);
        let row_rects = build_row_rects(rect, spec, self.item_height, scroll_y);
        (
            PanelLayout {
                rect,
                row_rects,
                content_h,
            },
            scroll_y,
        )
    }

    fn panel_origin(&self, depth: usize, pw: f32, ph: f32, max: Size) -> (f32, f32) {
        if depth == 0 {
            let ax = finite_or_zero(self.anchor.x);
            let ay = finite_or_zero(self.anchor.y);
            return (
                ax.clamp(0.0, (max.w - pw).max(0.0)),
                ay.clamp(0.0, (max.h - ph).max(0.0)),
            );
        }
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
    }

    fn resolve_panel_scroll(
        &self,
        depth: usize,
        spec: &MenuSpec,
        ph: f32,
        content_h: f32,
        keep: bool,
    ) -> f32 {
        let max_scroll = (content_h - ph).max(0.0);
        let mut sy = self.scroll_ys[depth].clamp(0.0, max_scroll);
        if self.scroll_to_active || keep {
            if let Some(&idx) = self.active_path.get(depth) {
                let (top, bot) = row_span(spec, idx, self.item_height);
                let pad = PANEL_PAD_Y.min(((ph - self.item_height) * 0.5).max(0.0));
                if top < sy + pad || self.item_height >= ph {
                    sy = top - pad;
                } else if bot > sy + ph - pad {
                    sy = bot - ph + pad;
                }
                sy = sy.clamp(0.0, max_scroll);
            }
        }
        sy
    }

    fn measure_panel(&self, cx: &LayoutCx, spec: &MenuSpec, max: Size) -> (f32, f32) {
        let mut widest = MIN_PANEL_W * cx.theme().text_scale;
        let mut h = PANEL_PAD_Y * 2.0;
        for entry in &spec.items {
            if let Some(w) = measure_entry_width(cx, entry) {
                widest = widest.max(w);
                h += self.item_height;
            } else {
                h += SEP_H;
            }
        }
        let pw = widest.min(MAX_PANEL_W * cx.theme().text_scale).min(max.w);
        (pw, h)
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
    }

    fn paint_panel(&self, cx: &mut PaintCx, spec: &MenuSpec, panel: &PanelLayout, depth: usize) {
        let theme = *cx.theme();
        cx.fill_rounded_rect(panel.rect, CORNER_RADIUS, theme.surface);
        cx.stroke_rect(panel.rect, 1.0, theme.ink);
        cx.push_clip(panel.rect);
        let active_here = self.active_path.get(depth).copied();
        for (idx, (entry, &rect)) in spec.items.iter().zip(&panel.row_rects).enumerate() {
            paint_entry(cx, entry, rect, depth, active_here == Some(idx));
        }
        cx.pop_clip();
        self.record_panel_focus(cx, panel, depth, active_here);
    }

    fn record_panel_focus(
        &self,
        cx: &mut PaintCx,
        panel: &PanelLayout,
        depth: usize,
        active_here: Option<usize>,
    ) {
        if !cx.is_focused(self.id) {
            return;
        }
        let safe = panel.rect.inset(FOCUS_SEPARATION_WIDTH + FOCUS_RING_WIDTH);
        let safe = if safe.is_empty() { panel.rect } else { safe };
        match self.active_path.len().checked_sub(1) {
            Some(fd) if fd == depth => {
                if let Some(&rect) = active_here.and_then(|i| panel.row_rects.get(i)) {
                    let ring = rect
                        .intersect(safe)
                        .unwrap_or_else(|| edge_focus_rect(rect, safe));
                    cx.record_focus_rect(ring, FocusRingStyle::Default);
                }
            }
            None if depth == 0 => cx.record_focus_rect(safe, FocusRingStyle::Default),
            _ => {}
        }
    }

    pub(super) fn hit_panel_depth(&self, at: Point) -> Option<usize> {
        self.panels
            .iter()
            .enumerate()
            .rev()
            .find(|(_, p)| p.rect.contains(at))
            .map(|(d, _)| d)
    }

    pub(super) fn hit_path(&self, at: Point) -> Option<Vec<usize>> {
        let depth = self.hit_panel_depth(at)?;
        let panel = &self.panels[depth];
        let row = panel.row_rects.iter().position(|r| r.contains(at))?;
        let mut path = self.active_path[..depth].to_vec();
        path.push(row);
        Some(path)
    }

    pub(super) fn contains_point(&self, at: Point) -> bool {
        self.panels.iter().any(|p| p.rect.contains(at))
    }
}

fn build_row_rects(panel: Rect, spec: &MenuSpec, item_h: f32, scroll_y: f32) -> Vec<Rect> {
    let mut y = panel.y + PANEL_PAD_Y - scroll_y;
    let mut rects = Vec::with_capacity(spec.items.len());
    for entry in &spec.items {
        let h = entry_height(entry, item_h);
        rects.push(Rect::new(panel.x + 2.0, y, (panel.w - 4.0).max(0.0), h));
        y += h;
    }
    rects
}

fn row_span(spec: &MenuSpec, target: usize, item_h: f32) -> (f32, f32) {
    let mut y = PANEL_PAD_Y;
    for (idx, entry) in spec.items.iter().enumerate() {
        let h = entry_height(entry, item_h);
        if idx == target {
            return (y, y + h);
        }
        y += h;
    }
    (PANEL_PAD_Y, PANEL_PAD_Y + item_h)
}

fn entry_height(entry: &MenuEntry, item_h: f32) -> f32 {
    if matches!(entry, MenuEntry::Separator) {
        SEP_H
    } else {
        item_h
    }
}

fn edge_focus_rect(rect: Rect, safe: Rect) -> Rect {
    let y = if rect.bottom() <= safe.y {
        safe.y
    } else {
        (safe.bottom() - 4.0).max(safe.y)
    };
    Rect::new(safe.x, y, safe.w, 4.0_f32.min(safe.h))
}

fn finite_or_zero(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}
