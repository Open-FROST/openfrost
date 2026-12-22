use super::{paint_icons::paint_card_frame, SignerTile};
use crate::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Button, Column, CrossAlign, Event,
    EventCx, Handled, Label, LayoutCx, NodeId, Padding, PaintCx, Point, Rect, Role, Row, Size,
    TextStyle, Widget,
};

const INSET: f32 = 12.;
const VERTICAL: f32 = 8.;
const LEADING: f32 = 3.;

/// A signer card with a single button or selection control.
pub struct SignerOverview {
    id: NodeId,
    name: crate::A11yText,
    row: Row,
    size: Size,
}

impl SignerTile {
    /// Display the signer's name and status lines outside a signing session.
    /// The caller supplies the model, badge and next steps in `lines`.
    pub fn overview(slot: u16, nickname: &str, lines: Column, details: Button) -> SignerOverview {
        Self::card(slot, nickname, lines, details)
    }

    /// Pick a signer without claiming a hardware assurance level or a response.
    pub fn choice(
        slot: u16,
        nickname: &str,
        lines: Column,
        id: NodeId,
        checked: bool,
        change: impl FnMut(&dyn Widget, bool, &mut EventCx) + 'static,
    ) -> SignerOverview {
        let check = super::check::SignerCheckBox::new(format!("Select Signer {slot}"), checked)
            .with_id(id)
            .on_toggle(change);
        Self::card(slot, nickname, lines, check)
    }

    /// Show a signer with a trailing action, selection control or read-only response.
    pub fn card(
        slot: u16,
        nickname: &str,
        lines: Column,
        details: impl Widget + 'static,
    ) -> SignerOverview {
        let title = Label::new(nickname)
            .style(TextStyle::Strong)
            .decorative(true);
        let body = Column::new().gap(LEADING).push(title).push(lines);
        let row = Row::new()
            .padding(Padding::xy(INSET, VERTICAL))
            .gap(INSET)
            .align(CrossAlign::Center)
            .push_flex(1., body)
            .push(details);
        SignerOverview {
            id: NodeId::next(),
            name: crate::widgets::signer_name(slot, nickname),
            row,
            size: Size::ZERO,
        }
    }
}

impl SignerOverview {
    /// Keep the group identity with the slot on refresh.
    pub fn with_id(mut self, id: NodeId) -> Self {
        self.id = id;
        self
    }
    fn bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }
}

impl Widget for SignerOverview {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.row.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.push_clip(self.bounds());
        paint_card_frame(cx, self.bounds(), false, false);
        cx.paint_child(self.bounds(), &self.row);
        cx.pop_clip();
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(self.bounds(), &mut self.row, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let group = A11yNode::new(self.id, Role::Group, &self.name, b.bounds(self.size));
        Some(b.with_node(group, |b| {
            b.with_clip(self.bounds(), |b| {
                b.build_child(&self.row);
            })
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.row]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.row]
    }
}
