#![forbid(unsafe_code)]

use std::any::Any;

use ofw_ui::{
    A11yAction, A11yKey, A11yResult, App, Assurance, BackendStatus, Button, Column, Header,
    NetworkKind, NodeId, NodeIdMap, Padding, RailItem, SideRail, SignerInfo, SignerPresence,
    SignerStatusDot, SignerTile, SignerTileState, SignerTransport, Size, States, StatusBar, Theme,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn info(slot: u16, nick: &str, state: SignerTileState) -> SignerInfo {
    SignerInfo {
        slot,
        nickname: nick.into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: format!("ab0{slot}..ef0{slot}"),
        assurance: Assurance::Strong,
        transport: SignerTransport::Qr,
        state,
        selected: true,
    }
}

fn dot(slot: u16, name: &str) -> SignerStatusDot {
    SignerStatusDot {
        slot,
        name: name.into(),
        presence: SignerPresence::Here,
    }
}

#[test]
fn header_narrow_200_wraps_long_balance_and_omits_clipped_action() {
    let mut ids = NodeIdMap::new();
    let (hdr_id, act_id) = (id(&mut ids, "hdr"), id(&mut ids, "act"));
    let hdr = Header::new("Treasury", (2, 3))
        .with_id(hdr_id)
        .network(NetworkKind::Testnet4, false)
        .balance_sats(Some(2_099_999_999_998_000))
        .with_action(Button::new("Send").with_id(act_id));
    let mut app = App::with_id_map(Box::new(hdr), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(220.0, 380.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("tall narrow header validates");
    let hbounds = snap.node(hdr_id).unwrap().bounds;
    let bal = snap
        .nodes
        .iter()
        .find(|n| n.name == "Wallet balance")
        .unwrap();
    assert!(bal.bounds.h > 40.0 && bal.clip == Some(hbounds));
    assert!(snap.node(act_id).unwrap().bounds.bottom() <= hbounds.bottom());
    app.resize(Size::new(220.0, 60.0), 1.0);
    let tight = app.a11y_snapshot();
    tight.validate().expect("clipped header validates");
    assert!(tight.node(act_id).is_none());
}

#[test]
fn signer_tile_zero_height_clamped_children_are_not_focusable_or_actionable() {
    let mut ids = NodeIdMap::new();
    let (c3, c4, b4) = (id(&mut ids, "c3"), id(&mut ids, "c4"), id(&mut ids, "b4"));
    let col = Column::new()
        .padding(Padding::all(6.0))
        .gap(5.0)
        .push(SignerTile::new(info(1, "One", SignerTileState::Ready)))
        .push(SignerTile::new(info(2, "Two", SignerTileState::Ready)))
        .push(SignerTile::new(info(3, "Three", SignerTileState::Waiting)).check_id(c3))
        .push(
            SignerTile::new(info(4, "Four", SignerTileState::ShowQr))
                .check_id(c4)
                .action_button_id(b4),
        );
    let mut app = App::with_id_map(Box::new(col), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(680.0, 220.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("clamped tiles validate");
    for cid in [c3, c4] {
        let n = snap.node(cid).unwrap();
        assert!(!n.states.contains(States::FOCUSABLE) && n.actions.is_empty());
        assert_eq!(
            app.perform_a11y(cid, A11yAction::Toggle, None).0,
            A11yResult::Unsupported
        );
    }
    assert!(snap.node(b4).is_none());
    assert!(!app.set_focus(Some(c4)).0);
}

fn long_backends() -> [BackendStatus; 3] {
    let name = "Primary Regional Bitcoin Electrum Fulcrum Server";
    [
        BackendStatus::Connected {
            name: name.into(),
            block_height: 890_123,
        },
        BackendStatus::Syncing {
            name: name.into(),
            current_height: 890_000,
            target_height: 890_123,
        },
        BackendStatus::Offline { name: name.into() },
    ]
}

#[test]
fn status_bar_wraps_non_failed_long_backends_and_handles_duplicate_slots() {
    let mut ids = NodeIdMap::new();
    let bar = StatusBar::new(BackendStatus::Offline {
        name: "Core".into(),
    })
    .with_id(id(&mut ids, "sb"))
    .signers(vec![dot(1, "Desk"), dot(1, "Desk copy"), dot(1, "Vault")]);
    let mut app = App::with_id_map(Box::new(bar), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(280.0, 220.0), 1.0);
    app.a11y_snapshot().validate().expect("dup slots validate");
    let one_line = backend_height(&app);
    for status in long_backends() {
        let _ = app.update_root(|r, _| {
            (r as &mut dyn Any)
                .downcast_mut::<StatusBar>()
                .unwrap()
                .set_backend(status.clone());
        });
        assert!(backend_height(&app) > one_line);
        app.a11y_snapshot()
            .validate()
            .expect("wrapped status validates");
    }
}

fn backend_height(app: &App) -> f32 {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == "Backend status")
        .unwrap()
        .bounds
        .h
}

#[test]
fn side_rail_short_viewport_scroll_does_not_oscillate() {
    let items: Vec<RailItem> = (0..6).map(|i| RailItem::new(format!("Item {i}"))).collect();
    let rail = SideRail::new(items).current(2);
    let mut app = App::new(Box::new(rail), Theme::light());
    app.resize(Size::new(180.0, 44.0), 1.0);
    let y1 = item_y(&app, "Item 2");
    app.resize(Size::new(180.0, 44.0), 1.0);
    let y2 = item_y(&app, "Item 2");
    let _ = app.update_root(|_, _| {});
    let y3 = item_y(&app, "Item 2");
    assert_eq!(y1, y2);
    assert_eq!(y2, y3);
}

fn item_y(app: &App, name: &str) -> f32 {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .bounds
        .y
}
