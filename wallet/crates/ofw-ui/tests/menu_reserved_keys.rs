#![forbid(unsafe_code)]

//! A menu keeps its unmodified navigation and activation keys. An entry bound to one of them as a
//! shortcut neither runs on that key nor advertises it, so the highlighted entry stays reachable.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{A11yKey, App, Event, Key, Menu, MenuEntry, MenuSpec, Mods, NodeIdMap, Size, Theme};

fn item(id: u32, title: &str, key: Option<Key>) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key: key.map(|k| (k, Mods::NONE)),
        enabled: true,
    }
}

fn press(app: &mut App, key: Key) {
    let _ = app.handle(Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    });
}

#[test]
fn menu_keys_bound_as_shortcuts_still_navigate_and_activate_the_highlighted_entry() {
    let items = vec![
        item(1, "First", None),
        item(2, "Second", Some(Key::Enter)),
        item(3, "Third", Some(Key::Space)),
        item(4, "Fourth", Some(Key::Down)),
    ];
    let mut ids = NodeIdMap::new();
    let mid = ids.id_for_key(A11yKey::widget("menu"));
    let ran = Rc::new(RefCell::new(Vec::new()));
    let log = ran.clone();
    let menu = Menu::new("M", MenuSpec { items })
        .with_id(mid)
        .on_command(move |_, out, _| log.borrow_mut().push(out.command_id));
    let mut app = App::with_id_map(Box::new(menu), Theme::light(), ids);
    app.resize(Size::new(320.0, 240.0), 1.0);
    let _ = app.set_focus(Some(mid));
    press(&mut app, Key::Enter);
    press(&mut app, Key::Space);
    press(&mut app, Key::Down);
    press(&mut app, Key::Enter);
    assert_eq!(*ran.borrow(), [1, 1, 2]);
    let snap = app.a11y_snapshot();
    let advertised = snap.nodes.iter().filter_map(|n| n.description.as_deref());
    let hints: Vec<&str> = advertised.filter(|d| d.starts_with("Shortcut")).collect();
    assert!(hints.is_empty(), "reserved keys advertised: {hints:?}");
}
