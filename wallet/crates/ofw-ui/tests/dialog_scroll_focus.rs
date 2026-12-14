#![forbid(unsafe_code)]

//! A dialog keeps the focused control, or the active item of a focused composite, inside its
//! viewport. Keyboard moves of an active menu row or rail item reveal it, and a reflow that moves
//! a visible focused control out of view brings it back. A wheel scroll still stays put.

use std::any::Any;

use ofw_ui::{
    A11yKey, A11yNode, App, Button, Dialog, DialogKind, Event, Key, Menu, MenuEntry, MenuLayer,
    MenuSpec, Mods, NodeId, NodeIdMap, Point, RailItem, Rect, SideRail, Size, Theme,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn press(app: &mut App, k: Key) {
    let _ = app.handle(Event::Key {
        key: k,
        mods: Mods::NONE,
        down: true,
    });
}

fn node(app: &App, name: &str) -> A11yNode {
    let snap = app.a11y_snapshot();
    snap.nodes.iter().find(|n| n.name == name).unwrap().clone()
}

/// `shown_whole` reports whether the node's clip, the dialog viewport, holds all of its bounds.
fn shown_whole(n: &A11yNode) -> bool {
    let clip: Rect = n.clip.unwrap_or(n.bounds);
    let b = n.bounds;
    b.y >= clip.y - 0.5 && b.bottom() <= clip.bottom() + 0.5
}

fn rows(count: u32) -> MenuSpec {
    let item = |i: u32| MenuEntry::Item {
        id: i,
        title: format!("Row {i}"),
        key: None,
        enabled: true,
    };
    MenuSpec {
        items: (1..=count).map(item).collect(),
    }
}

#[test]
fn dialog_reveals_the_active_menu_row_that_keys_move() {
    let mut ids = NodeIdMap::new();
    let (bg, mid) = (id(&mut ids, "bg"), id(&mut ids, "mid"));
    let mut layer = MenuLayer::new(Button::new("Act").with_id(bg)).menu_id(mid);
    *layer.menu_mut() = Menu::new("Tall", MenuSpec::default()).with_id(mid);
    let _ = layer.open_at("Tall", rows(30), Point::ZERO, Some(bg));
    let mut dlg = Dialog::new(Button::new("BG"), layer).title("Wrap");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(500.0, 220.0), 1.0);
    press(&mut app, Key::End);
    assert!(
        shown_whole(&node(&app, "Row 30")),
        "End left the last row clipped"
    );
    press(&mut app, Key::Home);
    assert!(
        shown_whole(&node(&app, "Row 1")),
        "Home left the first row clipped"
    );
}

/// `rail_dialog_app` opens a dialog around a tall side rail in a window `height` points high and
/// focuses the rail.
fn rail_dialog_app(height: f32) -> App {
    let mut ids = NodeIdMap::new();
    let rail_id = id(&mut ids, "rail");
    let items: Vec<RailItem> = (0..24)
        .map(|i| RailItem::new(format!("Page {i}")))
        .collect();
    let rail = SideRail::new(items).with_id(rail_id);
    let mut dlg = Dialog::new(Button::new("BG"), rail).title("Pages");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(400.0, height), 1.0);
    let _ = app.set_focus(Some(rail_id));
    app
}

#[test]
fn dialog_reveals_the_active_rail_item_that_keys_move() {
    // At 56 points the dialog viewport is exactly one rail item high, with no room for a margin.
    for height in [240.0, 56.0] {
        let mut app = rail_dialog_app(height);
        press(&mut app, Key::End);
        let last = node(&app, "Page 23");
        assert!(
            shown_whole(&last),
            "End left the last item clipped at {height}"
        );
    }
}

/// `done_dialog` opens a dialog with a short note and a focused `Done` button. It returns the
/// dialog, the button and the heading.
fn done_dialog(ids: &mut NodeIdMap) -> (Dialog, NodeId, NodeId) {
    let (done, heading) = (id(ids, "done"), id(ids, "heading"));
    let mut dlg = Dialog::new(Button::new("BG"), Button::new("Done").with_id(done))
        .heading_id(heading)
        .title("Saved")
        .description("Short note.");
    let _ = dlg.open_from(None);
    (dlg, done, heading)
}

fn set_note(app: &mut App, note: String) {
    let _ = app.update_root(|r, _| {
        let dlg = (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        dlg.set_header(DialogKind::Standard, "Saved", note, false);
    });
}

fn bounds_of(app: &App, id: NodeId) -> A11yNode {
    app.a11y_snapshot().node(id).unwrap().clone()
}

#[test]
fn dialog_brings_back_a_focused_control_that_a_reflow_pushed_out() {
    let mut ids = NodeIdMap::new();
    let (dlg, done, _) = done_dialog(&mut ids);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(400.0, 220.0), 1.0);
    assert_eq!(app.focus(), Some(done));
    set_note(&mut app, "word ".repeat(95));
    assert!(
        shown_whole(&bounds_of(&app, done)),
        "the reflow left Done out of view"
    );
}

#[test]
fn dialog_keeps_a_wheel_scroll_across_a_reflow() {
    let mut ids = NodeIdMap::new();
    let (dlg, done, heading) = done_dialog(&mut ids);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(400.0, 220.0), 1.0);
    set_note(&mut app, "word ".repeat(95));
    let _ = app.handle(Event::Scroll {
        dx: 0.0,
        dy: -400.0,
        at: Point::new(200.0, 110.0),
    });
    let top = bounds_of(&app, heading).bounds.y;
    assert!(
        !shown_whole(&bounds_of(&app, done)),
        "the wheel left Done in view"
    );
    set_note(&mut app, "word ".repeat(96));
    assert_eq!(
        bounds_of(&app, heading).bounds.y,
        top,
        "a reflow undid the wheel scroll"
    );
    assert!(
        !shown_whole(&bounds_of(&app, done)),
        "a reflow undid the wheel scroll"
    );
}
