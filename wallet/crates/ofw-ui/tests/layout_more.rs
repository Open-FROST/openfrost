mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::TestBox;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Color, CrossAlign,
    Event, EventCx, Handled, LayoutCx, Mods, MouseButton, NodeId, NodeIdMap, Padding, PaintCx,
    Point, Rect, Role, Row, Size, TextStyle, Theme, Widget,
};

struct SolidBox {
    id: NodeId,
    name: &'static str,
    color: Color,
    pref: Option<Size>,
    size: Size,
    clicks: Rc<RefCell<usize>>,
}

impl SolidBox {
    fn fill(id: NodeId, name: &'static str, color: Color) -> SolidBox {
        SolidBox {
            id,
            name,
            color,
            pref: None,
            size: Size::ZERO,
            clicks: Rc::new(RefCell::new(0)),
        }
    }

    fn fixed(
        id: NodeId,
        name: &'static str,
        color: Color,
        pref: Size,
        clicks: Rc<RefCell<usize>>,
    ) -> SolidBox {
        SolidBox {
            id,
            name,
            color,
            pref: Some(pref),
            size: Size::ZERO,
            clicks,
        }
    }
}

impl Widget for SolidBox {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = match self.pref {
            Some(p) => Size::new(p.w.min(max.w), p.h.min(max.h)),
            None => max,
        };
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rect(Rect::new(0.0, 0.0, self.size.w, self.size.h), self.color);
    }
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(ev, Event::MouseDown { .. }) {
            *self.clicks.borrow_mut() += 1;
            return Handled::Yes;
        }
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.add_leaf(A11yNode::new(
            self.id,
            Role::Group,
            self.name,
            b.bounds(self.size),
        )))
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

struct FractionalStrokeWidget(NodeId);

impl Widget for FractionalStrokeWidget {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        max
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.stroke_rect(Rect::new(0.25, 0.25, 20.0, 20.0), 1.0, cx.theme().ink);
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

struct ExtremeTextWidget {
    id: NodeId,
    at: Point,
}

impl Widget for ExtremeTextWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        max
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.draw_text("Send", self.at, TextStyle::Body, cx.theme().ink);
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
fn fractional_flex_boundaries_produce_no_seam_at_2x_and_strokes_stay_crisp() {
    let mut ids = NodeIdMap::new();
    let (l, r) = (
        ids.id_for_key(A11yKey::widget("left")),
        ids.id_for_key(A11yKey::widget("right")),
    );
    let left_color = Color::hex(0x102F3B);
    let right_color = Color::hex(0x2F6B4F);
    let row = Row::new()
        .push_flex(1.0, SolidBox::fill(l, "Left", left_color))
        .push_flex(2.0, SolidBox::fill(r, "Right", right_color));
    let mut app = App::with_id_map(Box::new(row), Theme::light(), ids);
    app.resize(Size::new(301.0, 20.0), 2.0);
    let canvas = app.render();
    let left_px = 0xFF10_2F3B_u32;
    let right_px = 0xFF2F_6B4F_u32;
    for x in 0..canvas.width() {
        let px = canvas.pixel(x, 10);
        assert!(
            px == left_px || px == right_px,
            "seam pixel {px:#010x} found at x={x}"
        );
    }

    let mut stroke_app = App::new(
        Box::new(FractionalStrokeWidget(NodeId::next())),
        Theme::light(),
    );
    stroke_app.resize(Size::new(40.0, 40.0), 2.0);
    let c = stroke_app.render();
    let white = 0xFFFF_FFFF_u32;
    let navy = 0xFF10_2F3B_u32;
    for x in 0..c.width() {
        let px = c.pixel(x, 10);
        assert!(
            px == white || px == navy,
            "blurred stroke pixel {px:#010x} at x={x}"
        );
    }
}

#[test]
fn huge_finite_flex_weights_gaps_padding_and_zero_max_stay_finite_and_bounded() {
    let mut ids = NodeIdMap::new();
    let (a, b) = (
        ids.id_for_key(A11yKey::widget("a")),
        ids.id_for_key(A11yKey::widget("b")),
    );
    let row = Row::new()
        .push_flex(f32::MAX, TestBox::fill(a, "A"))
        .push_flex(f32::MAX, TestBox::fill(b, "B"));
    let mut app = App::with_id_map(Box::new(row), Theme::light(), ids);
    app.resize(Size::new(300.0, 40.0), 1.0);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.node(a).unwrap().bounds.w, 150.0);
    assert_eq!(snap.node(b).unwrap().bounds.w, 150.0);

