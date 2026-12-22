#![forbid(unsafe_code)]

#[path = "chrome_support/basics.rs"]
mod basics;
#[path = "chrome_support/menu_fix.rs"]
mod menu_fix;
#[path = "chrome_support/query.rs"]
mod query;
#[path = "chrome_support/receiver.rs"]
mod receiver;

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use basics::{id, key};
use menu_fix::{menu_item, sample_menu_spec};
use ofw_ui::{
    A11yAction, A11yResult, App, Button, Column, Dialog, Handled, Key, Menu, MenuCommandOut,
    MenuEntry, MenuLayer, MenuSpec, Mods, NodeId, NodeIdMap, Point, Role, Size, States, Theme,
};
use query::{node_by_name, node_by_role};
use receiver::CmdReceiver;

fn active_name(app: &App) -> String {
    let snap = app.a11y_snapshot();
    let active = snap.active_descendant.expect("active");
    snap.node(active).unwrap().name.to_string()
}

fn open_layer(app: &mut App, opener: NodeId) {
    let _ = app.update_root(|root, _| {
        let ml = (root as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
        let at = Point::new(10.0, 10.0);
        let _ = ml.open_at("Context", sample_menu_spec(), at, Some(opener));
    });
}

fn take_cmd(app: &mut App) -> Option<MenuCommandOut> {
    let mut cmd = None;
    let _ = app.update_root(|r, _| {
        let ml = (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
        cmd = ml.take_command();
    });
    cmd
}

struct LayerFix {
    app: App,
    live_id: NodeId,
    dead_id: NodeId,
    menu_id: NodeId,
    live_cmds: Rc<RefCell<Vec<u32>>>,
    dead_cmds: Rc<RefCell<Vec<u32>>>,
}

fn build_layer_fix() -> LayerFix {
    let mut ids = NodeIdMap::new();
    let (live_id, dead_id) = (id(&mut ids, "live"), id(&mut ids, "dead"));
    let menu_id = id(&mut ids, "popup");
    let live_cmds = Rc::new(RefCell::new(Vec::new()));
    let dead_cmds = Rc::new(RefCell::new(Vec::new()));
    let bg = Column::new()
        .push(CmdReceiver {
            id: live_id,
            disabled: false,
            received: live_cmds.clone(),
        })
        .push(CmdReceiver {
            id: dead_id,
            disabled: true,
            received: dead_cmds.clone(),
        });
    let layer = MenuLayer::new(bg).menu_id(menu_id);
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(420.0, 260.0), 1.0);
    LayerFix {
        app,
        live_id,
        dead_id,
        menu_id,
        live_cmds,
        dead_cmds,
    }
}

#[test]
fn menu_skips_separators_and_disabled_items_and_supports_voiceover_focus() {
    let mut ids = NodeIdMap::new();
    let mid = id(&mut ids, "ctx-menu");
    let menu = Menu::new("Coin actions", sample_menu_spec()).with_id(mid);
    let mut app = App::with_id_map(Box::new(menu), Theme::light(), ids);
    app.resize(Size::new(420.0, 280.0), 1.0);
    let _ = app.set_focus(Some(mid));
    app.a11y_snapshot().validate().expect("menu validates");
    assert_eq!(active_name(&app), "Copy address");
    app.handle(key(Key::Down, Mods::NONE));
    assert_eq!(active_name(&app), "Freeze coin");
    let snap = app.a11y_snapshot();
    let active = snap.active_descendant.unwrap();
    assert_eq!(snap.node(active).unwrap().role, Role::CheckMenuItem);
    app.handle(key(Key::End, Mods::NONE));
    assert_eq!(active_name(&app), "Export");
    let radio = node_by_role(&app, Role::RadioMenuItem);
    let _ = app.set_focus(None);
    let res = app.perform_a11y(radio, A11yAction::Focus, None).0;
    assert!(res == A11yResult::Handled && app.focus() == Some(mid));
    assert_eq!(app.a11y_snapshot().active_descendant, Some(radio));
}

#[test]
fn nested_submenu_inside_menu_layer_inside_dialog_handles_escape_innermost_first() {
    let mut ids = NodeIdMap::new();
    let (bg_o, in_o) = (id(&mut ids, "bg-opener"), id(&mut ids, "inner-opener"));
    let (sheet_id, menu_id) = (id(&mut ids, "dlg-sheet"), id(&mut ids, "dlg-menu"));
    let mut layer = MenuLayer::new(Button::new("Actions").with_id(in_o)).menu_id(menu_id);
    let _ = layer.open_at(
        "Actions",
        sample_menu_spec(),
        Point::new(8.0, 8.0),
        Some(in_o),
    );
    let mut dlg = Dialog::new(Button::new("Open").with_id(bg_o), layer)
        .sheet_id(sheet_id)
        .title("Review");
    let _ = dlg.open_from(Some(bg_o));
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(640.0, 360.0), 1.0);
    let _ = app.set_focus(Some(menu_id));
    app.handle(key(Key::End, Mods::NONE));
    app.handle(key(Key::Right, Mods::NONE));
    assert_eq!(active_name(&app), "PSBT file");
    app.handle(key(Key::Escape, Mods::NONE));
    assert!(app.a11y_snapshot().node(menu_id).is_some());
    assert!(app.a11y_snapshot().node(sheet_id).is_some());
    app.handle(key(Key::Escape, Mods::NONE));
    assert!(app.a11y_snapshot().node(menu_id).is_none() && app.focus() == Some(in_o));
    app.handle(key(Key::Escape, Mods::NONE));
    assert!(app.a11y_snapshot().node(sheet_id).is_none() && app.focus() == Some(bg_o));
}

