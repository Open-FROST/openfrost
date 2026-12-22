#![forbid(unsafe_code)]

use ofw_ui::{
    A11yText, A11yValue, App, BackendStatus, Button, Column, ColumnWidthDialog, Dialog, Key, Label,
    Menu, MenuEntry, MenuSpec, Mods, RailItem, Role, Row, SecureTextField, SideRail, Size,
    StatusBar, TextField, Theme, Widget,
};

const RAW: &str = "A\u{202E}\u{200B}[LF]";
const SPOKEN: &str = "A[U+202E RLO][U+200B ZWSP][U+005B]LF]";
const PAINT: &str = "A◊◊[LF]";

fn app(widget: impl Widget + 'static) -> App {
    let mut app = App::new(Box::new(widget), Theme::light());
    app.resize(Size::new(650.0, 300.0), 1.0);
    app.a11y_snapshot().validate().unwrap();
    app
}

fn named(widget: impl Widget + 'static) {
    let snap = app(widget).a11y_snapshot();
    assert!(snap.nodes.iter().any(|node| node.name == SPOKEN));
}

#[test]
fn button_and_rail_paint_lozenges_and_name_each_hidden_character() {
    let button = Button::new(RAW);
    assert_eq!(button.label(), PAINT);
    named(button);
    let rail = |name: &str| SideRail::new(vec![RailItem::new(name)]).with_name(name);
    let mut actual = app(rail(RAW));
    assert!(actual.render().pixels() == app(rail(PAINT)).render().pixels());
    let snap = actual.a11y_snapshot();
    assert_eq!(snap.nodes.iter().filter(|n| n.name == SPOKEN).count(), 2);
}

#[test]
fn backend_name_and_recovery_have_distinct_tokens() {
    let failed = |name: &str| {
        StatusBar::new(BackendStatus::Failed {
            name: name.into(),
            recovery: name.into(),
        })
    };
    let mut actual = app(failed(RAW));
    assert!(actual.render().pixels() == app(failed(PAINT)).render().pixels());
    let value = format!("{SPOKEN} failed. {SPOKEN}");
    assert!(actual
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| matches!(&n.value,Some(A11yValue::Text(s)) if s == &value)));
}

#[test]
fn connected_backend_escapes_the_height_value_text() {
    let actual = app(StatusBar::new(BackendStatus::Connected {
        name: RAW.into(),
        block_height: 42,
    }));
    let value = format!("{SPOKEN} connected, block 42");
    assert!(actual
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| matches!(&n.value,Some(A11yValue::Int{value:Some(42), text}) if text == &value)));
}

#[test]
fn modal_title_heading_and_description_escape_once() {
    let sheet = |raw: &str| {
        let mut dlg = Dialog::new(Button::new("Behind"), Button::new("OK"))
            .title(raw)
            .description(raw);
        let _ = dlg.open_from(None);
        app(dlg)
    };
    let mut actual = sheet(RAW);
    assert!(actual.render().pixels() == sheet(PAINT).render().pixels());
    let snap = actual.a11y_snapshot();
    assert_eq!(snap.nodes.iter().filter(|n| n.name == SPOKEN).count(), 2);
    assert!(snap
        .nodes
        .iter()
        .any(|n| matches!(&n.value,Some(A11yValue::Text(s)) if s.as_str() == SPOKEN)));
}

#[test]
fn column_width_prompt_escapes_the_column_name() {
    let snap = app(ColumnWidthDialog::new(RAW, 140.0)).a11y_snapshot();
    assert!(snap
        .nodes
        .iter()
        .any(|n| { matches!(&n.value, Some(A11yValue::Text(s)) if s.contains(SPOKEN)) }));
}

#[test]
fn field_metadata_escapes_independently_of_text_offsets() {
    let field = TextField::new().with_name(RAW).placeholder(RAW);
    let snap = app(field).a11y_snapshot();
    let field = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::TextField)
        .unwrap();
    assert_eq!(field.name, SPOKEN);
    assert_eq!(field.description.as_deref(), Some(SPOKEN));
    named(SecureTextField::new(16).with_name(RAW));
}

#[test]
fn window_and_layout_names_escape_once() {
    named(Row::new().with_a11y(Role::Group, RAW));
    named(Column::new().with_a11y(Role::Group, RAW));
    let snap = app(Label::new("Body")).with_title(RAW).a11y_snapshot();
    assert!(snap.nodes.iter().any(|node| node.name == SPOKEN));
}

#[test]
fn shortcut_description_escapes_a_literal_token_opener() {
    let item = MenuEntry::Item {
        id: 3,
        title: "Previous".into(),
        key: Some((Key::Char('['), Mods::NONE)),
        enabled: true,
    };
    let snap = app(Menu::new("Actions", MenuSpec { items: vec![item] })).a11y_snapshot();
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.description.as_deref() == Some("Shortcut [U+005B]")));
}

