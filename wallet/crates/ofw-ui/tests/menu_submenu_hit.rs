#![forbid(unsafe_code)]

//! A bridge hit test skips the subtree of a node whose clip misses the point. So every ancestor of
//! an expanded submenu's item holds the item's center in its clip, on either side of the parent
//! the submenu opens.

use std::any::Any;

use ofw_ui::{
    App, Button, Event, Menu, MenuEntry, MenuLayer, MenuSpec, Mods, MouseButton, NodeId, Point,
    Size, Theme,
};

const WINDOW: Size = Size::new(760.0, 240.0);

fn item(id: u32, title: &str) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key: None,
        enabled: true,
    }
}

fn spec() -> MenuSpec {
    let sub = MenuEntry::Submenu {
        title: "More".into(),
        spec: MenuSpec {
            items: vec![item(99, "Child")],
        },
    };
    MenuSpec {
        items: vec![sub, item(2, "Other")],
    }
}

fn node_id(app: &App, name: &str) -> NodeId {
    let snap = app.a11y_snapshot();
    snap.nodes.iter().find(|n| n.name == name).unwrap().id
}

/// `expand` clicks the submenu opener, so its panel opens.
fn expand(app: &mut App) {
    let more = app
        .a11y_snapshot()
        .node(node_id(app, "More"))
        .unwrap()
        .bounds;
    let _ = app.handle(Event::MouseDown {
        at: Point::new(more.x + more.w * 0.5, more.y + more.h * 0.5),
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    });
}

/// `clips_hold_child` reports whether the child item and every ancestor of it hold its center in
/// their clips.
fn clips_hold_child(app: &App) -> bool {
    let snap = app.a11y_snapshot();
    let child = snap.node(node_id(app, "Child")).unwrap();
    let at = Point::new(child.bounds.x + child.bounds.w * 0.5, child.bounds.y + 4.0);
    let mut node = Some(child);
    while let Some(n) = node {
        if n.clip.is_some_and(|clip| !clip.contains(at)) {
            return false;
        }
        node = n.parent.and_then(|p| snap.node(p));
    }
    true
}

#[test]
fn a_submenu_opening_right_of_its_parent_stays_reachable_by_hit_test() {
    let mut app = App::new(Box::new(Menu::new("Ctx", spec())), Theme::light());
    app.resize(WINDOW, 1.0);
    expand(&mut app);
    assert!(clips_hold_child(&app), "a clip hides the submenu item");
}

#[test]
fn a_submenu_opening_left_of_its_parent_stays_reachable_by_hit_test() {
    let mut app = App::new(Box::new(MenuLayer::new(Button::new("Act"))), Theme::light());
    app.resize(WINDOW, 1.0);
    let _ = app.update_root(|r, _| {
        let layer = (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
        let _ = layer.open_at("Ctx", spec(), Point::new(WINDOW.w - 4.0, 8.0), None);
    });
    expand(&mut app);
    let snap = app.a11y_snapshot();
    let child = snap.node(node_id(&app, "Child")).unwrap().bounds;
    let more = snap.node(node_id(&app, "More")).unwrap().bounds;
    assert!(child.right() <= more.x + 4.0, "the submenu opened right");
    assert!(clips_hold_child(&app), "a clip hides the submenu item");
}