#[test]
fn menu_layer_tab_closes_and_restores_opener() {
    let mut f = build_layer_fix();
    open_layer(&mut f.app, f.live_id);
    assert_eq!(f.app.focus(), Some(f.menu_id));
    f.app.handle(key(Key::Tab, Mods::NONE));
    assert_eq!(f.app.focus(), Some(f.live_id));
    assert!(f.app.a11y_snapshot().node(f.menu_id).is_none());
}

#[test]
fn menu_layer_deliver_pending_enforces_opener_gating() {
    let mut f = build_layer_fix();
    open_layer(&mut f.app, f.live_id);
    f.app.handle(key(Key::Enter, Mods::NONE));
    let cmd = take_cmd(&mut f.app).expect("command");
    assert_eq!(MenuLayer::deliver_pending(&mut f.app, cmd).0, Handled::Yes);
    assert_eq!(*f.live_cmds.borrow(), vec![1]);
    let dead = MenuCommandOut {
        opener: Some(f.dead_id),
        command_id: 1,
    };
    assert_eq!(
        MenuLayer::deliver_pending(&mut f.app, dead),
        (Handled::No, Vec::new())
    );
    assert!(f.dead_cmds.borrow().is_empty());
    let none = MenuCommandOut {
        opener: None,
        command_id: 1,
    };
    assert_eq!(
        MenuLayer::deliver_pending(&mut f.app, none),
        (Handled::No, Vec::new())
    );
}

#[test]
fn menu_deliver_pending_refuses_opener_behind_open_modal_dialog() {
    let mut ids = NodeIdMap::new();
    let opener_id = id(&mut ids, "behind-modal");
    let received = Rc::new(RefCell::new(Vec::new()));
    let bg = CmdReceiver {
        id: opener_id,
        disabled: false,
        received: received.clone(),
    };
    let mut dlg = Dialog::new(bg, Button::new("Close")).title("Blocking");
    let _ = dlg.open_from(Some(opener_id));
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(420.0, 260.0), 1.0);
    let cmd = MenuCommandOut {
        opener: Some(opener_id),
        command_id: 7,
    };
    assert_eq!(
        MenuLayer::deliver_pending(&mut app, cmd),
        (Handled::No, Vec::new())
    );
    assert!(received.borrow().is_empty());
}

#[test]
fn menu_durable_ids_survive_reorder() {
    let mut ids = NodeIdMap::new();
    let mid = id(&mut ids, "ord");
    let spec1 = MenuSpec {
        items: vec![menu_item(10, "A", true), menu_item(20, "B", true)],
    };
    let mut app = App::with_id_map(
        Box::new(Menu::new("M", spec1).with_id(mid)),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(300.0, 200.0), 1.0);
    let b0 = node_by_name(&app, "B");
    let _ = app.update_root(|r, _| {
        let m = (r as &mut dyn Any).downcast_mut::<Menu>().unwrap();
        m.set_spec(MenuSpec {
            items: vec![menu_item(20, "B", true), menu_item(10, "A", true)],
        });
    });
    assert_eq!(b0, node_by_name(&app, "B"));
}

#[test]
fn menu_depth_limit_disables_eighth_submenu() {
    let mut nested = MenuSpec {
        items: vec![menu_item(99, "Leaf", true)],
    };
    for d in (0..8).rev() {
        let sub = MenuEntry::Submenu {
            title: format!("L{d}"),
            spec: nested.with_submenu_id(d),
        };
        nested = MenuSpec { items: vec![sub] };
    }
    let mut deep = App::new(Box::new(Menu::new("Deep", nested)), Theme::light());
    deep.resize(Size::new(600.0, 200.0), 1.0);
    let l0 = node_by_name(&deep, "L0");
    assert!(deep
        .a11y_snapshot()
        .node(l0)
        .unwrap()
        .states
        .contains(States::DISABLED));
}

fn named_submenu(id: u32, suffix: &str, title: &str) -> MenuEntry {
    MenuEntry::Submenu {
        title: title.into(),
        spec: MenuSpec {
            items: vec![menu_item(id, suffix, true)],
        }
        .with_submenu_id(id),
    }
}

#[test]
fn reordered_submenu_with_the_same_escaped_name_opens_its_own_command() {
    let prefix = "[".repeat(20);
    check_reorder(&format!("{prefix}A"), &format!("{prefix}B"));
}

#[test]
fn identical_submenu_titles_still_open_the_original_command_after_reorder() {
    check_reorder("More", "More");
}

fn check_reorder(a: &str, b: &str) {
    let mut items = vec![named_submenu(1, "A", a), named_submenu(2, "B", b)];
    let menu = Menu::new(
        "Menu",
        MenuSpec {
            items: items.clone(),
        },
    );
    let mut app = App::new(Box::new(menu), Theme::light());
    app.resize(Size::new(600.0, 200.0), 1.0);
    let before = app.a11y_snapshot();
    let mut openers = before.nodes.iter().filter(|n| n.actions.expand);
    let first = openers.next().unwrap();
    assert_eq!(first.name, openers.next().unwrap().name);
    items.reverse();
    let _ = app.update_root(|root, _| {
        let menu = (root as &mut dyn Any).downcast_mut::<Menu>().unwrap();
        menu.set_spec(MenuSpec { items });
    });
    let (result, _) = app.perform_a11y(first.id, A11yAction::Expand, None);
    assert_eq!(result, A11yResult::Handled);
    let after = app.a11y_snapshot();
    let command = after
        .nodes
        .iter()
        .find(|n| n.name == "A" || n.name == "B")
        .unwrap();
    assert_eq!(command.name, "A");
}
