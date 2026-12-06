//! This module holds the layout axis projections and small helpers used by [`crate::flex`].

use crate::event::Event;
use crate::geometry::{round_device, Padding, Point, Rect, Size};
use crate::layout::CrossAlign;

#[derive(Clone, Copy)]
pub(crate) enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    pub(crate) fn main(self, s: Size) -> f32 {
        match self {
            Axis::Horizontal => s.w,
            Axis::Vertical => s.h,
        }
    }

    pub(crate) fn cross(self, s: Size) -> f32 {
        match self {
            Axis::Horizontal => s.h,
            Axis::Vertical => s.w,
        }
    }

    pub(crate) fn size(self, main: f32, cross: f32) -> Size {
        match self {
            Axis::Horizontal => Size::new(main, cross),
            Axis::Vertical => Size::new(cross, main),
        }
    }

    pub(crate) fn rect(self, main_pos: f32, cross_pos: f32, main_len: f32, cross_len: f32) -> Rect {
        match self {
            Axis::Horizontal => Rect::new(main_pos, cross_pos, main_len, cross_len),
            Axis::Vertical => Rect::new(cross_pos, main_pos, cross_len, main_len),
        }
    }

    pub(crate) fn pad_start(self, p: Padding) -> (f32, f32) {
        match self {
            Axis::Horizontal => (p.left, p.top),
            Axis::Vertical => (p.top, p.left),
        }
    }

    pub(crate) fn pad_total(self, p: Padding) -> (f32, f32) {
        match self {
            Axis::Horizontal => (p.horizontal(), p.vertical()),
            Axis::Vertical => (p.vertical(), p.horizontal()),
        }
    }
}

pub(crate) fn snap_to_pixel(value: f64, scale: f32) -> f64 {
    let s = if scale.is_finite() && scale > 0.0 {
        f64::from(scale)
    } else {
        1.0
    };
    round_device(value * s) / s
}

/// `flex_edge` places the end of a flex child's slot, given its unsnapped `edge` in `space`. An
/// interior edge snaps to a device pixel. The last edge is the end of `space` itself, so the last
/// child takes the rest of the space, and rounding loses no fraction of a pixel at the end.
pub(crate) fn flex_edge(edge: f64, space: f64, scale: f32, last: bool) -> f64 {
    if last {
        return space;
    }
    // Rounding can push an edge past the space being divided.
    snap_to_pixel(edge, scale).min(space)
}

pub(crate) fn resolved_cross(align: CrossAlign, axis: Axis, inner: f32, sizes: &[Size]) -> f32 {
    let max_cross = sizes.iter().map(|s| axis.cross(*s)).fold(0.0_f32, f32::max);
    if align == CrossAlign::Stretch {
        inner.max(max_cross)
    } else {
        max_cross
    }
}

pub(crate) fn cross_offset(align: CrossAlign, space: f32, child: f32, scale: f32) -> f32 {
    match align {
        CrossAlign::Start | CrossAlign::Stretch => 0.0,
        CrossAlign::Center => {
            let raw = ((f64::from(space) - f64::from(child)) * 0.5).max(0.0);
            snap_to_pixel(raw, scale) as f32
        }
        CrossAlign::End => (f64::from(space) - f64::from(child)).max(0.0) as f32,
    }
}

pub(crate) fn event_point(ev: &Event) -> Option<Point> {
    match ev {
        Event::MouseDown { at, .. }
        | Event::MouseUp { at, .. }
        | Event::MouseMove { at, .. }
        | Event::Scroll { at, .. } => Some(*at),
        _ => None,
    }
}