    let mut ids2 = NodeIdMap::new();
    let (g1, g2, g3, cont) = (
        ids2.id_for_key(A11yKey::widget("g1")),
        ids2.id_for_key(A11yKey::widget("g2")),
        ids2.id_for_key(A11yKey::widget("g3")),
        ids2.id_for_key(A11yKey::widget("cont")),
    );
    let huge_gap_row = Row::new()
        .with_id(cont)
        .with_a11y(Role::Group, "GapRow")
        .gap(f32::MAX)
        .padding(Padding::all(f32::MAX))
        .push(TestBox::fixed(g1, "G1", Size::new(20.0, 20.0)))
        .push(TestBox::fixed(g2, "G2", Size::new(20.0, 20.0)))
        .push(TestBox::fixed(g3, "G3", Size::new(20.0, 20.0)));
    let mut app2 = App::with_id_map(Box::new(huge_gap_row), Theme::light(), ids2);
    app2.resize(Size::new(200.0, 80.0), 1.0);
    let snap2 = app2.a11y_snapshot();
    snap2
        .validate()
        .expect("huge gap snapshot must be valid and finite");
    let cb = snap2.node(cont).unwrap().bounds;
    assert!(cb.w <= 200.0 && cb.h <= 80.0);

    let mut ids3 = NodeIdMap::new();
    let zero_cont = ids3.id_for_key(A11yKey::widget("zero"));
    let zero_row = Row::new()
        .with_id(zero_cont)
        .with_a11y(Role::Group, "Zero")
        .padding(12.0)
        .gap(8.0)
        .push(TestBox::fixed(NodeId::next(), "X", Size::new(20.0, 20.0)))
        .push(TestBox::fixed(NodeId::next(), "Y", Size::new(20.0, 20.0)));
    let mut app3 = App::with_id_map(Box::new(zero_row), Theme::light(), ids3);
    app3.resize(Size::ZERO, 1.0);
    assert_eq!(
        app3.a11y_snapshot().node(zero_cont).unwrap().bounds.size(),
        Size::ZERO
    );
}

