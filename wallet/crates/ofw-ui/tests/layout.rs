mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{PointerProbe, TestBox};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, AppEffect, Column,
    CrossAlign, Cursor, Event, EventCx, Handled, LayoutCx, MenuEntry, MenuSpec, Mods, MouseButton,
    NodeId, NodeIdMap, Padding, PaintCx, Point, Rect, Role, Row, Size, Theme, Widget,
};

#[test]
fn row_with_flex_one_to_two_in_300_points_gives_100_and_200() {
    let mut ids = NodeIdMap::new();
    let _win = ids.id_for_key(A11yKey::widget("window"));
    let left_id = ids.id_for_key(A11yKey::widget("left"));
    let right_id = ids.id_for_key(A11yKey::widget("right"));
    let row = Row::new()
        .push_flex(1.0, TestBox::fill(left_id, "Left"))
        .push_flex(2.0, TestBox::fill(right_id, "Right"));
    let mut app = App::with_id_map(Box::new(row), Theme::light(), ids);
    app.resize(Size::new(300.0, 100.0), 1.0);
    let snap = app.a11y_snapshot();
    assert_eq!(
        snap.node(left_id).unwrap().bounds,
        Rect::new(0.0, 0.0, 100.0, 100.0)
    );
    assert_eq!(
        snap.node(right_id).unwrap().bounds,
        Rect::new(100.0, 0.0, 200.0, 100.0)
    );
}

#[test]
fn padding_and_gap_apply_to_row_and_column() {
    let mut ids = NodeIdMap::new();
    let (a, b, c) = (
        ids.id_for_key(A11yKey::widget("a")),
        ids.id_for_key(A11yKey::widget("b")),
        ids.id_for_key(A11yKey::widget("c")),
    );
    let row = Row::new()
        .padding(Padding::xy(10.0, 6.0))
        .gap(20.0)
        .push_flex(1.0, TestBox::fill(a, "A"))
        .push_flex(2.0, TestBox::fill(b, "B"));
    let col = Column::new()
        .padding(Padding::all(12.0))
        .gap(8.0)
        .push(TestBox::fixed(c, "Header", Size::new(400.0, 40.0)))
        .push_flex(1.0, row);
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(364.0, 200.0), 1.0);
    let snap = app.a11y_snapshot();
    assert_eq!(
        snap.node(c).unwrap().bounds,
        Rect::new(12.0, 12.0, 340.0, 40.0)
    );
    assert_eq!(
        snap.node(a).unwrap().bounds,
        Rect::new(22.0, 66.0, 100.0, 116.0)
    );
    assert_eq!(
        snap.node(b).unwrap().bounds,
        Rect::new(142.0, 66.0, 200.0, 116.0)
    );
}

#[test]
fn cross_alignment_positions_children_in_row_and_column() {
    let mut ids = NodeIdMap::new();
    let (a, b) = (
        ids.id_for_key(A11yKey::widget("a")),
        ids.id_for_key(A11yKey::widget("b")),
    );
    let row = Row::new()
        .align(CrossAlign::Center)
        .push(TestBox::fixed(a, "Short", Size::new(40.0, 20.0)))
        .push(TestBox::fixed(b, "Tall", Size::new(40.0, 60.0)));
    let mut app = App::with_id_map(Box::new(row), Theme::light(), ids);
    app.resize(Size::new(200.0, 100.0), 1.0);
    assert_eq!(
        app.a11y_snapshot().node(a).unwrap().bounds,
        Rect::new(0.0, 20.0, 40.0, 20.0)
    );

    let mut ids2 = NodeIdMap::new();
    let c = ids2.id_for_key(A11yKey::widget("c"));
    let col = Column::new()
        .align(CrossAlign::End)
        .push(TestBox::fixed(c, "Narrow", Size::new(50.0, 20.0)))
        .push(TestBox::fixed(
            NodeId::next(),
            "Wide",
            Size::new(100.0, 20.0),
        ));
    let mut app2 = App::with_id_map(Box::new(col), Theme::light(), ids2);
    app2.resize(Size::new(200.0, 100.0), 1.0);
    assert_eq!(app2.a11y_snapshot().node(c).unwrap().bounds.x, 50.0);
}

