//! This module collects content-local focus stop rectangles and manages vertical scrolling for
//! [`super::sheet::DialogSheet`].

use std::any::Any;

use crate::access::NodeId;
use crate::geometry::{Point, Rect, Size};
use crate::layout::{Column, Row};
use crate::render::PaintCx;
use crate::theme::{CORNER_RADIUS, DEFAULT_TARGET_SIZE};
use crate::widget::Widget;

const FOCUS_SCROLL_MARGIN: f32 = 6.0;
const SCROLLBAR_W: f32 = 4.0;
const SCROLLBAR_MIN_H: f32 = 20.0;

pub(super) fn collect_focus_stops(
    widget: &dyn Widget,
    bounds: Rect,
    out: &mut Vec<(NodeId, Rect)>,
) {
    if let Some((kids, rects)) = flex_children(widget) {
        for (child, &rect) in kids.into_iter().zip(rects) {
            collect_focus_stops(child, rect.translate(bounds.origin()), out);
        }
        return;
    }
    let h = if bounds.h > 0.0 {
        bounds.h
    } else {
        DEFAULT_TARGET_SIZE
    };
    let target = Rect::new(bounds.x, bounds.y, bounds.w.max(1.0), h);
    for stop in widget.focus_stops() {
        out.push((stop, target));
    }
    for child in widget.children() {
        collect_focus_stops(child, bounds, out);
    }
}

fn flex_children(widget: &dyn Widget) -> Option<(Vec<&dyn Widget>, &[Rect])> {
    let any = widget as &dyn Any;
    if let Some(col) = any.downcast_ref::<Column>() {
        return Some((col.children(), col.child_rects()));
    }
    any.downcast_ref::<Row>()
        .map(|row| (row.children(), row.child_rects()))
}

pub(super) fn first_focus_stop(widget: &dyn Widget) -> Option<NodeId> {
    let mut stops = Vec::new();
    collect_focus_stops(
        widget,
        Rect::from_origin_size(Point::ZERO, Size::ZERO),
        &mut stops,
    );
    stops.first().map(|&(id, _)| id)
}

pub(super) fn scroll_to_keep_visible(
    scroll_y: f32,
    viewport_h: f32,
    max_scroll: f32,
    target: Rect,
) -> f32 {
    if max_scroll <= 0.0 || viewport_h <= 0.0 || !target.origin().is_finite() {
        return 0.0;
    }
    let top = (target.y - FOCUS_SCROLL_MARGIN).max(0.0);
    let bottom = target.bottom() + FOCUS_SCROLL_MARGIN;
    let next = if top < scroll_y {
        top
    } else if bottom > scroll_y + viewport_h {
        bottom - viewport_h
    } else {
        scroll_y
    };
    next.clamp(0.0, max_scroll)
}

pub(super) fn paint_scrollbar(cx: &mut PaintCx, viewport: Rect, scroll_y: f32, content_h: f32) {
    if content_h <= viewport.h || viewport.is_empty() {
        return;
    }
    let ratio = (viewport.h / content_h).clamp(0.0, 1.0);
    let thumb_h = (viewport.h * ratio).max(SCROLLBAR_MIN_H).min(viewport.h);
    let max_scroll = (content_h - viewport.h).max(1.0);
    let travel = (viewport.h - thumb_h).max(0.0);
    let thumb_y = viewport.y + travel * (scroll_y / max_scroll).clamp(0.0, 1.0);
    let x = (viewport.right() - SCROLLBAR_W - 2.0).max(viewport.x);
    let thumb = Rect::new(x, thumb_y, SCROLLBAR_W, thumb_h);
    cx.fill_rounded_rect(thumb, CORNER_RADIUS * 0.5, cx.theme().muted_text);
}
