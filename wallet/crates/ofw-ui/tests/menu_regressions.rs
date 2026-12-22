#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column as TableCol, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yKey, A11yResult, App, Button, Column, Dialog, Event, Key, Menu, MenuEntry,
    MenuLayer, MenuSpec, Mods, MouseButton, NodeId, NodeIdMap, Point, Size, States, Theme,
};

fn key(k: Key, mods: Mods) -> Event {
    Event::Key {
        key: k,
        mods,
        down: true,
    }
}

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn item(id: u32, title: &str, sc: Option<(Key, Mods)>) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key: sc,
        enabled: true,
    }
}

fn click(at: Point) -> Event {
    Event::MouseDown {
        at,
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    }
}

fn has_node(app: &App, name: &str) -> bool {
    app.a11y_snapshot().nodes.iter().any(|n| n.name == name)
}

fn find_id(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

fn open_layer(app: &mut App, items: Vec<MenuEntry>, at: Point, opener: NodeId) {
    let _ = app.update_root(|r, _| {
        let ml = (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
        let _ = ml.open_at("Hdr", MenuSpec { items }, at, Some(opener));
    });
}

#[test]
fn empty_and_pre_app_menu_layer_owns_modal_focus_and_blocks_background() {
    let mut ids = NodeIdMap::new();
    let (btn_id, mid) = (id(&mut ids, "bg-btn"), id(&mut ids, "empty-menu"));
    let clicks = Rc::new(RefCell::new(0_usize));
    let log = clicks.clone();
    let btn = Button::new("Send")
        .with_id(btn_id)
        .on_press(move |_, _| *log.borrow_mut() += 1);
    let mut layer = MenuLayer::new(btn).menu_id(mid);
    let _ = layer.open_at("Empty", MenuSpec::default(), Point::ZERO, Some(btn_id));
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(360.0, 200.0), 1.0);
    assert_eq!(app.focus(), Some(mid));
    assert!(app
        .a11y_snapshot()
        .node(mid)
        .unwrap()
        .states
        .contains(States::MODAL));
    assert_eq!(
        app.perform_a11y(btn_id, A11yAction::Focus, None).0,
        A11yResult::Rejected
    );
    app.handle(key(Key::Enter, Mods::NONE));
    assert_eq!(*clicks.borrow(), 0);
    app.handle(key(Key::Escape, Mods::NONE));
    assert_eq!(app.focus(), Some(btn_id));
}

fn wrapped_dialog_app() -> (App, [NodeId; 4]) {
    let mut ids = NodeIdMap::new();
    let arr = [
        id(&mut ids, "b"),
        id(&mut ids, "d"),
        id(&mut ids, "s"),
        id(&mut ids, "m"),
    ];
    let mut dlg = Dialog::new(
        Button::new("O").with_id(arr[0]),
        Button::new("I").with_id(arr[1]),
    )
    .sheet_id(arr[2])
    .title("Review");
    let _ = dlg.open_from(Some(arr[0]));
    let mut layer = MenuLayer::new(dlg).menu_id(arr[3]);
    let spec = MenuSpec {
        items: vec![item(1, "Copy", None)],
    };
    let _ = layer.open_at("Top", spec, Point::new(8.0, 8.0), Some(arr[1]));
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(500.0, 300.0), 1.0);
    (app, arr)
}

#[test]
fn menu_layer_wrapping_open_dialog_stays_accessible_and_closes_before_dialog() {
    let (mut app, [bg, d_btn, sh, mid]) = wrapped_dialog_app();
    let states = app.a11y_snapshot().node(mid).unwrap().states;
    assert!(!states.contains(States::INACCESSIBLE) && app.focus() == Some(mid));
    app.handle(key(Key::Escape, Mods::NONE));
    assert!(app.a11y_snapshot().node(mid).is_none() && app.focus() == Some(d_btn));
    app.handle(key(Key::Escape, Mods::NONE));
    assert!(app.a11y_snapshot().node(sh).is_none() && app.focus() == Some(bg));
}

