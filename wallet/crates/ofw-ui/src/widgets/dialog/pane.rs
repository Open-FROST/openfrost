//! A vertically scrollable page with the same focus reveal rules as a sheet.
use super::scroll::{
    is_descendant_or_self, paint_scrollbar, reflowed, scroll_to_keep_visible, Offsets, Reveal,
    EDGE_SLACK,
};
use crate::access::{A11ySnapshot, NodeIdMap};
use crate::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, Key,
    LayoutCx, NodeId, PaintCx, Point, Rect, Role, Size, Widget,
};

// Overlap pages so a whole amount clipped at one edge can paint on the next page.
const PAGE_FRACTION: f32 = 0.5;

/// A page whose minimum usable height grows with text size. Children get
/// wheel input first, so a nested table can still scroll its own rows.
pub struct ScrollPane {
    id: NodeId,
    page: Box<dyn Widget>,
    minimum: Option<f32>,
    groups: bool,
    page_fraction: f32,
    viewport: Size,
    content: Size,
    offset: f32,
    seen: Option<(NodeId, Rect, bool)>,
}

impl ScrollPane {
    /// Reserve at least `minimum` points at default text size.
    pub fn new(page: impl Widget + 'static, minimum: f32) -> Self {
        Self {
            id: NodeId::next(),
            page: Box::new(page),
            minimum: Some(minimum.max(0.0)),
            viewport: Size::ZERO,
            content: Size::ZERO,
            offset: 0.0,
            seen: None,
            groups: false,
            page_fraction: 1.,
        }
    }

    /// Use the natural height of fixed content. Pages with vertical flex
    /// children should use [Self::new] to supply a finite allocation.
    pub fn intrinsic(page: impl Widget + 'static) -> Self {
        Self {
            minimum: None,
            ..Self::new(page, 0.0)
        }
    }

    /// On focus, also reveal the immediate parent group if it fits.
    /// Use this for cards with a single action and important context.
    pub fn reveal_groups(mut self) -> Self {
        self.groups = true;
        self
    }

    /// Move half a viewport per keyboard page so whole lines can come into view.
    pub fn overlapping_pages(mut self) -> Self {
        self.page_fraction = PAGE_FRACTION;
        self
    }
    fn limit(&self) -> f32 {
        (self.content.h - self.viewport.h).max(0.0)
    }
    fn bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.viewport)
    }
    fn rect(&self) -> Rect {
        Rect::new(0.0, -self.offset, self.content.w, self.content.h)
    }

    pub(super) fn reveal(
        &mut self,
        snap: &A11ySnapshot,
        ids: &NodeIdMap,
        id: NodeId,
        reveal: Reveal,
        offsets: &Offsets,
    ) -> f32 {
        let pane = ids.resolve_live(self.id);
        if !is_descendant_or_self(snap, id, pane) {
            self.seen = None;
            return 0.0;
        }
        let target = snap
            .node(id)
            .and_then(|n| n.relations.active_descendant)
            .unwrap_or(id);
        let (Some(node), Some(page)) = (snap.node(target), snap.node(pane)) else {
            return 0.0;
        };
        let context = node
            .parent
            .filter(|&p| self.groups && p != pane)
            .and_then(|p| snap.node(p))
            .filter(|p| p.role == Role::Group && p.bounds.h <= self.viewport.h);
        let area = offsets.bounds(snap, context.unwrap_or(node));
        let bounds = self.with_error(snap, pane, node, area, offsets);
        let rect = bounds.translate(Point::new(0.0, self.offset - page.bounds.y));
        self.scroll_to(target, rect, reveal)
    }
    // Keep an adjacent error in view along with its invalid field.
    fn with_error(
        &self,
        snap: &A11ySnapshot,
        pane: NodeId,
        node: &A11yNode,
        bounds: Rect,
        offsets: &Offsets,
    ) -> Rect {
        if !self.groups || !node.states.contains(crate::States::INVALID) {
            return bounds;
        }
        node.relations
            .described_by
            .iter()
            .copied()
            .filter(|&id| is_descendant_or_self(snap, id, pane))
            .filter_map(|id| snap.node(id))
            .map(|hint| bounds.union(offsets.bounds(snap, hint)))
            .find(|area| area.h <= self.viewport.h)
            .unwrap_or(bounds)
    }
    fn scroll_to(&mut self, target: NodeId, rect: Rect, reveal: Reveal) -> f32 {
        let fresh = self.seen.is_none_or(|p| p.0 != target);
        let reflow = self.seen.is_some_and(|p| p.2 && reflowed(p.1, rect));
        let before = self.offset;
        if reveal.scrolls(fresh, reflow) {
            self.offset = scroll_to_keep_visible(before, self.viewport.h, self.limit(), rect);
        }
        let shown = rect.y >= self.offset - EDGE_SLACK
            && rect.bottom() <= self.offset + self.viewport.h + EDGE_SLACK;
        self.seen = Some((target, rect, shown));
        before - self.offset
    }
}

impl Widget for ScrollPane {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.viewport = max;
        let height = self
            .minimum
            .map_or(f32::MAX, |h| max.h.max(h * cx.theme().text_scale));
        self.content = self.page.layout(cx, Size::new(max.w, height));
        self.offset = self.offset.min(self.limit());
        self.viewport
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.push_clip(self.bounds());
        cx.paint_child(self.rect(), self.page.as_ref());
        paint_scrollbar(cx, self.bounds(), self.offset, self.content.h);
        cx.pop_clip();
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self)
            || crate::flex_axis::event_point(ev).is_some_and(|at| !self.bounds().contains(at))
        {
            return Handled::No;
        }
        if cx
            .dispatch_child(self.rect(), self.page.as_mut(), ev)
            .is_handled()
        {
            return Handled::Yes;
        }
        if cx.has_live_capture() {
            return Handled::No;
        }
        self.scroll(cx, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = A11yNode::new(
            self.id,
            Role::Group,
            "Scrollable content",
            b.bounds(self.viewport),
        );
        Some(b.with_node(node, |b| {
            b.with_clip(self.bounds(), |b| {
                b.with_origin(self.rect().origin(), |b| {
                    b.build_child(self.page.as_ref());
                })
            })
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.page.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.page.as_mut()]
    }
}

impl ScrollPane {
    fn scroll(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let delta = match *ev {
            Event::Scroll { at, dy, .. } if self.bounds().contains(at) && dy.is_finite() => dy,
            Event::Key {
                key: Key::PageDown,
                mods,
                down: true,
            } if !mods.any() => self.viewport.h * self.page_fraction,
            Event::Key {
                key: Key::PageUp,
                mods,
                down: true,
            } if !mods.any() => -self.viewport.h * self.page_fraction,
            _ => return Handled::No,
        };
        let next = (self.offset + delta).clamp(0.0, self.limit());
        if next == self.offset {
            return Handled::No;
        }
        self.offset = next;
        cx.request_layout(self);
        Handled::Yes
    }
}