#[test]
fn long_blank_labels_and_short_blanks_have_identical_fallbacks() {
    let spaces = " ".repeat(513);
    let button = Button::new(&spaces);
    assert_eq!(button.label(), "Button");
    assert_eq!(ofw_ui::sanitize_live_arg(&spaces), "");
    for build in [
        |s: &str| app(StatusBar::new(BackendStatus::Offline { name: s.into() })),
        |s: &str| app(SideRail::new(vec![RailItem::new(s)]).with_name(s)),
        |s: &str| app(ofw_ui::Header::new(s, (2, 3))),
        |s: &str| app(ColumnWidthDialog::new(s, 140.0)),
        |s: &str| app(SecureTextField::new(32).with_name(s)),
        |s: &str| app(TextField::new().with_name(s)),
        |s: &str| {
            let mut dlg = Dialog::new(Button::new("Open"), Button::new("OK"))
                .title(s)
                .description(s);
            let _ = dlg.open_from(None);
            app(dlg)
        },
    ] {
        let mut short = build("");
        let mut long = build(&spaces);
        assert_eq!(labels(&short), labels(&long));
        assert!(short.render().pixels() == long.render().pixels());
    }
}

fn labels(app: &App) -> Vec<(A11yText, Option<A11yValue>, Option<A11yText>)> {
    app.a11y_snapshot()
        .nodes
        .into_iter()
        .map(|n| (n.name, n.value, n.description))
        .collect()
}

#[test]
fn hidden_whitespace_is_never_treated_as_blank() {
    for (raw, expected) in [
        ("\n", "[LF]"),
        ("\t", "[U+0009]"),
        ("\u{2028}", "[U+2028 LS]"),
    ] {
        let button = Button::new(raw);
        assert_eq!(button.label(), "◊");
        let snap = app(button).a11y_snapshot();
        assert!(snap.nodes.iter().any(|n| n.name == expected));
    }
}

#[test]
fn blank_container_names_fall_back_to_the_role() {
    let row = Row::new()
        .with_a11y(Role::Group, "   ")
        .push(Button::new("Send"));
    let column = Column::new()
        .with_a11y(Role::Navigation, " ".repeat(161))
        .push(row);
    let snap = app(column).a11y_snapshot();
    for role in [Role::Group, Role::Navigation] {
        let n = snap.nodes.iter().find(|n| n.role == role).unwrap();
        assert_eq!(n.name, role.as_str());
    }
}

#[test]
fn backend_folds_spaces_before_the_cap_and_preserves_hidden_breaks() {
    let padded = format!("{}Core{}Node\n", " ".repeat(160), "\u{2002}".repeat(200));
    let backend = |name: String| app(StatusBar::new(BackendStatus::Offline { name }));
    let mut bar = backend(padded);
    let mut expected = backend("Core Node\n".into());
    assert_eq!(labels(&bar), labels(&expected));
    assert!(bar.render().pixels() == expected.render().pixels());
    let value = "Core Node[LF] offline";
    assert!(bar
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| matches!(&n.value,Some(A11yValue::Text(s)) if s.as_str() == value)));
}

fn shortcut_app(c: char) -> App {
    shortcut_with_mods(c, Mods::NONE)
}

fn shortcut_with_mods(c: char, mods: Mods) -> App {
    let item = MenuEntry::Item {
        id: 4,
        title: "Select next wallet entry".into(),
        key: Some((Key::Char(c), mods)),
        enabled: true,
    };
    app(Menu::new("Actions", MenuSpec { items: vec![item] }))
}

#[test]
fn shortcut_paint_and_measurement_use_the_safe_character() {
    let mut actual = shortcut_app('\u{0347}');
    let mut expected = shortcut_app('◊');
    assert!(actual.render().pixels() == expected.render().pixels());
    let snap = actual.a11y_snapshot();
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.description.as_deref() == Some("Shortcut [U+0347]")));
}

#[test]
fn plain_space_hides_its_unreachable_shortcut_name() {
    let snap = shortcut_app(' ').a11y_snapshot();
    let item = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::MenuItem)
        .unwrap();
    assert_eq!(item.description, None);
}

#[test]
fn a_modified_accent_does_not_attach_to_the_separator_in_speech() {
    let mods = Mods {
        ctrl: true,
        shift: true,
        ..Mods::NONE
    };
    for (c, expected) in [('\u{301}', "[U+0301]"), ('[', "[U+005B]")] {
        let snap = shortcut_with_mods(c, mods).a11y_snapshot();
        let item = snap
            .nodes
            .iter()
            .find(|n| n.role == Role::MenuItem)
            .unwrap();
        assert_eq!(
            item.description.as_deref(),
            Some(format!("Shortcut Ctrl+Shift+{expected}").as_str())
        );
    }
}

#[test]
fn a_modified_accent_paints_and_measures_like_a_lozenge() {
    let mods = Mods {
        cmd: true,
        ..Mods::NONE
    };
    let mut actual = shortcut_with_mods('\u{301}', mods);
    let mut expected = shortcut_with_mods('◊', mods);
    assert!(actual.render().pixels() == expected.render().pixels());
}

#[test]
fn width_fit_keeps_a_label_accent_with_its_base_across_kerning() {
    let fonts = ofw_ui::Fonts::bundled();
    let pt = Theme::light().font_size(ofw_ui::TextStyle::Body);
    let width = |s| ofw_font::layout_line(fonts.regular(), s, pt).width;
    let render = |s: &str, w| {
        let mut label = app(Label::new(s));
        label.resize(Size::new(w, 50.0), 1.0);
        label.render().pixels().to_vec()
    };
    let bare = width("y…");
    let accented = width("y\u{301}…");
    assert!(bare < accented);
    assert!(render("y\u{301}W", bare) == render("…", bare));
    assert!(render("y\u{301}W", accented) == render("y\u{301}…", accented));
}