#[test]
fn hover_on_submenu_opener_preserves_submenu_and_padding_never_hits_parent() {
    let cmds = Rc::new(RefCell::new(Vec::new()));
    let log = cmds.clone();
    let sub_spec = MenuSpec {
        items: vec![item(99, "Child", None)],
    };
    let sub = MenuEntry::Submenu {
        title: "More".into(),
        spec: sub_spec.with_submenu_id(1),
    };
    let menu = Menu::new(
        "Ctx",
        MenuSpec {
            items: vec![sub, item(2, "Underlying", None)],
        },
    )
    .on_command(move |_, out, _| log.borrow_mut().push(out.command_id));
    let mut app = App::new(Box::new(menu), Theme::light());
    app.resize(Size::new(420.0, 140.0), 1.0);
    app.handle(click(Point::new(20.0, 16.0)));
    assert!(has_node(&app, "Child"));
    app.handle(Event::MouseMove {
        at: Point::new(21.0, 16.0),
        mods: Mods::NONE,
    });
    assert!(has_node(&app, "Child"));
    app.resize(Size::new(180.0, 140.0), 1.0);
    app.handle(click(Point::new(15.0, 32.0)));
    assert!(cmds.borrow().is_empty());
}

fn tall_items(cmd_s: Mods) -> Vec<MenuEntry> {
    (1..=8_u32)
        .map(|i| {
            item(
                i,
                &format!("A{i}"),
                (i == 8).then_some((Key::Char('s'), cmd_s)),
            )
        })
        .collect()
}

#[test]
fn tall_menu_scrolls_active_item_and_clips_a11y_and_handles_shortcuts() {
    let mut ids = NodeIdMap::new();
    let mid = id(&mut ids, "tall");
    let cmds = Rc::new(RefCell::new(Vec::new()));
    let log = cmds.clone();
    let cmd_s = Mods {
        cmd: true,
        ..Mods::NONE
    };
    let menu = Menu::new(
        "T",
        MenuSpec {
            items: tall_items(cmd_s),
        },
    )
    .with_id(mid)
    .on_command(move |_, o, _| log.borrow_mut().push(o.command_id));
    let mut app = App::with_id_map(Box::new(menu), Theme::light(), ids);
    app.resize(Size::new(320.0, 80.0), 1.0);
    let _ = app.set_focus(Some(mid));
    assert!(!app.a11y_snapshot().node(mid).unwrap().actions.cancel);
    app.handle(key(Key::End, Mods::NONE));
    let last_id = find_id(&app, "A8");
    let snap = app.a11y_snapshot();
    let last = snap.node(last_id).unwrap();
    assert!(last.bounds.bottom() <= 80.0 && last.clip.is_some());
    app.handle(key(Key::Char('s'), cmd_s));
    assert_eq!(*cmds.borrow(), vec![8]);
}

struct TinyModel;
impl TableModel for TinyModel {
    fn rows(&self) -> usize {
        1
    }
    fn revision(&self) -> u64 {
        1
    }
    fn row_key(&self, r: usize) -> u64 {
        r as u64 + 1
    }
    fn cell(&self, _: usize, _: usize) -> String {
        "x".into()
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

fn table_menu_app() -> (App, NodeId, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let (tid, tgt, mid) = (id(&mut ids, "t"), id(&mut ids, "tgt"), id(&mut ids, "m"));
    let col = TableCol {
        title: "Amt".into(),
        width: 140.0,
        min_width: 40.0,
        align: Align::Right,
        sortable: true,
    };
    let table = Table::new(vec![col], Box::new(TinyModel)).with_id(tid);
    let hdr = table.header_row_id();
    let bg = Column::new()
        .push(table)
        .push(Button::new("Next").with_id(tgt));
    let mut layer = MenuLayer::new(bg).menu_id(mid);
    *layer.menu_mut() = Menu::new("M", MenuSpec::default())
        .with_id(mid)
        .on_command(move |m, _, cx| cx.request_focus(m, Some(tgt)));
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(360.0, 220.0), 1.0);
    (app, tid, hdr, tgt)
}

#[test]
fn menu_layer_restores_table_header_stop_and_allows_pointer_callback_focus_override() {
    let (mut app, tid, hdr_id, target_id) = table_menu_app();
    let _ = app.set_focus(Some(hdr_id));
    open_layer(
        &mut app,
        vec![item(1, "Resize", None)],
        Point::new(f32::NAN, 1.0),
        tid,
    );
    app.a11y_snapshot()
        .validate()
        .expect("NaN anchor sanitized");
    app.handle(key(Key::Escape, Mods::NONE));
    assert_eq!(app.focus(), Some(hdr_id));
    open_layer(
        &mut app,
        vec![item(1, "Go", None)],
        Point::new(4.0, 4.0),
        tid,
    );
    app.handle(click(Point::new(20.0, 18.0)));
    assert_eq!(app.focus(), Some(target_id));
}
