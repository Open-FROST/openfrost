#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Button, Column,
    ColumnWidthDialog, Dialog, Event, EventCx, Handled, Key, LayoutCx, MenuLayer, Mods,
    MouseButton, NodeId, NodeIdMap, PaintCx, RailItem, Role, SideRail, Size, States, TextField,
    Theme, Widget,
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
        let sz = Size::new(40.0, 20.0);
        let mut n = A11yNode::new(self.0, Role::Button, "Off", b.bounds(sz));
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

#[test]
fn dialog_header_scrolls_with_body_at_200_percent_and_keeps_buttons_visible() {
    let mut ids = NodeIdMap::new();
    let (hd, ok) = (id(&mut ids, "hd"), id(&mut ids, "ok"));
    let desc = "Compare every output address, amount, network and fee carefully with your signer screen before confirming this spend request. ".repeat(2);
    let body = Column::new().push(Button::new("Confirm").with_id(ok).primary());
    let mut dlg = Dialog::new(Button::new("BG"), body)
        .heading_id(hd)
        .title("   ")
        .description(desc)
        .focus_heading_first(true);
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(320.0, 220.0), 1.0);
    assert_eq!(app.focus(), Some(hd));
    app.a11y_snapshot()
        .validate()
        .expect("blank title validates");
    app.handle(key(Key::Tab));
    assert_eq!(app.focus(), Some(ok));
    let n = app.a11y_snapshot().node(ok).unwrap().clone();
    let clip = n.clip.expect("button clipped");
    assert!(clip.h > 40.0 && n.bounds.y >= clip.y && n.bounds.bottom() <= clip.bottom() + 1.0);
}

#[test]
fn dialog_initial_focus_works_for_side_rail_set_content_and_preserves_opener() {
    let mut ids = NodeIdMap::new();
    let (bg, rail_id, b2) = (id(&mut ids, "bg"), id(&mut ids, "rail"), id(&mut ids, "b2"));
    let rail =
        SideRail::new(vec![RailItem::new("One").with_id(id(&mut ids, "r1"))]).with_id(rail_id);
    let dlg = Dialog::new(Button::new("BG").with_id(bg), rail).title("Pick");
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(500.0, 260.0), 1.0);
    let _ = app.update_root(|r, _| {
        let d = (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        let _ = d.open_from(Some(bg));
        let _ = d.open_from(None);
        assert_eq!(d.opener(), Some(bg));
    });
    assert_eq!(app.focus(), Some(rail_id));
    let _ = app.update_root(|r, _| {
        let d = (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        d.set_content(Button::new("Next").with_id(b2));
    });
    assert_eq!(app.focus(), Some(b2));
}

#[test]
fn dialog_tab_skips_disabled_stop_and_menu_layer_keeps_natural_height() {
    let mut ids = NodeIdMap::new();
    let (a, off, b) = (id(&mut ids, "a"), id(&mut ids, "off"), id(&mut ids, "b"));
    let body = Column::new()
        .push(MenuLayer::new(Button::new("A").with_id(a)))
        .push(DisabledStop(off))
        .push(Button::new("B").with_id(b));
    let mut dlg = Dialog::new(Button::new("BG"), body).title("Stops");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(420.0, 240.0), 1.0);
    assert_eq!(app.focus(), Some(a));
    app.handle(key(Key::Tab));
    assert_eq!(app.focus(), Some(b));
    let d = (app.root() as &dyn Any).downcast_ref::<Dialog>().unwrap();
    assert_eq!(d.max_scroll(), 0.0);
}

fn tall_dialog_app() -> (App, NodeId, NodeId, Rc<Cell<usize>>) {
    let mut ids = NodeIdMap::new();
    let (b0, b7) = (id(&mut ids, "b0"), id(&mut ids, "b7"));
    let clicks = Rc::new(Cell::new(0_usize));
    let mut col = Column::new().gap(12.0);
    for i in 0..8 {
        let mut btn = Button::new(format!("Item {i}"));
        if i == 0 {
            let log = clicks.clone();
            btn = btn.with_id(b0).on_press(move |_, _| log.set(log.get() + 1));
        } else if i == 7 {
            btn = btn.with_id(b7);
        }
        col = col.push(btn);
    }
    let mut dlg = Dialog::new(Button::new("BG"), col).title("Tall");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(400.0, 220.0), 1.0);
    (app, b0, b7, clicks)
}

