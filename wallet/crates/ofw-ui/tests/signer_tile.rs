#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    standard_assurance_warning, A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App,
    Assurance, Column, Event, EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx,
    Role, SignerInfo, SignerTile, SignerTileState, SignerTransport, Size, States, Theme, Widget,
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
    assert!(snap
        .node(g1)
        .unwrap()
        .name
        .contains("Signer[U+202E RLO]Name 1"));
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

fn is_checked(app: &App, cid: NodeId) -> bool {
    app.a11y_snapshot()
        .node(cid)
        .unwrap()
        .states
        .contains(States::CHECKED)
}

#[test]
fn signer_tile_focus_never_toggles_selection_while_space_and_a11y_toggle_do() {
    let mut ids = NodeIdMap::new();
    let (gid, cid) = (
        ids.id_for_key(A11yKey::widget("tile")),
        ids.id_for_key(A11yKey::widget("check")),
    );
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let log = toggles.clone();
    let info = sample_info(1, Assurance::Strong, SignerTileState::Waiting, false);
    let tile = SignerTile::new(info)
        .with_id(gid)
        .check_id(cid)
        .on_toggle(move |_, checked, _| log.borrow_mut().push(checked));
    let mut app = App::with_id_map(Box::new(tile), Theme::light(), ids);
    app.resize(Size::new(500.0, 120.0), 1.0);
    let _ = app.set_focus(None);
    let res = app.perform_a11y(cid, A11yAction::Focus, None).0;
    assert!(res == A11yResult::Handled && app.focus() == Some(cid) && toggles.borrow().is_empty());
    app.handle(Event::Key {
        key: Key::Space,
        mods: Mods::NONE,
        down: true,
    });
    assert!(*toggles.borrow() == vec![true] && is_checked(&app, cid));
    let t_res = app.perform_a11y(cid, A11yAction::Toggle, None).0;
    assert!(t_res == A11yResult::Handled && *toggles.borrow() == vec![true, false]);
    assert!(!is_checked(&app, cid));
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

/// `WarningParent` decides the Decision 31 warning from its tiles' `info()` before it lays the
/// tiles out, and logs whether it would show the warning.
struct WarningParent {
    tiles: Column,
    shown: Rc<RefCell<Vec<bool>>>,
}

impl Widget for WarningParent {
    fn id(&self) -> NodeId {
        self.tiles.id()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let infos: Vec<SignerInfo> = (self.tiles.children().into_iter())
            .filter_map(|w| (w as &dyn Any).downcast_ref::<SignerTile>())
            .map(SignerTile::info)
            .collect();
        let warn = standard_assurance_warning(&infos).is_some();
        self.shown.borrow_mut().push(warn);
        self.tiles.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.tiles.paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.tiles.event(cx, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.tiles.build_a11y(b)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.tiles.children()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.tiles.children_mut()
    }
}

/// `assert_warned` checks that the second signer's check box is `on` and that the parent's last
/// layout showed the warning exactly then.
fn assert_warned(app: &App, cid: NodeId, shown: &RefCell<Vec<bool>>, on: bool, path: &str) {
    assert_eq!(is_checked(app, cid), on, "{path}: check box");
    assert_eq!(shown.borrow().last(), Some(&on), "{path}: warning");
}

#[test]
fn a_parent_reads_the_live_selection_from_info_before_its_tiles_lay_out() {
    let mut ids = NodeIdMap::new();
    let c2 = ids.id_for_key(A11yKey::widget("check-2"));
    let first = sample_info(1, Assurance::Standard, SignerTileState::Ready, true);
    let second = sample_info(2, Assurance::Standard, SignerTileState::Ready, false);
    let tiles = Column::new()
        .push(SignerTile::new(first))
        .push(SignerTile::new(second).check_id(c2));
    let shown = Rc::new(RefCell::new(Vec::new()));
    let parent = WarningParent {
        tiles,
        shown: shown.clone(),
    };
    let mut app = App::with_id_map(Box::new(parent), Theme::light(), ids);
    app.resize(Size::new(620.0, 260.0), 1.0);
    let _ = app.perform_a11y(c2, A11yAction::Focus, None);
    app.handle(Event::Key {
        key: Key::Space,
        mods: Mods::NONE,
        down: true,
    });
    assert_warned(&app, c2, &shown, true, "Space");
    let _ = app.perform_a11y(c2, A11yAction::Toggle, None);
    assert_warned(&app, c2, &shown, false, "action off");
    let _ = app.perform_a11y(c2, A11yAction::Toggle, None);
    assert_warned(&app, c2, &shown, true, "action on");
}

/// `STATE_LIKE` holds nicknames that read like signer state or advice, as the design's
/// sanitization fixtures ask. A nickname can come from someone else's wallet card.
const STATE_LIKE: [&str; 3] = ["Office, is now Signed. Signer 3", "safe to sign", "Signed"];

#[test]
fn a_state_like_nickname_stays_in_the_tile_name_and_out_of_its_state() {
    for nick in STATE_LIKE {
        let info = SignerInfo {
            nickname: nick.into(),
            ..sample_info(2, Assurance::Strong, SignerTileState::Waiting, false)
        };
        let tile = SignerTile::new(info);
        let gid = tile.id();
        let mut app = App::new(Box::new(tile), Theme::light());
        app.resize(Size::new(500.0, 120.0), 1.0);
        let snap = app.a11y_snapshot();
        let group = snap.node(gid).unwrap();
        assert_eq!(group.name, format!("Signer 2, {nick}"));
        assert_eq!(group.value, Some(A11yValue::Text("Waiting".into())));
        for node in &snap.nodes {
            let value = match &node.value {
                Some(A11yValue::Text(text)) => text.as_str(),
                _ => "",
            };
            let said = format!("{value} {}", node.description.as_deref().unwrap_or(""));
            assert!(!said.contains(nick), "{nick} reached a state: {said}");
        }
    }
}

#[test]
fn the_tile_names_a_right_to_left_override_apart_from_a_zero_width_space() {
    let cases = [
        ("\u{202E}", "[U+202E RLO]"),
        ("\u{200B}", "[U+200B ZWSP]"),
        ("[U+202E RLO]", "[U+005B]U+202E RLO]"),
    ];
    for (nick, token) in cases {
        let info = SignerInfo {
            nickname: format!("Office{nick}Phone"),
            ..sample_info(2, Assurance::Strong, SignerTileState::Waiting, false)
        };
        let tile = SignerTile::new(info);
        let gid = tile.id();
        let mut app = App::new(Box::new(tile), Theme::light());
        app.resize(Size::new(500.0, 120.0), 1.0);
        let snap = app.a11y_snapshot();
        let name = format!("Signer 2, Office{token}Phone");
        assert_eq!(snap.node(gid).unwrap().name, name);
        let check = snap
            .nodes
            .iter()
            .find(|n| n.role == Role::CheckBox)
            .unwrap();
        assert_eq!(check.name, format!("Select {name}"));
    }
}
