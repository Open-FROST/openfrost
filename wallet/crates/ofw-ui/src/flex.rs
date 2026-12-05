//! This module implements the shared linear flex layout engine backing [`crate::Row`] and
//! [`crate::Column`].

use crate::access::{A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeId, Role};
use crate::event::{Event, Handled};
use crate::flex_axis::{cross_offset, event_point, resolved_cross, Axis};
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
        let pad = self.padding.sanitized();
        let gap = non_neg(self.gap);
        let inner = Size::new(
            (non_neg(max.w) - pad.horizontal()).max(0.0),
            (non_neg(max.h) - pad.vertical()).max(0.0),
        );
        let total_gap = gap * self.children.len().saturating_sub(1) as f32;
        let avail_main = (axis.main(inner) - total_gap).max(0.0);
        let inner_cross = axis.cross(inner);
        let (sizes, slots) = self.measure_all(axis, cx, avail_main, inner_cross);
        self.place_children(axis, pad, gap, inner_cross, &sizes, &slots);
        self.size = self.total_size(axis, pad, total_gap, inner_cross, &sizes, &slots);
        self.size
    }

    fn measure_all(
        &mut self,
        axis: Axis,
        cx: &mut LayoutCx,
        avail_main: f32,
        inner_cross: f32,
    ) -> (Vec<Size>, Vec<f32>) {
        let mut sizes = vec![Size::ZERO; self.children.len()];
        let mut slots = vec![0.0_f32; self.children.len()];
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
        mut remaining: f32,
        inner_cross: f32,
        sizes: &mut [Size],
        slots: &mut [f32],
    ) -> (f32, f32) {
        let mut total_flex = 0.0_f32;
        for (idx, child) in self.children.iter_mut().enumerate() {
            if child.flex > 0.0 {
                total_flex += child.flex;
            } else {
                let sz = child.widget.layout(cx, axis.size(remaining, inner_cross));
                let main = non_neg(axis.main(sz));
                sizes[idx] = Size::new(non_neg(sz.w), non_neg(sz.h));
                slots[idx] = main;
                remaining = (remaining - main).max(0.0);
            }
        }
        (remaining, total_flex)
    }

    #[allow(clippy::too_many_arguments)]
    fn measure_flex(
        &mut self,
        axis: Axis,
        cx: &mut LayoutCx,
        flex_space: f32,
        inner_cross: f32,
        total_flex: f32,
        sizes: &mut [Size],
        slots: &mut [f32],
    ) {
        if total_flex <= 0.0 {
            return;
        }
        for (idx, child) in self.children.iter_mut().enumerate() {
            if child.flex > 0.0 {
                let share = flex_space * (child.flex / total_flex);
                let sz = child.widget.layout(cx, axis.size(share, inner_cross));
                sizes[idx] = Size::new(non_neg(sz.w), non_neg(sz.h));
                slots[idx] = share;
            }
        }
    }

    fn place_children(
        &mut self,
        axis: Axis,
        pad: Padding,
        gap: f32,
        inner_cross: f32,
        sizes: &[Size],
        slots: &[f32],
    ) {
        let cross_space = resolved_cross(self.align, axis, inner_cross, sizes);
        let (mut cursor, cross_origin) = axis.pad_start(pad);
        self.rects.resize(self.children.len(), Rect::ZERO);
        for (idx, (&sz, &slot)) in sizes.iter().zip(slots).enumerate() {
            let child_cross = axis.cross(sz);
            let offset = cross_offset(self.align, cross_space, child_cross);
            let placed = if self.align == CrossAlign::Stretch {
                cross_space
            } else {
                child_cross
            };
            self.rects[idx] = axis.rect(cursor, cross_origin + offset, axis.main(sz), placed);
            cursor += slot + gap;
        }
    }

    fn total_size(
        &self,
        axis: Axis,
        pad: Padding,
        total_gap: f32,
        inner_cross: f32,
        sizes: &[Size],
        slots: &[f32],
    ) -> Size {
        let used_main: f32 = slots.iter().sum();
        let used_cross = resolved_cross(self.align, axis, inner_cross, sizes);
        let (pad_main, pad_cross) = axis.pad_total(pad);
        axis.size(pad_main + used_main + total_gap, pad_cross + used_cross)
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
