#![forbid(unsafe_code)]

//! A menu command's effects, announcements and focus request survive the close of its popup on
//! every activation path: pointer, keyboard and accessibility.

use std::any::Any;

use ofw_ui::{
    A11yAction, A11yKey, Announcement, App, AppEffect, Button, Column, Event, Key, Menu, MenuEntry,
    MenuLayer, MenuSpec, Mods, MouseButton, NodeId, NodeIdMap, Point, Size, Theme, Widget,
};

const COPIED: &str = "bc1qcopied";
const SPOKEN: &str = "Address copied";

#[derive(Clone, Copy, Debug)]
enum Path {
    Pointer,
    Keyboard,
    Accessibility,
}

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn spec() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 7,
            title: "Copy".into(),
            key: None,
            enabled: true,
        }],
    }
}

/// `layer_app` builds a menu layer whose command writes the clipboard, speaks and moves focus to
/// the `Target` button.
fn layer_app() -> (App, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let (opener, target, mid) = (id(&mut ids, "open"), id(&mut ids, "tgt"), id(&mut ids, "m"));
    let bg = Column::new()
        .push(Button::new("Open").with_id(opener))
        .push(Button::new("Target").with_id(target));
    let mut layer = MenuLayer::new(bg).menu_id(mid);
    *layer.menu_mut() =
        Menu::new("M", MenuSpec::default())
            .with_id(mid)
            .on_command(move |m, _, cx| {
                cx.set_clipboard(m, COPIED.into());
                cx.announce(m, Announcement::polite(SPOKEN));
                cx.request_focus(m, Some(target));
            });
    let mut app = App::with_id_map(Box::new(layer), Theme::light(), ids);
    app.resize(Size::new(360.0, 220.0), 1.0);
    (app, opener, target)
}

fn open(app: &mut App, opener: NodeId) -> Vec<AppEffect> {
    app.update_root(|r, _| {
        let ml = (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap();
        let _ = ml.open_at("Ctx", spec(), Point::new(4.0, 4.0), Some(opener));
    })
}

fn activate(app: &mut App, path: Path) -> Vec<AppEffect> {
    match path {
        Path::Pointer => app.handle(Event::MouseDown {
            at: Point::new(20.0, 18.0),
            button: MouseButton::Left,
            clicks: 1,
            mods: Mods::NONE,
        }),
        Path::Keyboard => app.handle(Event::Key {
            key: Key::Enter,
            mods: Mods::NONE,
            down: true,
        }),
        Path::Accessibility => {
            let item = app
                .a11y_snapshot()
                .nodes
                .iter()
                .find(|n| n.name == "Copy")
                .unwrap()
                .id;
            app.perform_a11y(item, A11yAction::Press, None).1
        }
    }
}

fn wrote_clipboard(effects: &[AppEffect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, AppEffect::Clipboard(text) if text == COPIED))
}

fn spoke(effects: &[AppEffect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, AppEffect::Announce(a) if a.text == SPOKEN))
}

#[test]
fn menu_command_effects_and_focus_survive_the_close_on_every_activation_path() {
    for path in [Path::Pointer, Path::Keyboard, Path::Accessibility] {
        let (mut app, opener, target) = layer_app();
        let _ = app.set_focus(Some(opener));
        let _ = open(&mut app, opener);
        let effects = activate(&mut app, path);
        assert!(
            wrote_clipboard(&effects),
            "{path:?} lost the clipboard write"
        );
        assert!(spoke(&effects), "{path:?} lost the announcement");
        assert_eq!(app.focus(), Some(target), "{path:?} lost the focus request");
        let reopened = open(&mut app, opener);
        assert!(
            !wrote_clipboard(&reopened),
            "{path:?} replayed a stale write"
        );
        assert!(!spoke(&reopened), "{path:?} replayed a stale announcement");
    }
}

fn layer_mut(r: &mut dyn Widget) -> &mut MenuLayer {
    (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap()
}

#[test]
fn replacing_an_open_popup_keeps_its_focus_and_command_opener() {
    let (mut app, opener, _) = layer_app();
    let _ = app.set_focus(Some(opener));
    let _ = open(&mut app, opener);
    let mut fresh = NodeId::next();
    let _ = app.update_root(|r, _| {
        let next = Menu::new("Fresh", spec());
        fresh = next.id();
        *layer_mut(r).menu_mut() = next;
    });
    assert_eq!(app.focus(), Some(fresh));
    let _ = app.handle(Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: true,
    });
    let mut cmd = None;
    let _ = app.update_root(|r, _| cmd = layer_mut(r).take_command());
    assert_eq!(
        cmd.map(|c| (c.opener, c.command_id)),
        Some((Some(opener), 7))
    );
}