#[test]
fn stretch_child_rect_matches_laid_out_size_and_center_snaps_to_pixels() {
    let mut ids = NodeIdMap::new();
    let btn_id = ids.id_for_key(A11yKey::widget("btn"));
    let clicks = Rc::new(RefCell::new(0));
    let row = Row::new().align(CrossAlign::Stretch).push(SolidBox::fixed(
        btn_id,
        "Fixed",
        Color::hex(0x102F3B),
        Size::new(40.0, 20.0),
        clicks.clone(),
    ));
    let mut app = App::with_id_map(Box::new(row), Theme::light(), ids);
    app.resize(Size::new(100.0, 100.0), 1.0);
    assert_eq!(
        app.a11y_snapshot().node(btn_id).unwrap().bounds,
        Rect::new(0.0, 0.0, 40.0, 20.0)
    );
    app.handle(Event::MouseDown {
        at: Point::new(10.0, 50.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert_eq!(
        *clicks.borrow(),
        0,
        "empty space below fixed child must not hit"
    );

    let mut ids2 = NodeIdMap::new();
    let (short_id, tall_id) = (
        ids2.id_for_key(A11yKey::widget("short")),
        ids2.id_for_key(A11yKey::widget("tall")),
    );
    let centered = Row::new()
        .align(CrossAlign::Center)
        .push(TestBox::fixed(short_id, "Short", Size::new(40.0, 19.0)))
        .push(TestBox::fixed(tall_id, "Tall", Size::new(40.0, 32.0)));
    let mut app2 = App::with_id_map(Box::new(centered), Theme::light(), ids2);
    app2.resize(Size::new(100.0, 50.0), 1.0);
    let y = app2.a11y_snapshot().node(short_id).unwrap().bounds.y;
    assert_eq!(
        y.fract(),
        0.0,
        "centered offset must land on whole pixel at 1x"
    );
}

#[test]
fn oversized_resize_clamps_coherently_and_extreme_text_never_panics_or_draws_nan() {
    let mut app = App::new(
        Box::new(TestBox::fill(NodeId::next(), "Root")),
        Theme::light(),
    );
    app.resize(Size::new(20_000.0, 100.0), 1.0);
    let size = app.size();
    let canvas = app.render();
    assert_eq!(canvas.width(), size.w.round() as u32);
    assert_eq!(canvas.height(), size.h.round() as u32);
    assert!(size.w <= 16_384.0 && size.w >= 1.0);

    let mut nan_app = App::new(
        Box::new(ExtremeTextWidget {
            id: NodeId::next(),
            at: Point::new(f32::NAN, 4.0),
        }),
        Theme::light(),
    );
    nan_app.resize(Size::new(100.0, 40.0), 1.0);
    let c = nan_app.render();
    assert!(
        c.pixels().iter().all(|&p| p == 0xFFFF_FFFF),
        "NaN text position must draw nothing"
    );

    for at in [Point::new(3.0e9, 4.0), Point::new(4.0, -3.0e9)] {
        let mut far = App::new(
            Box::new(ExtremeTextWidget {
                id: NodeId::next(),
                at,
            }),
            Theme::light(),
        );
        far.resize(Size::new(100.0, 40.0), 1.0);
        let _ = far.render();
    }
}

struct ClipAndRoundWidget {
    id: NodeId,
    clicks: Rc<RefCell<usize>>,
}

impl Widget for ClipAndRoundWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(500.0, 500.0)
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rounded_rect(Rect::new(0.0, 0.0, 40.0, 40.0), 6.0, cx.theme().ink);
        cx.push_clip(Rect::new(10.0, 10.0, 10.0, 10.0));
        cx.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0), cx.theme().ok);
        cx.pop_clip();
    }
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(ev, Event::MouseDown { .. }) {
            *self.clicks.borrow_mut() += 1;
            return Handled::Yes;
        }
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
fn clip_rounded_rect_and_oversized_child_clamping_work() {
    let clicks = Rc::new(RefCell::new(0));
    let row = Row::new()
        .push_flex(
            1.0,
            ClipAndRoundWidget {
                id: NodeId::next(),
                clicks: clicks.clone(),
            },
        )
        .push_flex(1.0, TestBox::fill(NodeId::next(), "Right"));
    let mut app = App::new(Box::new(row), Theme::light());
    app.resize(Size::new(100.0, 40.0), 1.0);
    app.handle(Event::MouseDown {
        at: Point::new(60.0, 20.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert_eq!(
        *clicks.borrow(),
        0,
        "oversized child rect must clamp to slot"
    );
    let canvas = app.render();
    let white = 0xFFFF_FFFF_u32;
    let navy = 0xFF10_2F3B_u32;
    let green = 0xFF2F_6B4F_u32;
    assert_eq!(canvas.pixel(0, 0), white, "rounded corner stays clear");
    assert_eq!(canvas.pixel(15, 15), green, "fill inside clip paints green");
    assert_eq!(canvas.pixel(25, 25), navy, "clip keeps outer fill navy");
}
