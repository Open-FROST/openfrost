#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    standard_assurance_warning, A11yAction, A11yKey, A11yResult, A11yValue, App, Assurance, Column,
    Event, Key, Mods, NodeId, NodeIdMap, Role, SignerInfo, SignerTile, SignerTileState,
    SignerTransport, Size, States, Theme,
};

fn sample_info(
    slot: u16,
    assurance: Assurance,
    state: SignerTileState,
    selected: bool,
) -> SignerInfo {
    SignerInfo {
        slot,
        nickname: format!("Signer\u{202E}Name {slot}"),
        manufacturer: "OpenFROST".into(),
        device_id_short: format!("ab0{slot}..ef0{slot}"),
        assurance,
        transport: SignerTransport::Usb,
        state,
        selected,
    }
}

fn two_tiles_app() -> (App, NodeId, NodeId, NodeId, Rc<Cell<usize>>) {
    let mut ids = NodeIdMap::new();
    let g1 = ids.id_for_key(A11yKey::widget("tile-1"));
    let c1 = ids.id_for_key(A11yKey::widget("check-1"));
    let g2 = ids.id_for_key(A11yKey::widget("tile-2"));
    let c2 = ids.id_for_key(A11yKey::widget("check-2"));
    let b2 = ids.id_for_key(A11yKey::widget("qr-2"));
    let qr_clicks = Rc::new(Cell::new(0_usize));
    let log = qr_clicks.clone();
    let t1 = SignerTile::new(sample_info(
        1,
        Assurance::Strong,
        SignerTileState::PlugIn,
        false,
    ))
    .with_id(g1)
    .check_id(c1);
    let t2 = SignerTile::new(SignerInfo {
        transport: SignerTransport::Qr,
        ..sample_info(2, Assurance::Standard, SignerTileState::ShowQr, true)
    })
    .with_id(g2)
    .check_id(c2)
    .action_button_id(b2)
    .on_action(move |_, _| log.set(log.get() + 1));
    let root = Column::new().gap(8.0).push(t1).push(t2);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(620.0, 260.0), 1.0);
    (app, g1, c1, b2, qr_clicks)
}

#[test]
fn signer_tile_uses_group_checkbox_text_for_plugin_waiting_and_button_only_for_show_qr() {
    let (mut app, g1, c1, b2, qr_clicks) = two_tiles_app();
    assert!(!app.is_locked());
    let snap = app.a11y_snapshot();
    snap.validate().expect("signer tiles validate");
    assert_eq!(snap.node(g1).unwrap().role, Role::Group);
    assert!(snap.node(g1).unwrap().name.contains("Signer\u{25CA}Name 1"));
    assert_eq!(snap.node(c1).unwrap().role, Role::CheckBox);
    assert_eq!(snap.node(c1).unwrap().value, Some(A11yValue::Bool(false)));
    assert_eq!(
        snap.nodes.iter().filter(|n| n.role == Role::Button).count(),
        1
    );
    assert_eq!(snap.node(b2).unwrap().role, Role::Button);
    let (res, _) = app.perform_a11y(b2, A11yAction::Press, None);
    assert_eq!(res, A11yResult::Handled);
    assert_eq!(qr_clicks.get(), 1);
}

#[test]
fn signer_tile_focus_never_toggles_selection_while_space_and_a11y_toggle_do() {
    let mut ids = NodeIdMap::new();
    let gid = ids.id_for_key(A11yKey::widget("tile"));
    let cid = ids.id_for_key(A11yKey::widget("check"));
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let log = toggles.clone();
    let tile = SignerTile::new(sample_info(
        1,
        Assurance::Strong,
        SignerTileState::Waiting,
        false,
    ))
    .with_id(gid)
    .check_id(cid)
    .on_toggle(move |checked, _| log.borrow_mut().push(checked));
    let mut app = App::with_id_map(Box::new(tile), Theme::light(), ids);
    app.resize(Size::new(500.0, 120.0), 1.0);
    let _ = app.set_focus(None);
    let (res, _) = app.perform_a11y(cid, A11yAction::Focus, None);
    assert_eq!(res, A11yResult::Handled);
    assert_eq!(app.focus(), Some(cid));
    assert!(toggles.borrow().is_empty());

    app.handle(Event::Key {
        key: Key::Space,
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(*toggles.borrow(), vec![true]);
    assert!(app
        .a11y_snapshot()
        .node(cid)
        .unwrap()
        .states
        .contains(States::CHECKED));

    let (t_res, _) = app.perform_a11y(cid, A11yAction::Toggle, None);
    assert_eq!(t_res, A11yResult::Handled);
    assert_eq!(*toggles.borrow(), vec![true, false]);
    assert!(!app
        .a11y_snapshot()
        .node(cid)
        .unwrap()
        .states
        .contains(States::CHECKED));
}

#[test]
fn signed_tile_description_never_makes_authority_claims() {
    let mut ids = NodeIdMap::new();
    let gid = ids.id_for_key(A11yKey::widget("signed-tile"));
    let tile = SignerTile::new(sample_info(
        3,
        Assurance::Strong,
        SignerTileState::Signed,
        true,
    ))
    .with_id(gid);
    let mut app = App::with_id_map(Box::new(tile), Theme::light(), ids);
    app.resize(Size::new(520.0, 120.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("signed tile validates");
    let group = snap.node(gid).unwrap();
    assert_eq!(group.value, Some(A11yValue::Text("Signed".into())));
    assert!(!group.name.contains("Signed"));
    let desc = group.description.as_deref().unwrap_or("").to_lowercase();
    assert!(desc.contains("received a signature response"));
    assert!(desc.contains("compare every output, the network and the fee with the signer screen"));
    for forbidden in ["safe to sign", "verified", "approved"] {
        assert!(!desc.contains(forbidden), "forbidden claim: {forbidden}");
    }
}

#[test]
fn decision_31_warns_only_when_at_least_two_selected_signers_are_standard() {
    let s1 = sample_info(1, Assurance::Standard, SignerTileState::Ready, true);
    let s2_unselected = sample_info(2, Assurance::Standard, SignerTileState::Ready, false);
    let s3_strong = sample_info(3, Assurance::Strong, SignerTileState::Ready, true);
    assert!(standard_assurance_warning(&[s1.clone(), s2_unselected.clone(), s3_strong]).is_none());

    let s2_selected = SignerInfo {
        selected: true,
        ..s2_unselected
    };
    let warning = standard_assurance_warning(&[s1, s2_selected]).expect("warning expected");
    assert!(warning.contains("Standard assurance"));
    assert!(warning.contains("Strong"));
}
