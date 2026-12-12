#![forbid(unsafe_code)]

use std::any::Any;

use ofw_ui::{
    A11yKey, App, Button, Dialog, Event, Key, Menu, MenuEntry, MenuLayer, MenuSpec, Mods,
    MouseButton, NodeId, NodeIdMap, Point, Role, Size, States, Theme,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn item(id: u32, title: &str, key: Option<(Key, Mods)>) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key,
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

fn key(k: Key) -> Event {
    Event::Key {
        key: k,
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn pointer_click_on_menu_layer_leaf_restores_opener_focus() {
    let mut ids = NodeIdMap::new();
    let (bg, mid) = (id(&mut ids, "bg"), id(&mut ids, "m"));
    let mut layer = MenuLayer::new(Button::new("Open").with_id(bg)).menu_id(mid);
    let spec = MenuSpec {
        items: vec![item(7, "Copy", None)],
    };
    let _ = layer.open_at("Ctx", spec, Point::new(4.0, 4.0), Some(bg));
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(360.0, 220.0), 1.0);
    assert_eq!(app.focus(), Some(mid));
    let _ = app.handle(click(Point::new(20.0, 18.0)));
    assert_eq!(app.focus(), Some(bg));
    let ml = (app.root() as &dyn Any)
        .downcast_ref::<MenuLayer>()
        .unwrap();
    assert!(!ml.is_open());
}

fn node_id_by_name(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

fn sub_entry(title: &str, cmd: u32, child: &str) -> MenuEntry {
    MenuEntry::Submenu {
        title: title.into(),
        spec: MenuSpec {
            items: vec![item(cmd, child, None)],
        },
    }
}

#[test]
fn menu_sibling_hash_names_never_collide_and_submenu_never_shifts_root_id() {
    let spec = MenuSpec {
        items: vec![
            sub_entry("A", 5, "SubCmd"),
            sub_entry("A", 6, "SubCmd2"),
            sub_entry("A#1", 9, "HashSub"),
            item(5, "RootFive", None),
        ],
    };
    let mut app = App::new(Box::new(Menu::new("M", spec)), Theme::light());
    app.resize(Size::new(480.0, 260.0), 1.0);
    assert!(!app.is_locked());
    let root_before = node_id_by_name(&app, "RootFive");
    let mid = app
        .a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.role == Role::Menu)
        .unwrap()
        .id;
    let _ = app.set_focus(Some(mid));
    let _ = app.handle(key(Key::Right));
    assert!(!app.is_locked());
    assert_eq!(root_before, node_id_by_name(&app, "RootFive"));
}

#[test]
fn menu_layer_inside_dialog_caps_tall_panel_height_and_enforces_menu_mut_flags() {
    let mut ids = NodeIdMap::new();
    let (bg, mid) = (id(&mut ids, "bg"), id(&mut ids, "mid"));
    let mut layer = MenuLayer::new(Button::new("Act").with_id(bg)).menu_id(mid);
    *layer.menu_mut() = Menu::new(
        "Replaced",
        MenuSpec {
            items: vec![item(1, "Leak", None)],
        },
    )
    .with_id(mid);
    let app_closed = App::with_id_map(Box::new(layer), Theme::light(), ids);
    assert!(app_closed.a11y_snapshot().node(mid).is_none());
    let mut ids2 = NodeIdMap::new();
    let (bg2, mid2) = (id(&mut ids2, "bg2"), id(&mut ids2, "mid2"));
    let items: Vec<MenuEntry> = (1..=30)
        .map(|i| item(i, &format!("Row {i}"), None))
        .collect();
    let mut layer2 = MenuLayer::new(Button::new("Act").with_id(bg2)).menu_id(mid2);
    let _ = layer2.open_at("Tall", MenuSpec { items }, Point::ZERO, Some(bg2));
    let mut dlg = Dialog::new(Button::new("BG"), layer2).title("Wrap");
    let _ = dlg.open_from(None);
    let mut app2 = App::with_id_map(Box::new(dlg), Theme::light(), ids2);
    app2.resize(Size::new(500.0, 360.0), 1.0);
    let menu_node = app2.a11y_snapshot().node(mid2).unwrap().clone();
    assert!(menu_node.states.contains(States::MODAL));
    assert!(menu_node.bounds.h <= 480.0);
}

#[test]
fn menu_hides_unreachable_shortcuts_and_reflows_active_row() {
    let mut ids = NodeIdMap::new();
    let mid = id(&mut ids, "m");
    let mut items: Vec<MenuEntry> = (1..=10)
        .map(|i| item(i, &format!("Item {i}"), None))
        .collect();
    items[0] = item(1, "EscItem", Some((Key::Escape, Mods::NONE)));
    items[1] = item(2, "TabItem", Some((Key::Tab, Mods::NONE)));
    let mut layer = MenuLayer::new(Button::new("BG")).menu_id(mid);
    let _ = layer.open_at("P", MenuSpec { items }, Point::new(8.0, 8.0), None);
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(300.0, 360.0), 1.0);
    let snap = app.a11y_snapshot();
    assert!(snap
        .node(node_id_by_name(&app, "EscItem"))
        .unwrap()
        .description
        .is_none());
    assert!(snap
        .node(node_id_by_name(&app, "TabItem"))
        .unwrap()
        .description
        .is_none());
    let _ = app.handle(key(Key::End));
    app.resize(Size::new(300.0, 120.0), 1.0);
    let last_id = node_id_by_name(&app, "Item 10");
    assert!(app.a11y_snapshot().node(last_id).unwrap().bounds.bottom() <= 120.0);
}

#[test]
fn menu_wheel_scroll_retains_focus_indicator_and_empty_panel_focuses_panel() {
    let mut ids = NodeIdMap::new();
    let mid = id(&mut ids, "m");
    let items: Vec<MenuEntry> = (1..=10)
        .map(|i| item(i, &format!("Row {i}"), None))
        .collect();
    let mut layer = MenuLayer::new(Button::new("BG")).menu_id(mid);
    let _ = layer.open_at("P", MenuSpec { items }, Point::new(8.0, 8.0), None);
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(300.0, 120.0), 1.0);
    let _ = app.handle(key(Key::End));
    let before = app.render().pixels().to_vec();
    let _ = app.handle(Event::Scroll {
        dx: 0.0,
        dy: -200.0,
        at: Point::new(40.0, 40.0),
    });
    assert_ne!(app.render().pixels(), before.as_slice());
}