fn click_ev(at: ofw_ui::Point, down: bool) -> Event {
    if down {
        Event::MouseDown {
            at,
            button: MouseButton::Left,
            mods: Mods::NONE,
            clicks: 1,
        }
    } else {
        Event::MouseUp {
            at,
            button: MouseButton::Left,
            mods: Mods::NONE,
        }
    }
}

#[test]
fn dialog_blocks_scroll_during_capture_and_clips_offscreen_focus_ring() {
    let (mut app, b0, _, clicks) = tall_dialog_app();
    let pt = app
        .a11y_snapshot()
        .node(b0)
        .unwrap()
        .bounds
        .origin()
        .offset(10.0, 10.0);
    app.handle(click_ev(pt, true));
    app.handle(Event::Scroll {
        dx: 0.0,
        dy: 96.0,
        at: pt,
    });
    let off = (app.root() as &dyn Any)
        .downcast_ref::<Dialog>()
        .unwrap()
        .scroll_offset();
    assert_eq!(off, 0.0);
    app.handle(click_ev(pt, false));
    assert_eq!(clicks.get(), 1);
    app.handle(key(Key::PageDown));
    app.handle(key(Key::PageDown));
    let canvas = app.render();
    assert_eq!(canvas.pixel(200, 10), canvas.pixel(200, 4));
}

#[test]
fn dialog_a11y_focus_scrolls_target_into_viewport() {
    let (mut app, _, b7, _) = tall_dialog_app();
    assert_eq!(
        app.perform_a11y(b7, A11yAction::Focus, None).0,
        A11yResult::Handled
    );
    let n7 = app.a11y_snapshot().node(b7).unwrap().clone();
    let clip = n7.clip.unwrap();
    assert!(n7.bounds.y >= clip.y && n7.bounds.bottom() <= clip.bottom() + 1.0);
}

fn narrow_cw_app() -> (App, NodeId, NodeId, Rc<Cell<Option<f32>>>) {
    let mut ids = NodeIdMap::new();
    let (fid, ok) = (id(&mut ids, "f"), id(&mut ids, "ok"));
    let got = Rc::new(Cell::new(None));
    let log = got.clone();
    let cw = ColumnWidthDialog::new("Amount", f32::NAN)
        .field_id(fid)
        .confirm_id(ok)
        .on_confirm(move |_, w, _| log.set(Some(w)));
    let mut app = App::with_id_map(Box::new(cw), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(180.0, 400.0), 1.0);
    (app, fid, ok, got)
}

#[test]
fn column_width_handles_ime_nan_nbsp_and_narrow_stacking() {
    assert!(ColumnWidthDialog::parse_width("\u{00A0}200\u{00A0}").is_err());
    let (mut app, fid, ok, got) = narrow_cw_app();
    assert!(app.a11y_snapshot().node(ok).unwrap().bounds.right() <= 180.0);
    let _ = app.set_focus(Some(fid));
    let cmd_a = Event::Key {
        key: Key::Char('a'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    };
    app.handle(cmd_a);
    app.handle(Event::ImePreedit {
        text: "240".into(),
        caret: 3,
    });
    let _ = app.perform_a11y(ok, A11yAction::Press, None);
    let node = app.a11y_snapshot().node(fid).unwrap().clone();
    assert!(got.get().is_none() && node.states.contains(States::INVALID));
    assert!(!node.relations.described_by.is_empty());
    app.handle(key(Key::Enter));
    assert_eq!(got.get(), Some(240.0));
}

#[test]
fn column_width_syncs_set_value_and_clears_invalid_on_edit() {
    let (mut app, fid, ok, got) = narrow_cw_app();
    let _ = app.update_root(|r, _| {
        let mut k = r.children_mut();
        (k[0] as &mut dyn Any)
            .downcast_mut::<TextField>()
            .unwrap()
            .set_value("260");
    });
    let _ = app.perform_a11y(ok, A11yAction::Press, None);
    assert_eq!(got.get(), Some(260.0));
    let bad = Some(A11yValue::Text("1".into()));
    let _ = app.perform_a11y(fid, A11yAction::SetText, bad);
    let _ = app.perform_a11y(ok, A11yAction::Press, None);
    assert!(app
        .a11y_snapshot()
        .node(fid)
        .unwrap()
        .states
        .contains(States::INVALID));
    let _ = app.set_focus(Some(fid));
    app.handle(Event::Text("2".into()));
    assert!(!app
        .a11y_snapshot()
        .node(fid)
        .unwrap()
        .states
        .contains(States::INVALID));
}
