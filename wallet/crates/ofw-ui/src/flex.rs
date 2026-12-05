//! This module implements the shared linear flex layout engine backing [`crate::Row`] and
//! [`crate::Column`].

use crate::access::{A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeId, Role};
use crate::event::{Event, Handled};
use crate::flex_axis::{cross_offset, event_point, resolved_cross, snap_to_pixel, Axis};
use crate::geometry::{non_neg, Padding, Rect, Size};
use crate::layout::CrossAlign;
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

struct Child {
    widget: Box<dyn Widget>,
    flex: f32,
}

pub(crate) struct Linear {
    pub(crate) id: NodeId,
    pub(crate) gap: f32,
    pub(crate) padding: Padding,
    pub(crate) align: CrossAlign,
    pub(crate) role: Option<(Role, String)>,
    children: Vec<Child>,
    pub(crate) size: Size,
    pub(crate) rects: Vec<Rect>,
}

impl Linear {
    pub(crate) fn new() -> Linear {
        Linear {
            id: NodeId::next(),
            gap: 0.0,
            padding: Padding::ZERO,
            align: CrossAlign::Start,
            role: None,
            children: Vec::new(),
            size: Size::ZERO,
            rects: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, flex: f32, widget: Box<dyn Widget>) {
        self.children.push(Child {
            widget,
            flex: non_neg(flex),
        });
        self.rects.push(Rect::ZERO);
    }

    pub(crate) fn layout(&mut self, axis: Axis, cx: &mut LayoutCx, max: Size) -> Size {
        let max_clean = Size::new(non_neg(max.w), non_neg(max.h));
        let pad = self.padding.sanitized();
        let gap = f64::from(non_neg(self.gap));
        let pad_h = f64::from(pad.left) + f64::from(pad.right);
        let pad_v = f64::from(pad.top) + f64::from(pad.bottom);
        let inner = Size::new(
            (f64::from(max_clean.w) - pad_h).max(0.0) as f32,
            (f64::from(max_clean.h) - pad_v).max(0.0) as f32,
        );
        let total_gap = gap * self.children.len().saturating_sub(1) as f64;
        let avail_main = (f64::from(axis.main(inner)) - total_gap).max(0.0);
        let inner_cross = axis.cross(inner);
        let (sizes, slots) = self.measure_all(axis, cx, avail_main, inner_cross);
        self.place_children(
            axis,
            pad,
            gap,
            inner_cross,
            max_clean,
            cx.scale(),
            &sizes,
            &slots,
        );
        self.size = self.total_size(axis, pad, total_gap, inner_cross, max_clean, &sizes, &slots);
        self.size
    }

    fn measure_all(
        &mut self,
        axis: Axis,
        cx: &mut LayoutCx,
        avail_main: f64,
        inner_cross: f32,
    ) -> (Vec<Size>, Vec<f64>) {
        let mut sizes = vec![Size::ZERO; self.children.len()];
        let mut slots = vec![0.0_f64; self.children.len()];
        let (remaining, total_flex) =
            self.measure_fixed(axis, cx, avail_main, inner_cross, &mut sizes, &mut slots);
        self.measure_flex(
            axis,
            cx,
            remaining,
            inner_cross,
            total_flex,
            &mut sizes,
            &mut slots,
        );
        (sizes, slots)
    }

    fn measure_fixed(
        &mut self,
        axis: Axis,
        cx: &mut LayoutCx,
        mut remaining: f64,
        inner_cross: f32,
        sizes: &mut [Size],
        slots: &mut [f64],
    ) -> (f64, f64) {
        let mut total_flex = 0.0_f64;
        for (idx, child) in self.children.iter_mut().enumerate() {
            if child.flex > 0.0 {
                total_flex += f64::from(child.flex);
            } else {
                let limit_main = remaining.min(f64::from(f32::MAX)) as f32;
                let sz = child.widget.layout(cx, axis.size(limit_main, inner_cross));
                let clamped_main = non_neg(axis.main(sz)).min(limit_main);
                let clamped_cross = non_neg(axis.cross(sz)).min(inner_cross);
                sizes[idx] = axis.size(clamped_main, clamped_cross);
                slots[idx] = f64::from(clamped_main);
                remaining = (remaining - f64::from(clamped_main)).max(0.0);
            }
        }
        (remaining, total_flex)
    }

    #[allow(clippy::too_many_arguments)]
    fn measure_flex(
        &mut self,
        axis: Axis,
        cx: &mut LayoutCx,
        flex_space: f64,
        inner_cross: f32,
        total_flex: f64,
        sizes: &mut [Size],
        slots: &mut [f64],
    ) {
        if total_flex <= 0.0 || !total_flex.is_finite() {
            return;
        }
        let scale = cx.scale();
        let mut cum_flex = 0.0_f64;
        let mut prev_edge = 0.0_f64;
        for (idx, child) in self.children.iter_mut().enumerate() {
            if child.flex > 0.0 {
                cum_flex += f64::from(child.flex);
                // Rounding can push the last edge past the space being divided.
                let next_edge =
                    snap_to_pixel(flex_space * (cum_flex / total_flex), scale).min(flex_space);
                let share = (next_edge - prev_edge).max(0.0);
                prev_edge = next_edge;
                let share_f32 = share.min(f64::from(f32::MAX)) as f32;
                let sz = child.widget.layout(cx, axis.size(share_f32, inner_cross));
                let clamped_main = non_neg(axis.main(sz)).min(share_f32);
                let clamped_cross = non_neg(axis.cross(sz)).min(inner_cross);
                sizes[idx] = axis.size(clamped_main, clamped_cross);
                slots[idx] = share;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_children(
        &mut self,
        axis: Axis,
        pad: Padding,
        gap: f64,
        inner_cross: f32,
        max: Size,
        scale: f32,
        sizes: &[Size],
        slots: &[f64],
    ) {
        let max_main = f64::from(axis.main(max));
        let max_cross = f64::from(axis.cross(max));
        let cross_space = resolved_cross(self.align, axis, inner_cross, sizes);
        let (pad_main_start, pad_cross_start) = axis.pad_start(pad);
        // Every child starts on a whole device pixel. A container whose origin sits on one
        // therefore places each descendant on one too, so neighbours that meet in points also
        // meet in pixels, however their offsets add up.
        let snap = |value: f64, limit: f64| snap_to_pixel(value, scale).min(limit);
        let mut cursor = snap(f64::from(pad_main_start), max_main);
        let cross_origin = snap(f64::from(pad_cross_start), max_cross);
        self.rects.resize(self.children.len(), Rect::ZERO);
        for (idx, (&sz, &slot)) in sizes.iter().zip(slots).enumerate() {
            let main_pos = snap(cursor, max_main);
            let child_main = f64::from(axis.main(sz)).min((max_main - main_pos).max(0.0));
            let child_cross = axis.cross(sz);
            let offset = f64::from(cross_offset(self.align, cross_space, child_cross, scale));
            let cross_pos = snap(cross_origin + offset, max_cross);
            let clamped_cross = f64::from(child_cross).min((max_cross - cross_pos).max(0.0));
            self.rects[idx] = axis.rect(
                main_pos as f32,
                cross_pos as f32,
                child_main as f32,
                clamped_cross as f32,
            );
            cursor = (cursor + slot + gap).min(max_main);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn total_size(
        &self,
        axis: Axis,
        pad: Padding,
        total_gap: f64,
        inner_cross: f32,
        max: Size,
        sizes: &[Size],
        slots: &[f64],
    ) -> Size {
        let used_main: f64 = slots.iter().sum();
        let used_cross = f64::from(resolved_cross(self.align, axis, inner_cross, sizes));
        let (pad_main, pad_cross) = axis.pad_total(pad);
        let total_main =
            (f64::from(pad_main) + used_main + total_gap).min(f64::from(axis.main(max))) as f32;
        let total_cross =
            (f64::from(pad_cross) + used_cross).min(f64::from(axis.cross(max))) as f32;
        axis.size(total_main, total_cross)
    }

    pub(crate) fn paint(&self, cx: &mut PaintCx) {
        for (child, &rect) in self.children.iter().zip(&self.rects) {
            cx.paint_child(rect, child.widget.as_ref());
        }
    }

    pub(crate) fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Some(at) = event_point(ev) else {
            return Handled::No;
        };
        for (child, &rect) in self.children.iter_mut().zip(&self.rects).rev() {
            if rect.contains(at)
                && cx
                    .dispatch_child(rect, child.widget.as_mut(), ev)
                    .is_handled()
            {
                return Handled::Yes;
            }
        }
        Handled::No
    }

    pub(crate) fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let build_children = |b: &mut A11yBuilder<'_>| {
            for (child, &rect) in self.children.iter().zip(&self.rects) {
                b.with_origin(rect.origin(), |b| {
                    child.widget.build_a11y(b);
                });
            }
        };
        if let Some((role, name)) = &self.role {
            let node = A11yNode::new(self.id, *role, name, builder.bounds(self.size));
            return Some(builder.with_node(node, build_children));
        }
        build_children(builder);
        None
    }

    pub(crate) fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        for child in &mut self.children {
            let res = child.widget.perform_a11y(id, action.clone(), value.clone());
            if res != A11yResult::Unsupported {
                return res;
            }
        }
        A11yResult::Unsupported
    }

    pub(crate) fn children(&self) -> Vec<&dyn Widget> {
        self.children.iter().map(|c| c.widget.as_ref()).collect()
    }

    pub(crate) fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.children
            .iter_mut()
            .map(|c| &mut *c.widget as &mut dyn Widget)
            .collect()
    }
}
