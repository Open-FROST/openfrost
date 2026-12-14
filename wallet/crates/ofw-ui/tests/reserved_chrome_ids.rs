#![forbid(unsafe_code)]

//! The id map reserves every id a build passes through, also ids from another map that a chrome
//! widget shows only after layout, and the ids of rail items. No later node of the same build
//! takes one of those numbers, so the window stays unlocked.

use std::any::Any;

use ofw_ui::{
    A11yKey, App, Assurance, Button, Column, Dialog, Header, Label, NodeId, NodeIdMap, RailItem,
    SideRail, SignerInfo, SignerTile, SignerTileState, SignerTransport, Size, Theme, Widget,
};

/// `foreign_id` gives the first id of a map other than the app's, which the app's map would hand
/// out again unless it reserves it.
fn foreign_id() -> NodeId {
    NodeIdMap::new().id_for_key(A11yKey::widget("foreign"))
}

/// `assert_unlocked_with` checks the first build and a later one, because a build that collides
/// retires the colliding key and the next build can hide the lock.
fn assert_unlocked_with(root: impl Widget + 'static, shown: NodeId) {
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(!app.is_locked(), "a reused id locked the first build");
    app.resize(Size::new(640.0, 400.0), 1.0);
    assert!(!app.is_locked(), "a reused id locked the window");
    assert!(app.a11y_snapshot().node(shown).is_some());
}

#[test]
fn header_action_from_another_map_keeps_its_id() {
    let act = foreign_id();
    let hdr = Header::new("Main", (2, 3)).with_action(Button::new("Send").with_id(act));
    assert_unlocked_with(hdr, act);
}

#[test]
fn signer_tile_action_from_another_map_keeps_its_id() {
    let act = foreign_id();
    let info = SignerInfo {
        slot: 1,
        nickname: "Desk".into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: "ab01..ef01".into(),
        assurance: Assurance::Strong,
        transport: SignerTransport::Qr,
        state: SignerTileState::ShowQr,
        selected: false,
    };
    assert_unlocked_with(SignerTile::new(info).action_button_id(act), act);
}

#[test]
fn rail_item_from_another_map_keeps_its_id() {
    let item = foreign_id();
    let rail = SideRail::new(vec![RailItem::new("Send").with_id(item)]);
    let root = Column::new().push(Header::new("Main", (2, 3))).push(rail);
    assert_unlocked_with(root, item);
}

#[test]
fn a_closed_dialog_keeps_its_heading_id_from_another_map_reserved() {
    let heading = foreign_id();
    let body = Label::new("Nothing to review");
    let dlg = Dialog::new(Header::new("Main", (2, 3)), body)
        .title("Review")
        .heading_id(heading);
    let mut app = App::new(Box::new(dlg), Theme::light());
    app.resize(Size::new(640.0, 400.0), 1.0);
    let _ = app.update_root(|root, _| {
        let dlg = (root as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        let _ = dlg.open_from(None);
    });
    assert!(!app.is_locked(), "opening the dialog reused its heading id");
    assert!(app.a11y_snapshot().node(heading).is_some());
}
