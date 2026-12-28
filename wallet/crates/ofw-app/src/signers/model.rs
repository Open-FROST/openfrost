use crate::{Signer, SignerBadge};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, Event, EventCx, Handled, Label, LayoutCx,
    NodeId, PaintCx, Point, Rect, Row, Size, TextStyle, Theme, Widget,
};

const STYLE: TextStyle = TextStyle::Small;

pub(crate) struct Line {
    id: NodeId,
    model: Label,
    badge: Row,
    model_rect: Rect,
    badge_rect: Rect,
}

impl Line {
    pub fn new(s: &Signer, theme: &Theme) -> Self {
        let model = format!("{} {}", s.manufacturer, s.model);
        let badge = match s.badge {
            SignerBadge::Checked { .. } => Label::new("Checked").color(theme.ok),
            SignerBadge::NotChecked { .. } => Label::new("Not checked").muted(),
        };
        let separator = Label::new("  ·  ").style(STYLE).muted().decorative(true);
        Self {
            id: NodeId::next(),
            model: Label::new(model).preview().style(STYLE).muted(),
            badge: Row::new().push(separator).push(badge.style(STYLE)),
            model_rect: Rect::ZERO,
            badge_rect: Rect::ZERO,
        }
    }
}

impl Widget for Line {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        // Measure the trusted badge first. Only the device text may elide.
        let badge = self.badge.layout(cx, max);
        let available = Size::new((max.w - badge.w).max(0.), max.h);
        let model = self.model.layout(cx, available);
        self.model_rect = Rect::from_origin_size(Point::ZERO, model);
        self.badge_rect = Rect::from_origin_size(Point::new(model.w, 0.), badge);
        Size::new(model.w + badge.w, model.h.max(badge.h))
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(self.model_rect, &self.model);
        cx.paint_child(self.badge_rect, &self.badge);
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.model);
        b.with_origin(self.badge_rect.origin(), |b| {
            b.build_child(&self.badge);
        });
        None
    }

    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.model, &self.badge]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.model, &mut self.badge]
    }
}
