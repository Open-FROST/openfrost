#![forbid(unsafe_code)]

//! A bridge hit test skips the subtree of a node whose clip misses the point. So every ancestor of
//! an expanded submenu's item holds the item's center in its clip, at any nesting depth and on
//! either side of the parent the submenu opens.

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

/// `LEVELS` lists the submenu nesting depths each test opens.
const LEVELS: [usize; 3] = [1, 2, 3];

/// `spec` nests `levels` submenus, `Level 1` outermost, around the item `Child`.
fn spec(levels: usize) -> MenuSpec {
    let mut inner = MenuSpec {
        items: vec![item(99, "Child")],
    };
    for level in (1..=levels).rev() {
        let sub = MenuEntry::Submenu {
            title: format!("Level {level}"),
            spec: inner.with_submenu_id(level as u32),
        };
        inner = MenuSpec {
            items: vec![sub, item(level as u32, "Other")],
        };
    }
    inner
}

fn node_id(app: &App, name: &str) -> NodeId {
    let snap = app.a11y_snapshot();
    snap.nodes.iter().find(|n| n.name == name).unwrap().id
}

/// `expand` clicks each submenu opener from the outermost in, so `levels` panels open.
fn expand(app: &mut App, levels: usize) {
    for level in 1..=levels {
        let snap = app.a11y_snapshot();
        let opener = snap.node(node_id(app, &format!("Level {level}"))).unwrap();
        let at = Point::new(
            opener.bounds.x + opener.bounds.w * 0.5,
            opener.bounds.y + opener.bounds.h * 0.5,
        );
        let _ = app.handle(Event::MouseDown {
            at,
            button: MouseButton::Left,
            clicks: 1,
            mods: Mods::NONE,
        });
    }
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
    for levels in LEVELS {
        let mut app = App::new(Box::new(Menu::new("Ctx", spec(levels))), Theme::light());
        app.resize(WINDOW, 1.0);
        expand(&mut app, levels);
        assert!(
            clips_hold_child(&app),
            "a clip hides the item at depth {levels}"
        );
    }
}

#[test]
fn a_submenu_opening_left_of_its_parent_stays_reachable_by_hit_test() {
    for levels in LEVELS {
        let mut app = App::new(Box::new(MenuLayer::new(Button::new("Act"))), Theme::light());
        app.resize(WINDOW, 1.0);
        let _ = app.update_root(|r, _| {
            let layer = (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
            let at = Point::new(WINDOW.w - 4.0, 8.0);
            let _ = layer.open_at("Ctx", spec(levels), at, None);
        });
        expand(&mut app, levels);
        // The first submenu has no room on the right, so it opens left. A deeper one finds room
        // on the right of a panel that opened left.
        let first = if levels > 1 { "Level 2" } else { "Child" };
        let snap = app.a11y_snapshot();
        let inner = snap.node(node_id(&app, first)).unwrap().bounds;
        let opener = snap.node(node_id(&app, "Level 1")).unwrap().bounds;
        assert!(
            inner.right() <= opener.x + 4.0,
            "the first submenu opened right"
        );
        assert!(
            clips_hold_child(&app),
            "a clip hides the item at depth {levels}"
        );
    }
}
