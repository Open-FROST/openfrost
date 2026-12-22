#![forbid(unsafe_code)]
use ofw_ui::{
    A11yAction, A11yResult, App, BackendStatus, Column, Label, NodeId, RailItem, Role, SideRail,
    SignerTile, Size, StatusBar, Theme,
};
use std::{cell::Cell, rc::Rc};

#[test]
fn a_demo_choice_does_not_invent_a_signer_response_or_chip_type() {
    let id = NodeId::next();
    let marked = Rc::new(Cell::new(false));
    let copy = marked.clone();
    let tile = SignerTile::choice(
        7,
        "Desk",
        Column::new().push(Label::new("USB")),
        id,
        false,
        move |_, on, _| copy.set(on),
    );
    let mut app = App::new(Box::new(tile), Theme::light());
    app.resize(Size::new(600., 150.), 1.);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.node(id).unwrap().role, Role::CheckBox);
    assert!(!snap.to_json().contains("assurance"));
    assert_eq!(
        app.perform_a11y(id, A11yAction::Toggle, None).0,
        A11yResult::Handled
    );
    assert!(marked.get());
}

#[test]
fn send_notice_and_cleared_coin_badge_have_matching_accessible_text() {
    const NOTICE: &str = "Demo: no signer was asked";
    let mut bar = StatusBar::new(BackendStatus::Offline {
        name: "Node".into(),
    });
    assert!(bar.set_notice(Some(NOTICE)));
    assert!(!bar.set_notice(Some(NOTICE)));
    let mut rail = SideRail::new(vec![RailItem::new("Coins")]).with_badge(0, "1 needs a label");
    rail.set_badge(0, None);
    let mut app = App::new(Box::new(Column::new().push(bar).push(rail)), Theme::light());
    app.resize(Size::new(600., 300.), 1.);
    let tree = app.a11y_snapshot().to_json();
    assert!(tree.contains(NOTICE));
    assert!(!tree.contains("needs a label"));
}

#[test]
fn a_narrow_amount_shows_no_partial_digits_but_speaks_all_of_them() {
    let label = Label::new("Fee 1234567890 sats").whole();
    let mut app = App::new(Box::new(label), Theme::light());
    app.resize(Size::new(76., 40.), 1.);
    assert!(app
        .a11y_snapshot()
        .to_json()
        .contains("Fee 1234567890 sats"));
    let clipped = app.render().pixels().to_vec();
    let mut blank = App::new(Box::new(Label::new("")), Theme::light());
    blank.resize(Size::new(76., 40.), 1.);
    assert_eq!(clipped, blank.render().pixels());
}
