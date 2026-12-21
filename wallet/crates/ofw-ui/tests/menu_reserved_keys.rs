#![forbid(unsafe_code)]

//! A menu keeps its unmodified navigation and activation keys, and leaves `Tab` and `Shift+Tab` to
//! focus traversal. An entry bound to one of them as a shortcut neither runs on that key nor
//! advertises it, so the highlighted entry and the next control stay reachable.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yKey, App, Button, Column, Event, Key, Menu, MenuEntry, MenuSpec, Mods, NodeId, NodeIdMap,
    Size, Theme,
};

fn item(id: u32, title: &str, key: Option<Key>) -> MenuEntry {
    bound(id, title, key.map(|k| (k, Mods::NONE)))
}

fn bound(id: u32, title: &str, key: Option<(Key, Mods)>) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key,
        enabled: true,
    }
}

fn press(app: &mut App, key: Key) {
    press_with(app, key, Mods::NONE);
}

fn press_with(app: &mut App, key: Key, mods: Mods) {
    let _ = app.handle(Event::Key {
        key,
        mods,
        down: true,
    });
}

fn shortcut_hints(app: &App) -> Vec<String> {
    let snap = app.a11y_snapshot();
    let advertised = snap.nodes.iter().filter_map(|n| n.description.as_deref());
    let hints = advertised.filter(|d| d.starts_with("Shortcut"));
    hints.map(str::to_string).collect()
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
    let hints = shortcut_hints(&app);
    assert!(hints.is_empty(), "reserved keys advertised: {hints:?}");
}

const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::NONE
};

/// `menu_beside_button` focuses a standalone menu whose entries are bound to `Tab` and `Shift+Tab`,
/// above a `Next` button. It returns the app, the menu's id, the button's id and the commands run.
fn menu_beside_button() -> (App, NodeId, NodeId, Rc<RefCell<Vec<u32>>>) {
    let items = vec![
        bound(1, "Forward", Some((Key::Tab, Mods::NONE))),
        bound(2, "Back", Some((Key::Tab, SHIFT))),
    ];
    let mut ids = NodeIdMap::new();
    let mid = ids.id_for_key(A11yKey::widget("menu"));
    let next = ids.id_for_key(A11yKey::widget("next"));
    let ran = Rc::new(RefCell::new(Vec::new()));
    let log = ran.clone();
    let menu = Menu::new("M", MenuSpec { items })
        .with_id(mid)
        .on_command(move |_, out, _| log.borrow_mut().push(out.command_id));
    let root = Column::new()
        .push(menu)
        .push(Button::new("Next").with_id(next));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(320.0, 240.0), 1.0);
    let _ = app.set_focus(Some(mid));
    (app, mid, next, ran)
}

#[test]
fn a_standalone_menu_leaves_tab_and_shift_tab_to_focus_traversal() {
    let (mut app, mid, next, ran) = menu_beside_button();
    press(&mut app, Key::Tab);
    assert_eq!(app.focus(), Some(next), "Tab stayed in the menu");
    press_with(&mut app, Key::Tab, SHIFT);
    assert_eq!(app.focus(), Some(mid), "Shift+Tab never reached the menu");
    press_with(&mut app, Key::Tab, SHIFT);
    assert_ne!(app.focus(), Some(mid), "Shift+Tab stayed in the menu");
    assert!(
        ran.borrow().is_empty(),
        "a traversal key ran {:?}",
        ran.borrow()
    );
    let hints = shortcut_hints(&app);
    assert!(hints.is_empty(), "traversal keys advertised: {hints:?}");
}

// macOS translates VK_SPACE to Key::Space even when a modifier is down.
const MAC_SPACE: Key = Key::Space;

fn shortcut_menu(binding: Key, mods: Mods) -> (App, Rc<RefCell<Vec<u32>>>) {
    let items = vec![
        item(1, "First", None),
        bound(2, "Second", Some((binding, mods))),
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
    (app, ran)
}

#[test]
fn either_plain_space_activates_the_highlight_without_a_hint() {
    let (mut app, ran) = shortcut_menu(Key::Char(' '), Mods::NONE);
    press(&mut app, MAC_SPACE);
    press(&mut app, Key::Char(' '));
    assert!(shortcut_hints(&app).is_empty());
    assert_eq!(*ran.borrow(), [1, 1]);
}

#[test]
fn modified_space_matches_across_the_macos_translation() {
    for (binding, event) in [(Key::Char(' '), MAC_SPACE), (MAC_SPACE, Key::Char(' '))] {
        let (mut app, ran) = shortcut_menu(binding, SHIFT);
        press_with(&mut app, event, SHIFT);
        assert_eq!(shortcut_hints(&app), ["Shortcut Shift+Space"]);
        assert_eq!(*ran.borrow(), [2]);
    }
}

#[test]
fn modified_keys_never_put_a_mark_on_the_spoken_separator() {
    let mods = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    for (key, label) in [
        ('\u{301}', "[U+0301]"),
        ('\u{3099}', "U+3099"),
        ('\u{93E}', "U+093E"),
        ('é', "é"),
    ] {
        let (mut app, ran) = shortcut_menu(Key::Char(key), mods);
        assert_eq!(shortcut_hints(&app), [format!("Shortcut Ctrl+{label}")]);
        press_with(&mut app, Key::Char(key), mods);
        assert_eq!(*ran.borrow(), [2]);
    }
}

#[test]
fn a_long_shortcut_yields_to_the_title_but_still_works() {
    let mods = Mods {
        ctrl: true,
        alt: true,
        shift: true,
        cmd: true,
    };
    let (mut app, ran) = shortcut_menu(Key::Backspace, mods);
    // The menu reserves plain Space, so it paints the same titles without a hint.
    let (mut reference, _) = shortcut_menu(Key::Space, Mods::NONE);
    for width in [120.0, 160.0] {
        let size = Size::new(width, 120.0);
        app.resize(size, 1.0);
        reference.resize(size, 1.0);
        assert!(app.render().pixels() == reference.render().pixels());
        assert_eq!(
            shortcut_hints(&app),
            ["Shortcut Ctrl+Alt+Shift+Cmd+Backspace"]
        );
    }
    press_with(&mut app, Key::Backspace, mods);
    assert_eq!(*ran.borrow(), [2]);
}

#[test]
fn a_fitting_shortcut_still_paints_beside_the_title() {
    let (mut app, _) = shortcut_menu(Key::Char('x'), Mods::NONE);
    let (mut reference, _) = shortcut_menu(Key::Space, Mods::NONE);
    let size = Size::new(160.0, 120.0);
    app.resize(size, 1.0);
    reference.resize(size, 1.0);
    assert!(app.render().pixels() != reference.render().pixels());
}
