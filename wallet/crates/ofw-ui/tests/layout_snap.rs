//! These tests hold device-pixel snapping in `Row` and `Column` at fractional scales.

mod common;

use common::TestBox;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Color, Column, Event, EventCx, Handled,
    LayoutCx, NodeId, Padding, PaintCx, Rect, Row, Size, Theme, Widget,
};

/// `Fill` takes all the space it gets and paints it in one opaque colour.
struct Fill {
    id: NodeId,
    color: Color,
    size: Size,
    width: Option<f32>,
}

impl Fill {
    fn new(color: u32) -> Fill {
        Fill {
            id: NodeId::next(),
            color: Color::hex(color),
            size: Size::ZERO,
            width: None,
        }
    }
}

impl Widget for Fill {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(self.width.map_or(max.w, |w| w.min(max.w)), max.h);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rect(Rect::new(0.0, 0.0, self.size.w, self.size.h), self.color);
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn a_snapped_flex_share_never_exceeds_the_space_it_divides() {
    let id = NodeId::next();
    let row = Row::new().push_flex(1.0, TestBox::fill(id, "Fill"));
    let mut app = App::new(Box::new(row), Theme::light());
    app.resize(Size::new(100.5, 40.0), 1.5);
    let bounds = app.a11y_snapshot().node(id).unwrap().bounds;
    assert!(
        bounds.right() <= 100.5,
        "the child laid out {} wide",
        bounds.w
    );
}

#[test]
fn neighbours_inside_a_fractional_padding_leave_no_seam_at_1_5x() {
    let (red, blue) = (0x9A3B2E, 0x102F3B);
    let mut first = Fill::new(red);
    first.width = Some(7.0 / 3.0);
    let row = Row::new().push(first).push_flex(1.0, Fill::new(blue));
    let col = Column::new()
        .padding(Padding::new(0.0, 0.0, 0.0, 1.0 / 3.0))
        .push_flex(1.0, row);
    let mut app = App::new(Box::new(col), Theme::light());
    app.resize(Size::new(100.0, 40.0), 1.5);
    let canvas = app.render();
    let opaque = [0xFF00_0000 | red, 0xFF00_0000 | blue];
    let gaps: Vec<u32> = (1..=148)
        .filter(|&x| !opaque.contains(&canvas.pixel(x, 10)))
        .collect();
    assert!(
        gaps.is_empty(),
        "background shows at device columns {gaps:?}"
    );
}
