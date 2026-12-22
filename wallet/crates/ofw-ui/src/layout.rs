//! This module provides [`Row`] and [`Column`] linear layout containers with gap, padding and
//! per-child flex weights.

use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId, Role};
use crate::event::{Event, Handled};
use crate::flex::Linear;
use crate::flex_axis::Axis;
use crate::geometry::{Padding, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

/// `CrossAlign` aligns children along the axis perpendicular to a [`Row`] or [`Column`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrossAlign {
    /// This setting aligns children against the leading edge.
    #[default]
    Start,
    /// This setting centers children across the available space.
    Center,
    /// This setting aligns children against the trailing edge.
    End,
    /// This setting expands the container cross axis to fill available space while keeping each
    /// child's rectangle equal to its laid-out size.
    Stretch,
}

/// `Row` arranges children left to right with optional gap, padding and flex weights.
pub struct Row {
    inner: Linear,
}

impl Row {
    /// `new` creates an empty horizontal container.
    pub fn new() -> Row {
        Row {
            inner: Linear::new(),
        }
    }

    /// `gap` sets the horizontal spacing between adjacent children in logical points.
    pub fn gap(mut self, gap: f32) -> Row {
        self.inner.gap = gap;
        self
    }

    /// `padding` sets the inner padding around the row content.
    pub fn padding(mut self, padding: impl Into<Padding>) -> Row {
        self.inner.padding = padding.into();
        self
    }

    /// `align` sets vertical alignment of children across the row height.
    pub fn align(mut self, align: CrossAlign) -> Row {
        self.inner.align = align;
        self
    }

    /// `with_id` assigns an explicit [`NodeId`] to this container.
    pub fn with_id(mut self, id: NodeId) -> Row {
        self.inner.id = id;
        self
    }

    /// `with_a11y` makes this container emit a semantic node with `role` and `name`.
    pub fn with_a11y(mut self, role: Role, name: impl Into<String>) -> Row {
        self.inner.role = Some((role, container_name(role, &name.into())));
        self
    }

    /// `push` appends a fixed-size child widget with zero flex weight.
    pub fn push(self, child: impl Widget + 'static) -> Row {
        self.push_boxed(Box::new(child))
    }

    /// `push_flex` appends a child widget sharing remaining width by `flex` weight.
    pub fn push_flex(self, flex: f32, child: impl Widget + 'static) -> Row {
        self.push_flex_boxed(flex, Box::new(child))
    }

    /// `push_boxed` appends a boxed fixed-size child widget.
    pub fn push_boxed(self, child: Box<dyn Widget>) -> Row {
        self.push_flex_boxed(0.0, child)
    }

    /// `push_flex_boxed` appends a boxed child widget with `flex` weight.
    pub fn push_flex_boxed(mut self, flex: f32, child: Box<dyn Widget>) -> Row {
        self.inner.push(flex, child);
        self
    }

    /// `child_rect` returns the laid-out local rectangle of child `index`, when present.
    pub fn child_rect(&self, index: usize) -> Option<Rect> {
        self.inner.rects.get(index).copied()
    }

    /// `child_rects` returns the laid-out local rectangles of every child in order.
    pub fn child_rects(&self) -> &[Rect] {
        &self.inner.rects
    }

    /// `size` returns the most recently laid-out size of the row.
    pub fn size(&self) -> Size {
        self.inner.size
    }
}

impl Default for Row {
    fn default() -> Row {
        Row::new()
    }
}

impl Widget for Row {
    fn id(&self) -> NodeId {
        self.inner.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inner.layout(Axis::Horizontal, cx, max)
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.inner.paint(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.inner.event(cx, ev)
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.inner.build_a11y(builder)
    }

    // A container acts on nothing. The toolkit sends each child's actions to that child, so a
    // container that forwarded one would only hand a child an action on the container's node.
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        self.inner.children()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.inner.children_mut()
    }
}

/// `Column` arranges children top to bottom with optional gap, padding and flex weights.
pub struct Column {
    inner: Linear,
}

impl Column {
    /// `new` creates an empty vertical container.
    pub fn new() -> Column {
        Column {
            inner: Linear::new(),
        }
    }

    /// `gap` sets the vertical spacing between adjacent children in logical points.
    pub fn gap(mut self, gap: f32) -> Column {
        self.inner.gap = gap;
        self
    }

    /// `padding` sets the inner padding around the column content.
    pub fn padding(mut self, padding: impl Into<Padding>) -> Column {
        self.inner.padding = padding.into();
        self
    }

    /// `align` sets horizontal alignment of children across the column width.
    pub fn align(mut self, align: CrossAlign) -> Column {
        self.inner.align = align;
        self
    }

    /// `with_id` assigns an explicit [`NodeId`] to this container.
    pub fn with_id(mut self, id: NodeId) -> Column {
        self.inner.id = id;
        self
    }

    /// `with_a11y` makes this container emit a semantic node with `role` and `name`.
    pub fn with_a11y(mut self, role: Role, name: impl Into<String>) -> Column {
        self.inner.role = Some((role, container_name(role, &name.into())));
        self
    }

    /// `push` appends a fixed-size child widget with zero flex weight.
    pub fn push(self, child: impl Widget + 'static) -> Column {
        self.push_boxed(Box::new(child))
    }

    /// `push_flex` appends a child widget sharing remaining height by `flex` weight.
    pub fn push_flex(self, flex: f32, child: impl Widget + 'static) -> Column {
        self.push_flex_boxed(flex, Box::new(child))
    }

    /// `push_boxed` appends a boxed fixed-size child widget.
    pub fn push_boxed(self, child: Box<dyn Widget>) -> Column {
        self.push_flex_boxed(0.0, child)
    }

    /// `push_flex_boxed` appends a boxed child widget with `flex` weight.
    pub fn push_flex_boxed(mut self, flex: f32, child: Box<dyn Widget>) -> Column {
        self.inner.push(flex, child);
        self
    }

    /// `child_rect` returns the laid-out local rectangle of child `index`, when present.
    pub fn child_rect(&self, index: usize) -> Option<Rect> {
        self.inner.rects.get(index).copied()
    }

    /// `child_rects` returns the laid-out local rectangles of every child in order.
    pub fn child_rects(&self) -> &[Rect] {
        &self.inner.rects
    }

    /// `size` returns the most recently laid-out size of the column.
    pub fn size(&self) -> Size {
        self.inner.size
    }
}

impl Default for Column {
    fn default() -> Column {
        Column::new()
    }
}

impl Widget for Column {
    fn id(&self) -> NodeId {
        self.inner.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inner.layout(Axis::Vertical, cx, max)
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.inner.paint(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.inner.event(cx, ev)
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.inner.build_a11y(builder)
    }

    // A container acts on nothing. The toolkit sends each child's actions to that child, so a
    // container that forwarded one would only hand a child an action on the container's node.
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        self.inner.children()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.inner.children_mut()
    }
}

fn container_name(role: Role, raw: &str) -> crate::A11yText {
    let fallback = match role {
        Role::Text | Role::Separator | Role::Cell => "",
        _ => role.as_str(),
    };
    crate::access_escape::a11y_label(raw, fallback)
}
