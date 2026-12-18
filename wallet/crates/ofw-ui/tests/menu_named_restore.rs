#![forbid(unsafe_code)]

//! A popup opened with a named return stop keeps that stop, `None` included, through a plain
//! reopening for the same opener, in the same update or a later one, with or without a close
//! between. The plain reopening does not learn the focused stop in its place.

use std::any::Any;

use ofw_ui::{
    A11yKey, App, Button, Column, Event, Key, MenuEntry, MenuLayer, MenuSpec, Mods, NodeId,
    NodeIdMap, Point, Size, Theme, Widget,
};

fn spec() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Go".into(),
            key: None,
            enabled: true,
        }],
    }
}

/// `two_buttons` shows buttons `a` and `b` behind a menu layer, with `a` focused.
fn two_buttons() -> (App, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let a = ids.id_for_key(A11yKey::widget("a"));
    let b = ids.id_for_key(A11yKey::widget("b"));
    let bg = Column::new()
        .push(Button::new("A").with_id(a))
        .push(Button::new("B").with_id(b));
    let mut app = App::with_id_map(Box::new(MenuLayer::new(bg)), Theme::light(), ids);
    app.resize(Size::new(320.0, 200.0), 1.0);
    let _ = app.set_focus(Some(a));
    assert_eq!(app.focus(), Some(a));
    (app, a, b)
}

fn layer(r: &mut dyn Widget) -> &mut MenuLayer {
    (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap()
}

/// `reopen` reopens the popup for `opener` with `open_at`, after a close when `close_first`.
fn reopen(layer: &mut MenuLayer, opener: NodeId, close_first: bool) {
    if close_first {
        let _ = layer.close();
    }
    let _ = layer.open_at("Ctx", spec(), Point::ZERO, Some(opener));
}

fn escape(app: &mut App) {
    let _ = app.handle(Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    });
}

#[test]
fn a_plain_reopen_in_the_opening_update_keeps_the_named_stop() {
    for close_first in [false, true] {
        let (mut app, a, b) = two_buttons();
        let _ = app.update_root(|r, _| {
            let layer = layer(r);
            let _ = layer.open_at_with_focus("Ctx", spec(), Point::ZERO, Some(a), Some(b));
            reopen(layer, a, close_first);
        });
        escape(&mut app);
        assert_eq!(app.focus(), Some(b), "close first: {close_first}");
    }
}

#[test]
fn a_plain_reopen_keeps_a_named_stop_of_none() {
    for close_first in [false, true] {
        let (mut app, a, _) = two_buttons();
        let _ = app.update_root(|r, _| {
            let _ = layer(r).open_at_with_focus("Ctx", spec(), Point::ZERO, Some(a), None);
        });
        let _ = app.update_root(|r, _| reopen(layer(r), a, close_first));
        escape(&mut app);
        assert_eq!(app.focus(), None, "close first: {close_first}");
    }
}

/// The app's first layout also settles the held stop. The opener's widget holds an id its key
/// retired, and the refresh names the key's new id, so only the id map tells they are one.
#[test]
fn a_named_stop_held_across_an_aliased_refresh_survives_the_first_layout() {
    let mut ids = NodeIdMap::new();
    let old = ids.id_for_key(A11yKey::widget("a"));
    let _ = ids.retire(old);
    let new = ids.id_for_key(A11yKey::widget("a"));
    let b = ids.id_for_key(A11yKey::widget("b"));
    assert_ne!(old, new, "the key kept its retired id");
    let bg = Column::new()
        .push(Button::new("A").with_id(old))
        .push(Button::new("B").with_id(b));
    let mut layer = MenuLayer::new(bg);
    let _ = layer.open_at_with_focus("Ctx", spec(), Point::ZERO, Some(old), Some(b));
    let _ = layer.open_at("Ctx", spec(), Point::ZERO, Some(new));
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    escape(&mut app);
    assert_eq!(app.focus(), Some(b));
}
