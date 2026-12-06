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

/// `TextAt` draws one word at a fixed local point.
struct TextAt {
    id: NodeId,
    at: ofw_ui::Point,
}

impl Widget for TextAt {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        max
    }
    fn paint(&self, cx: &mut PaintCx) {
        let ink = cx.theme().ink;
        cx.draw_text("Sign", self.at, ofw_ui::TextStyle::Body, ink);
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
fn only_edges_within_a_hair_of_the_half_pixel_round_up() {
    // An edge on the half rounds up, but 10.49 is a real width below the half and stays 10.
    assert_eq!(Rect::new(0.0, 0.0, 10.5, 1.0).to_device(1.0).w, 11.0);
    assert_eq!(Rect::new(0.0, 0.0, 10.49, 1.0).to_device(1.0).w, 10.0);
}

#[test]
fn text_rounds_its_origin_like_rectangle_edges() {
    // At 1x, 63/128 of a point rounds up to pixel 1 for rectangles and clips, so text there must
    // land on the same pixel as text at half a point.
    let render = |x: f32| {
        let widget = TextAt {
            id: NodeId::next(),
            at: ofw_ui::Point::new(x, 4.0),
        };
        let mut app = App::new(Box::new(widget), Theme::light());
        app.resize(Size::new(60.0, 24.0), 1.0);
        app.render().pixels().to_vec()
    };
    assert!(render(63.0 / 128.0) == render(0.5), "text moved a pixel");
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
fn fixed_fractional_neighbours_meet_at_their_rounded_shared_edges() {
    let colors = [0x9A3B2E, 0x102F3B, 0x2F6B4F];
    for width in [10.2_f32, 10.4] {
        let row = colors.iter().fold(Row::new(), |row, &color| {
            let mut fill = Fill::new(color);
            fill.width = Some(width);
            row.push(fill)
        });
        let mut app = App::new(Box::new(row), Theme::light());
        app.resize(Size::new(100.0, 40.0), 1.5);
        let canvas = app.render();
        // Child k covers the device pixels between its two rounded logical edges, so the
        // children neither leave a gap nor overlap.
        let edge = |k: usize| (f64::from(width) * k as f64 * 1.5).round() as u32;
        for (k, &color) in colors.iter().enumerate() {
            for x in edge(k)..edge(k + 1) {
                assert_eq!(canvas.pixel(x, 10), 0xFF00_0000 | color, "{width} at x={x}");
            }
        }
    }
}

#[test]
fn neighbours_meeting_on_half_a_device_pixel_leave_no_seam() {
    let (red, blue) = (0x9A3B2E, 0x102F3B);
    // Each case puts the shared edge on half a device pixel: 1/6 + 59/6 points is 12.5 pixels
    // at 1.25x, and 1/3 + 5/3 points is 2.5 pixels.
    for (padding, width) in [(1.0_f32 / 6.0, 59.0_f32 / 6.0), (1.0 / 3.0, 5.0 / 3.0)] {
        let mut first = Fill::new(red);
        first.width = Some(width);
        let row = Row::new().push(first).push_flex(1.0, Fill::new(blue));
        let col = Column::new()
            .padding(Padding::new(0.0, 0.0, 0.0, padding))
            .push_flex(1.0, row);
        let mut app = App::new(Box::new(col), Theme::light());
        app.resize(Size::new(100.0, 40.0), 1.25);
        let canvas = app.render();
        let opaque = [0xFF00_0000 | red, 0xFF00_0000 | blue];
        let gaps: Vec<u32> = (1..=122)
            .filter(|&x| !opaque.contains(&canvas.pixel(x, 10)))
            .collect();
        assert!(gaps.is_empty(), "{width} leaves background at {gaps:?}");
    }
}

#[test]
fn the_last_flex_child_takes_the_rest_of_a_fractional_space() {
    let colors = [0x9A3B2E, 0x102F3B, 0x2F6B4F];
    let opaque = colors.map(|color| 0xFF00_0000 | color);
    // Each case gives the nested row a fractional width, and its padding covers no pixel.
    for (scale, fixed, padding) in [(1.0_f32, 10.6_f32, 0.6_f32), (1.5, 10.4, 0.4)] {
        let mut first = Fill::new(colors[0]);
        first.width = Some(fixed);
        let nested = Row::new()
            .padding(Padding::new(0.0, 0.0, 0.0, padding))
            .push_flex(1.0, Fill::new(colors[1]));
        let row = Row::new()
            .push(first)
            .push_flex(1.0, nested)
            .push_flex(1.0, Fill::new(colors[2]));
        let mut app = App::new(Box::new(row), Theme::light());
        app.resize(Size::new(100.0, 40.0), scale);
        let canvas = app.render();
        let gaps: Vec<u32> = (0..canvas.width())
            .filter(|&x| !opaque.contains(&canvas.pixel(x, 10)))
            .collect();
        assert!(gaps.is_empty(), "{scale}x leaves background at {gaps:?}");
    }
}
