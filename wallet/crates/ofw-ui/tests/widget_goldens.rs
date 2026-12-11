use std::path::Path;

use ofw_raster::encode_png;
use ofw_ui::{
    A11yAction, A11yKey, App, Button, Column, Event, Label, NodeId, NodeIdMap, Padding, Role,
    SecureTextField, Size, TextField, TextStyle, Theme,
};

const SCREENS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/screens");
const TREE_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/trees/basic_widgets.json"
);

fn assert_screen(name: &str, app: &mut App, size: Size) {
    for (label, scale) in [("1x", 1.0_f32), ("2x", 2.0_f32)] {
        app.resize(size, scale);
        let actual = encode_png(app.render());
        let path = format!("{SCREENS_DIR}/{name}@{label}.png");
        if std::env::var("UPDATE_SCREENS").as_deref() == Ok("1") {
            std::fs::create_dir_all(SCREENS_DIR).expect("create screens dir");
            std::fs::write(&path, &actual).expect("write screen golden");
        }
        let expected = std::fs::read(&path).unwrap_or_else(|e| panic!("missing {path}: {e}"));
        assert_eq!(actual, expected, "screen golden mismatch for {path}");
    }
}

fn button_scene(label: &str, primary: bool, focused: bool) -> App {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("btn"));
    let mut btn = Button::new(label).with_id(id);
    if primary {
        btn = btn.primary();
    }
    let root = Column::new().padding(Padding::all(12.0)).push(btn);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    let _ = app.set_focus(focused.then_some(id));
    app
}

fn field_scene(value: Option<&str>, select: Option<(usize, usize)>) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("field"));
    let mut field = TextField::new()
        .with_id(id)
        .with_name("Memo")
        .placeholder("Enter memo")
        .width(200.0);
    if let Some(text) = value {
        field = field.with_value(text);
    }
    let root = Column::new().padding(Padding::all(12.0)).push(field);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    if let Some((start, end)) = select {
        let _ = app.set_focus(Some(id));
        let _ = app.perform_a11y(id, A11yAction::SetSelection(start, end), None);
    } else {
        let _ = app.set_focus(None);
    }
    (app, id)
}

#[test]
fn golden_button_screens_match_at_1x_and_2x() {
    let mut normal = button_scene("Send", false, false);
    assert_screen("button-normal", &mut normal, Size::new(140.0, 56.0));

    let mut focused = button_scene("Send", false, true);
    assert_screen("button-focused", &mut focused, Size::new(140.0, 56.0));

    let mut primary = button_scene("Broadcast", true, false);
    assert_screen("button-primary", &mut primary, Size::new(160.0, 56.0));
}

#[test]
fn golden_text_field_screens_match_at_1x_and_2x() {
    let (mut empty, _) = field_scene(None, None);
    assert_screen("field-empty", &mut empty, Size::new(224.0, 56.0));

    let (mut selected, _) = field_scene(Some("OpenFROST"), Some((4, 9)));
    assert_screen("field-selection", &mut selected, Size::new(224.0, 56.0));
}

fn key_id(ids: &mut NodeIdMap, name: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(name))
}

fn build_basic_widgets_root(ids: &mut NodeIdMap) -> (Column, NodeId, NodeId, NodeId) {
    let (main_id, title_id) = (key_id(ids, "unlock-main"), key_id(ids, "unlock-title"));
    let (deco_id, memo_id) = (key_id(ids, "unlock-deco"), key_id(ids, "unlock-memo"));
    let (pw_id, ok_id) = (key_id(ids, "unlock-pw"), key_id(ids, "unlock-ok"));
    let title = Label::new("Wallet unlock")
        .with_id(title_id)
        .style(TextStyle::Strong);
    let deco = Label::new("•").with_id(deco_id).decorative(true);
    let memo = TextField::new()
        .with_id(memo_id)
        .with_name("Note")
        .with_value("Main");
    let pw = SecureTextField::new(32)
        .with_id(pw_id)
        .with_name("Device password");
    let root = Column::new()
        .with_id(main_id)
        .with_a11y(Role::Main, "Unlock wallet")
        .padding(Padding::all(12.0))
        .gap(8.0)
        .push(title)
        .push(deco)
        .push(memo)
        .push(pw)
        .push(Button::new("Unlock").with_id(ok_id).primary());
    (root, deco_id, pw_id, ok_id)
}

fn build_basic_widgets_app() -> (App, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let (root, deco_id, pw_id, ok_id) = build_basic_widgets_root(&mut ids);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids).with_title("Wallet");
    app.resize(Size::new(300.0, 220.0), 1.0);
    let _ = app.set_focus(Some(pw_id));
    app.handle(Event::Text("hunter2".into()));
    let _ = app.take_a11y_events();
    let _ = app.set_focus(Some(ok_id));
    (app, deco_id, ok_id)
}

#[test]
fn golden_basic_widgets_a11y_tree_matches_fixture() {
    let (app, deco_id, ok_id) = build_basic_widgets_app();
    let snap = app.a11y_snapshot();
    snap.validate().expect("basic widgets tree validates");
    assert!(snap.node(deco_id).is_none());
    assert_eq!(snap.focus, Some(ok_id));

    let actual = snap.to_json();
    assert!(!actual.contains("hunter2"));
    if std::env::var("UPDATE_TREES").as_deref() == Ok("1") {
        if let Some(parent) = Path::new(TREE_PATH).parent() {
            std::fs::create_dir_all(parent).expect("create trees dir");
        }
        std::fs::write(TREE_PATH, &actual).expect("write tree golden");
    }
    let expected = std::fs::read_to_string(TREE_PATH).expect("missing basic_widgets.json");
    assert_eq!(actual, expected);
}
