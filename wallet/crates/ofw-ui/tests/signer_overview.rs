#![forbid(unsafe_code)]

use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{
    A11yAction, A11yResult, App, Button, Column, Label, Role, SignerTile, Size, Theme, Widget,
};

#[test]
fn overview_uses_the_signer_name_budget_without_selection_controls() {
    let name = format!("A\u{202e}{}", "B".repeat(200));
    let tile = SignerTile::overview(
        42,
        &name,
        Column::new().push(Label::new("Ready")),
        Button::new("Details"),
    );
    let id = tile.id();
    let mut app = App::new(Box::new(tile), Theme::light());
    app.resize(Size::new(520., 160.), 1.);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let group = snap.node(id).unwrap();
    assert_eq!(group.role, Role::Group);
    assert!(group.name.starts_with("Signer 42, A[U+202E RLO]"));
    assert!(group.name.chars().count() <= 160);
    assert!(!snap.nodes.iter().any(|n| n.role == Role::CheckBox));
    assert!(!snap.to_json().contains('\u{202e}'));
}

#[test]
fn focusing_details_reveals_the_whole_group_including_its_last_line() {
    let mut page = Column::new();
    let mut last = None;
    for slot in 1..=5 {
        let details = Button::new("Details");
        let id = details.id();
        let lines = Column::new()
            .push(Label::new("Ready"))
            .push(Label::new("Backup not confirmed"));
        let tile = SignerTile::overview(slot, "Desk", lines, details);
        last = Some((tile.id(), id));
        page = page.push(tile);
    }
    let pane = ScrollPane::intrinsic(page).reveal_groups();
    let mut app = App::new(Box::new(pane), Theme::light());
    let size = Size::new(520., 150.);
    app.resize(size, 1.);
    let (group, button) = last.unwrap();
    assert_eq!(
        app.perform_a11y(button, A11yAction::Focus, None).0,
        A11yResult::Handled
    );
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let bounds = snap.node(group).unwrap().bounds;
    assert!(bounds.y >= 0. && bounds.bottom() <= size.h, "{bounds:?}");
}

#[test]
fn label_previews_keep_the_truncation_notice_in_the_speech_budget() {
    let label = Label::new(format!("[\u{202e}{}", "W".repeat(500))).preview();
    let id = label.id();
    let mut app = App::new(Box::new(label), Theme::light());
    app.resize(Size::new(420., 100.), 1.);
    let snap = app.a11y_snapshot();
    let value = snap.node(id).unwrap().value.as_ref().unwrap();
    let ofw_ui::A11yValue::Text(text) = value else {
        panic!("missing preview")
    };
    assert!(text.starts_with("[U+005B][U+202E RLO]"));
    assert!(text.contains("label truncated"));
    assert!(text.chars().count() <= 160);
}
