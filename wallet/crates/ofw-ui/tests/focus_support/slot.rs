use ofw_ui::*;

/// Bound the height of a child that takes all available space.
pub struct Slot {
    id: NodeId,
    height: f32,
    child: Box<dyn Widget>,
    size: Size,
}

impl Slot {
    pub fn new(height: f32, child: impl Widget) -> Self {
        Self {
            id: NodeId::next(),
            height,
            child: Box::new(child),
            size: Size::ZERO,
        }
    }
}

impl Widget for Slot {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(max.w, self.height.min(max.h));
        let _ = self.child.layout(cx, self.size);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_ref(),
        );
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_mut(),
            ev,
        )
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.child.as_ref())
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}
