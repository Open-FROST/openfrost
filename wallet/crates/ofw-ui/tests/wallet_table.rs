#![forbid(unsafe_code)]

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, LayoutCx, NodeId,
    PaintCx, Point, Rect, Role, Size, Theme, Widget,
};

const AMOUNT: &str = "21000000.00000000 BTC";
const SATS: i64 = 2_100_000_000_000_000;
struct Amount(bool);
impl TableModel for Amount {
    fn rows(&self) -> usize {
        1
    }
    fn revision(&self) -> u64 {
        0
    }
    fn row_key(&self, _: usize) -> u64 {
        1
    }
    fn cell(&self, _: usize, _: usize) -> String {
        if self.0 {
            AMOUNT.into()
        } else {
            String::new()
        }
    }
    fn cell_integer(&self, _: usize, _: usize) -> Option<i64> {
        self.0.then_some(SATS)
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

struct Clip(NodeId, Table, Rect, Size);
impl Widget for Clip {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.3 = self.1.layout(cx, max);
        self.3
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.push_clip(self.2);
        cx.paint_child(Rect::from_origin_size(Point::ZERO, self.3), &self.1);
        cx.pop_clip();
    }
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.1)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.1]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.1]
    }
}

fn clipped(align: Align, clip: Rect, scale: f32, show: bool) -> App {
    let col = Column {
        title: "Amount".into(),
        width: 220.0,
        min_width: 200.0,
        align,
        sortable: false,
    };
    let table = Table::new(vec![col], Box::new(Amount(show)));
    let mut app = App::new(
        Box::new(Clip(NodeId::next(), table, clip, Size::ZERO)),
        Theme::light(),
    );
    app.resize(Size::new(220.0, 80.0), scale);
    app
}

#[test]
fn clipping_any_edge_never_paints_a_partial_integer() {
    for scale in [1.0, 2.0] {
        for align in [Align::Left, Align::Center, Align::Right] {
            for clip in [
                Rect::new(104.0, 0.0, 116.0, 80.0),
                Rect::new(0.0, 0.0, 104.0, 80.0),
                Rect::new(0.0, 46.0, 220.0, 34.0),
                Rect::new(0.0, 0.0, 220.0, 46.0),
            ] {
                let mut app = clipped(align, clip, scale, true);
                let mut blank = clipped(align, clip, scale, false);
                let snap = app.a11y_snapshot();
                let cell = snap.nodes.iter().find(|n| n.role == Role::Cell).unwrap();
                assert_eq!(cell.value, Some(A11yValue::int(SATS, AMOUNT)));
                assert!(
                    app.render().pixels() == blank.render().pixels(),
                    "{clip:?} {align:?} {scale}"
                );
            }
        }
    }
}