#[test]
fn resizing_re_lays_out_the_tree_and_scales_the_canvas() {
    let mut ids = NodeIdMap::new();
    let (left, right) = (
        ids.id_for_key(A11yKey::widget("l")),
        ids.id_for_key(A11yKey::widget("r")),
    );
    let row = Row::new()
        .push_flex(1.0, TestBox::fill(left, "Left"))
        .push_flex(2.0, TestBox::fill(right, "Right"));
    let mut app = App::with_id_map(Box::new(row), Theme::light(), ids);

    app.resize(Size::new(300.0, 100.0), 1.0);
    assert_eq!(app.a11y_snapshot().node(right).unwrap().bounds.w, 200.0);
    assert_eq!((app.render().width(), app.render().height()), (300, 100));

    app.resize(Size::new(600.0, 200.0), 2.0);
    assert_eq!(
        app.a11y_snapshot().node(left).unwrap().bounds,
        Rect::new(0.0, 0.0, 200.0, 200.0)
    );
    assert_eq!((app.render().width(), app.render().height()), (1200, 400));

    app.resize(Size::new(300.0, 100.0), 1.5);
    assert_eq!((app.render().width(), app.render().height()), (450, 150));
}

#[test]
fn pointer_translation_capture_effects_and_text_painting_work() {
    let mut ids = NodeIdMap::new();
    let probe_id = ids.id_for_key(A11yKey::widget("probe"));
    let points = Rc::new(RefCell::new(Vec::new()));
    let col = Column::new()
        .padding(Padding::all(20.0))
        .push(PointerProbe::new(
            probe_id,
            Size::new(80.0, 32.0),
            points.clone(),
        ));
    let mut app = App::with_id_map(Box::new(col), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 2.0);
    let fx = app.handle(Event::MouseDown {
        at: Point::new(25.0, 26.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert!(fx.contains(&AppEffect::SetCursor(Cursor::Pointer)));
    assert!(fx.contains(&AppEffect::Clipboard("copied".into())));
    app.handle(Event::MouseMove {
        at: Point::new(150.0, 90.0),
        mods: Mods::NONE,
    });
    app.handle(Event::MouseUp {
        at: Point::new(150.0, 90.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    app.handle(Event::MouseMove {
        at: Point::new(180.0, 100.0),
        mods: Mods::NONE,
    });
    assert_eq!(
        *points.borrow(),
        vec![
            Point::new(5.0, 6.0),
            Point::new(130.0, 70.0),
            Point::new(130.0, 70.0)
        ]
    );
    let menu_fx = app.handle(Event::MouseDown {
        at: Point::new(28.0, 30.0),
        button: MouseButton::Right,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert!(menu_fx.iter().any(|fx| matches!(
        fx,
        AppEffect::ShowMenu { spec, at, .. }
            if *spec == MenuSpec { items: vec![MenuEntry::Separator] }
                && *at == Point::new(28.0, 30.0)
    )));
    let canvas = app.render();
    let mut interior_ink = 0usize;
    for y in 46..98 {
        for x in 46..194 {
            if canvas.pixel(x, y) != 0xFFF6_F8F9 {
                interior_ink += 1;
            }
        }
    }
    assert!(
        interior_ink > 0,
        "draw_text must paint glyphs inside border"
    );
    assert_eq!(
        canvas.pixel(40, 40),
        0xFF10_2F3B,
        "stroke_rect paints border corner"
    );
    assert_eq!(
        canvas.pixel(39, 39),
        0xFFFF_FFFF,
        "drawing stays inside widget bounds"
    );
}

#[test]
fn captured_pointer_events_reach_a_widget_without_a_node_in_its_own_coordinates() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let col = Column::new()
        .padding(Padding::all(20.0))
        .push(PointerProbe::hidden(
            NodeId::next(),
            Size::new(80.0, 32.0),
            points.clone(),
        ));
    let mut app = App::new(Box::new(col), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(Event::MouseDown {
        at: Point::new(25.0, 26.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    app.handle(Event::MouseMove {
        at: Point::new(150.0, 90.0),
        mods: Mods::NONE,
    });
    app.handle(Event::MouseUp {
        at: Point::new(160.0, 95.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    assert_eq!(
        *points.borrow(),
        vec![
            Point::new(5.0, 6.0),
            Point::new(130.0, 70.0),
            Point::new(140.0, 75.0)
        ]
    );
}

/// `Drawer` routes pointer events to its child and hides the child on the Cancel action.
struct Drawer {
    id: NodeId,
    open: bool,
    child: Box<dyn Widget>,
}

impl Widget for Drawer {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !self.open {
            return Handled::No;
        }
        cx.dispatch_child(Rect::new(0.0, 0.0, 80.0, 32.0), &mut *self.child, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Group,
            "Drawer",
            b.bounds(Size::new(80.0, 32.0)),
        );
        node.actions.cancel = true;
        node.actions.expand = true;
        Some(b.with_node(node, |b| {
            if self.open {
                let _ = b.build_child(self.child.as_ref());
            }
        }))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        match a {
            A11yAction::Cancel if id == self.id => self.open = false,
            A11yAction::Expand if id == self.id => self.open = true,
            _ => return A11yResult::Unsupported,
        }
        A11yResult::Handled
    }
    fn children(&self) -> Vec<&dyn Widget> {
        if self.open {
            vec![self.child.as_ref()]
        } else {
            Vec::new()
        }
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.open {
            vec![self.child.as_mut()]
        } else {
            Vec::new()
        }
    }
}

#[test]
fn a_new_root_ends_the_capture_even_for_a_widget_with_the_same_id() {
    let id = NodeId::next();
    let (first, second) = (
        Rc::new(RefCell::new(Vec::new())),
        Rc::new(RefCell::new(Vec::new())),
    );
    let probe = |points: &Rc<RefCell<Vec<Point>>>| {
        Column::new().push(PointerProbe::new(id, Size::new(80.0, 32.0), points.clone()))
    };
    let mut app = App::new(Box::new(probe(&first)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let at = Point::new(10.0, 10.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    let _ = app.set_root(Box::new(probe(&second)));
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    assert!(
        second.borrow().is_empty(),
        "the new widget got the old press's release"
    );
}

#[test]
fn a_capture_taken_under_an_alias_keeps_its_widget() {
    let key = A11yKey::widget("handle");
    let points = Rc::new(RefCell::new(Vec::new()));
    let mut ids = NodeIdMap::new();
    let (drawer, id) = (
        ids.id_for_key(A11yKey::widget("drawer")),
        ids.id_for_key(key.clone()),
    );
    let probe = PointerProbe::new(id, Size::new(80.0, 32.0), points.clone()).capturing_by(key);
    let root = Drawer {
        id: drawer,
        open: true,
        child: Box::new(probe),
    };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);
    // Closing and reopening before the bridge releases the id gives the probe an alias.
    let _ = app.perform_a11y(drawer, A11yAction::Cancel, None);
    let _ = app.perform_a11y(drawer, A11yAction::Expand, None);
    let at = Point::new(10.0, 10.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    app.handle(Event::MouseMove {
        at: Point::new(150.0, 90.0),
        mods: Mods::NONE,
    });
    assert_eq!(points.borrow().len(), 2, "the captured move was swallowed");
}

#[test]
fn a_capture_ends_when_an_accessibility_action_removes_its_widget() {
    let key = A11yKey::widget("handle");
    let (first, second) = (
        Rc::new(RefCell::new(Vec::new())),
        Rc::new(RefCell::new(Vec::new())),
    );
    let mut ids = NodeIdMap::new();
    let (drawer, id) = (
        ids.id_for_key(A11yKey::widget("drawer")),
        ids.id_for_key(key.clone()),
    );
    let probe = PointerProbe::new(id, Size::new(80.0, 32.0), first.clone());
    let root = Drawer {
        id: drawer,
        open: true,
        child: Box::new(probe),
    };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);
    let at = Point::new(10.0, 10.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert_eq!(first.borrow().len(), 1);
    let _ = app.perform_a11y(drawer, A11yAction::Cancel, None);
    let _ = app.take_a11y_events();
    app.release_destroyed_a11y(&[id]);
    let reclaimed = app.id_for_key(key);
    let fresh = PointerProbe::new(reclaimed, Size::new(80.0, 32.0), second.clone());
    let _ = app.set_root(Box::new(Column::new().push(fresh)));
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    assert!(
        second.borrow().is_empty(),
        "the new widget got the old press's release"
    );
}

#[test]
fn a_capture_ends_with_its_widget_even_when_a_new_widget_reclaims_the_id() {
    let key = A11yKey::widget("handle");
    let (first, second) = (
        Rc::new(RefCell::new(Vec::new())),
        Rc::new(RefCell::new(Vec::new())),
    );
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(key.clone());
    let probe = |id, points: &Rc<RefCell<Vec<Point>>>| {
        Column::new().push(PointerProbe::new(id, Size::new(80.0, 32.0), points.clone()))
    };
    let mut app = App::with_id_map(Box::new(probe(id, &first)), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);
    let at = Point::new(10.0, 10.0);
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    let _ = app.set_root(Box::new(Column::new()));
    let _ = app.take_a11y_events();
    app.release_destroyed_a11y(&[id]);
    let reclaimed = app.id_for_key(key);
    assert_eq!(reclaimed, id);
    let _ = app.set_root(Box::new(probe(reclaimed, &second)));
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    assert!(
        second.borrow().is_empty(),
        "the new widget got the old press's release"
    );
}

#[test]
fn a_release_whose_captured_widget_left_the_tree_reaches_no_other_widget() {
    let probe = |points: &Rc<RefCell<Vec<Point>>>| {
        Column::new().push(PointerProbe::new(
            NodeId::next(),
            Size::new(80.0, 32.0),
            points.clone(),
        ))
    };
    let (first, second) = (
        Rc::new(RefCell::new(Vec::new())),
        Rc::new(RefCell::new(Vec::new())),
    );
    let mut app = App::new(Box::new(probe(&first)), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    let at = Point::new(10.0, 10.0);
    let down = Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    };
    app.handle(down.clone());
    let _ = app.set_root(Box::new(probe(&second)));
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    assert!(
        second.borrow().is_empty(),
        "the new widget got a stray release"
    );
    app.handle(down);
    assert_eq!(
        second.borrow().len(),
        1,
        "routing resumes after the release"
    );
}

#[test]
fn a_one_point_border_covers_whole_pixels_at_1_5x() {
    let col = Column::new()
        .padding(Padding::all(10.0))
        .push(PointerProbe::new(
            NodeId::next(),
            Size::new(80.0, 32.0),
            Rc::new(RefCell::new(Vec::new())),
        ));
    let mut app = App::new(Box::new(col), Theme::light());
    app.resize(Size::new(140.0, 80.0), 1.5);
    let canvas = app.render();
    let (ink, fill) = (0xFF10_2F3B_u32, 0xFFF6_F8F9_u32);
    let row: Vec<u32> = (15..=17).map(|x| canvas.pixel(x, 40)).collect();
    assert_eq!(
        row,
        vec![ink, ink, fill],
        "1.5 pixels round to two whole pixels"
    );
}

#[test]
fn hostile_sizes_and_scales_never_panic() {
    let row = Row::new()
        .gap(-5.0)
        .padding(Padding::all(f32::NAN))
        .push_flex(f32::NAN, TestBox::fill(NodeId::next(), "A"))
        .push_flex(-1.0, TestBox::fill(NodeId::next(), "B"));
    let mut app = App::new(Box::new(row), Theme::light());
    for (size, scale) in [
        (Size::ZERO, 1.0),
        (Size::new(-10.0, 50.0), 1.0),
        (Size::new(f32::NAN, 100.0), 2.0),
        (Size::new(100.0, 100.0), 0.0),
        (Size::new(100.0, 100.0), f32::INFINITY),
    ] {
        app.resize(size, scale);
        let canvas = app.render();
        assert!(canvas.width() >= 1 && canvas.height() >= 1);
    }
}
