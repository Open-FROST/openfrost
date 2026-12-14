#![forbid(unsafe_code)]

use std::any::Any;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Button, Column,
    ColumnWidthDialog, Dialog, Event, EventCx, Handled, Key, LayoutCx, Mods, MouseButton, NodeId,
    NodeIdMap, PaintCx, Point, RailItem, Role, SecureTextField, SideRail, Size, States, Theme,
    Widget,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn key(k: Key) -> Event {
    Event::Key {
        key: k,
        mods: Mods::NONE,
        down: true,
    }
}

struct DisabledStop(NodeId);
impl Widget for DisabledStop {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(40.0, 20.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.0]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut n = A11yNode::new(self.0, Role::Button, "Off", b.bounds(Size::new(40.0, 20.0)));
        n.states.insert(States::FOCUSABLE | States::DISABLED);
        Some(b.add_leaf(n))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct TallFocusBox(NodeId);
impl Widget for TallFocusBox {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _: &mut LayoutCx, max: Size) -> Size {
        Size::new(max.w.min(200.0), 1200.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let sz = Size::new(160.0, 1200.0);
        let mut n = A11yNode::new(self.0, Role::Button, "Tall", b.bounds(sz));
        n.states.insert(States::FOCUSABLE);
        Some(b.add_leaf(n))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn scroll_offset(app: &App) -> f32 {
    (app.root() as &dyn Any)
        .downcast_ref::<Dialog>()
        .unwrap()
        .scroll_offset()
}

fn stacked_dialog(hd: NodeId, b0: NodeId) -> Dialog {
    let mut col = Column::new().gap(10.0);
    for i in 0..8 {
        let btn = if i == 0 {
            Button::new("B0").with_id(b0)
        } else {
            Button::new(format!("B{i}"))
        };
        col = col.push(btn);
    }
    let mut dlg = Dialog::new(Button::new("BG"), col)
        .heading_id(hd)
        .title("Scroll");
    let _ = dlg.open_from(None);
    dlg
}

#[test]
fn dialog_passes_text_keys_for_event_batch_and_traps_single_stop_tab() {
    let mut ids = NodeIdMap::new();
    let (fid, ok) = (id(&mut ids, "f"), id(&mut ids, "ok"));
    let cw = ColumnWidthDialog::new("Amount", 120.0)
        .field_id(fid)
        .confirm_id(ok);
    let mut dlg = Dialog::new(Button::new("BG"), cw).title("Width");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    assert_eq!(app.focus(), Some(fid));
    for (ch, txt) in [(Key::Char('5'), "5"), (Key::Space, " ")] {
        assert_eq!(app.handle_event(key(ch)).0, Handled::No);
        assert_eq!(app.handle_event(Event::Text(txt.into())).0, Handled::Yes);
    }
    let mut ids2 = NodeIdMap::new();
    let only = id(&mut ids2, "only");
    let mut one = Dialog::new(Button::new("BG"), Button::new("OK").with_id(only)).title("One");
    let _ = one.open_from(None);
    let mut app2 = App::with_id_map(Box::new(one), Theme::light(), ids2);
    assert_eq!(app2.handle_event(key(Key::Tab)).0, Handled::Yes);
    assert_eq!(app2.focus(), Some(only));
}

#[test]
fn late_text_to_closed_secure_dialog_is_wiped() {
    let mut ids = NodeIdMap::new();
    let sec = id(&mut ids, "sec");
    let mut dlg = Dialog::new(Button::new("BG"), SecureTextField::new(32).with_id(sec)).title("P");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    let _ = app.handle(key(Key::Escape));
    let mut late = Event::Text("secret-pin".into());
    assert_eq!(app.deliver_to_mut(sec, &mut late).0, Handled::No);
    assert_eq!(late, Event::Text(String::new()));
}

#[test]
fn dialog_initial_focus_skips_disabled_and_falls_back_to_heading() {
    let mut ids = NodeIdMap::new();
    let (hd, off, ok) = (id(&mut ids, "hd"), id(&mut ids, "off"), id(&mut ids, "ok"));
    let body = Column::new()
        .push(DisabledStop(off))
        .push(Button::new("OK").with_id(ok));
    let mut dlg = Dialog::new(Button::new("BG"), body)
        .heading_id(hd)
        .title("Skip");
    let _ = dlg.open_from(None);
    let app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    assert_eq!(app.focus(), Some(ok));
    assert!(!app
        .a11y_snapshot()
        .node(hd)
        .unwrap()
        .states
        .contains(States::FOCUSABLE));
    let mut ids2 = NodeIdMap::new();
    let (hd2, off2) = (id(&mut ids2, "hd2"), id(&mut ids2, "off2"));
    let mut dlg2 = Dialog::new(Button::new("BG"), DisabledStop(off2))
        .heading_id(hd2)
        .title("AllOff");
    let _ = dlg2.open_from(None);
    let app2 = App::with_id_map(Box::new(dlg2), Theme::light(), ids2);
    assert_eq!(app2.focus(), Some(hd2));
}

#[test]
fn dialog_preserves_wheel_scroll_and_bounds_tall_content() {
    let mut ids = NodeIdMap::new();
    let (rail_id, tall_id) = (id(&mut ids, "r"), id(&mut ids, "t"));
    let rail = SideRail::new(vec![RailItem::new("Home")]).with_id(rail_id);
    let mut dlg = Dialog::new(Button::new("BG"), rail).title("Rail");
    let _ = dlg.open_from(None);
    let app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    let d = (app.root() as &dyn Any).downcast_ref::<Dialog>().unwrap();
    assert_eq!((d.max_scroll(), d.scroll_offset()), (0.0, 0.0));
    let mut dlg2 = Dialog::new(Button::new("BG"), TallFocusBox(tall_id)).title("Tall");
    let _ = dlg2.open_from(None);
    let mut app2 = App::new(Box::new(dlg2), Theme::light());
    app2.resize(Size::new(400.0, 220.0), 1.0);
    let before = scroll_offset(&app2);
    assert!(before < 60.0);
    let ev = Event::Scroll {
        dx: 0.0,
        dy: 80.0,
        at: Point::new(200.0, 110.0),
    };
    let _ = app2.handle(ev);
    let scrolled = scroll_offset(&app2);
    assert!(scrolled > before);
    let _ = app2.update_root(|_, _| {});
    assert_eq!(scroll_offset(&app2), scrolled);
}

fn close_dialog(app: &mut App) {
    let _ = app.update_root(|r, _| {
        let _ = (r as &mut dyn Any)
            .downcast_mut::<Dialog>()
            .unwrap()
            .close();
    });
}

#[test]
fn dialog_capture_blocks_page_down_and_close_clears_max_scroll() {
    let mut ids = NodeIdMap::new();
    let (hd, b0) = (id(&mut ids, "hd"), id(&mut ids, "b0"));
    let mut app = App::with_id_map(Box::new(stacked_dialog(hd, b0)), Theme::light(), ids);
    app.resize(Size::new(400.0, 220.0), 1.0);
    let at = app
        .a11y_snapshot()
        .node(b0)
        .unwrap()
        .bounds
        .origin()
        .offset(6.0, 6.0);
    let _ = app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    let _ = app.handle(key(Key::PageDown));
    assert_eq!(scroll_offset(&app), 0.0);
    app.resize(Size::new(60.0, 220.0), 1.0);
    assert!(app.a11y_snapshot().node(hd).unwrap().bounds.w > 0.0);
    close_dialog(&mut app);
    let d = (app.root() as &dyn Any).downcast_ref::<Dialog>().unwrap();
    assert_eq!(d.max_scroll(), 0.0);
}

#[test]
fn focus_ring_stays_clipped_inside_dialog_viewport() {
    let mut ids = NodeIdMap::new();
    let (hd, b0) = (id(&mut ids, "hd"), id(&mut ids, "b0"));
    let mut app = App::with_id_map(Box::new(stacked_dialog(hd, b0)), Theme::light(), ids);
    app.resize(Size::new(400.0, 220.0), 1.0);
    let n0 = app.a11y_snapshot().node(b0).unwrap().clone();
    let clip = n0.clip.unwrap();
    let ev = Event::Scroll {
        dx: 0.0,
        dy: n0.bounds.y - clip.y,
        at: Point::new(200.0, 110.0),
    };
    let _ = app.handle(ev);
    let canvas = app.render();
    let surf = Theme::light().surface;
    let surf_px = (u32::from(surf.a) << 24)
        | (u32::from(surf.r) << 16)
        | (u32::from(surf.g) << 8)
        | u32::from(surf.b);
    assert_eq!(
        canvas.pixel((n0.bounds.x + 12.0) as u32, (clip.y - 2.0) as u32),
        surf_px
    );
}
