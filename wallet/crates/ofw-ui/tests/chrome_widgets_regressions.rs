#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    standard_assurance_warning, A11yAction, A11yKey, A11yResult, A11yValue, App, Assurance,
    BackendStatus, Button, Event, Header, Key, Mods, MouseButton, NetworkKind, NodeId, NodeIdMap,
    Point, RailItem, Role, SideRail, SignerInfo, SignerPresence, SignerStatusDot, SignerTile,
    SignerTileState, SignerTransport, Size, States, StatusBar, Theme,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn info(slot: u16, nick: &str, assurance: Assurance, state: SignerTileState) -> SignerInfo {
    SignerInfo {
        slot,
        nickname: nick.into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: format!("ab0{slot}..ef0{slot}"),
        assurance,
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

fn node_y(app: &App, name: &str) -> f32 {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .bounds
        .y
}

fn find_id(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

fn scroll_down(at: Point, dy: f32) -> Event {
    Event::Scroll { at, dx: 0.0, dy }
}

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn click_point(app: &mut App, at: Point) {
    app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    });
    app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
}

fn stacked_tile_app() -> (App, [NodeId; 3], Rc<Cell<usize>>) {
    let mut ids = NodeIdMap::new();
    let arr = [id(&mut ids, "g"), id(&mut ids, "c"), id(&mut ids, "b")];
    let clicks = Rc::new(Cell::new(0_usize));
    let log = clicks.clone();
    let st = info(
        2,
        &"A".repeat(200),
        Assurance::Standard,
        SignerTileState::ShowQr,
    );
    let tile = SignerTile::new(st)
        .with_id(arr[0])
        .check_id(arr[1])
        .action_button_id(arr[2])
        .on_action(move |_, _| log.set(log.get() + 1));
    let mut app = App::with_id_map(Box::new(tile), Theme::light(), ids);
    app.resize(Size::new(220.0, 260.0), 1.0);
    (app, arr, clicks)
}

#[test]
fn header_wraps_threshold_and_test_badge_inside_narrow_200_percent_viewport() {
    let mut ids = NodeIdMap::new();
    let (hdr_id, act_id) = (id(&mut ids, "hdr"), id(&mut ids, "h-act"));
    let act = Button::new("Send").with_id(act_id);
    let hdr = Header::new("Family Reserve", (2, 3))
        .with_id(hdr_id)
        .network(NetworkKind::Testnet4, false)
        .balance_sats(Some(50_000))
        .with_action(act);
    let mut app = App::with_id_map(Box::new(hdr), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(360.0, 280.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("narrow header validates");
    let hbounds = snap.node(hdr_id).unwrap().bounds;
    assert!(
        hbounds.bottom() <= 280.0 && snap.node(act_id).unwrap().bounds.bottom() <= hbounds.bottom()
    );
    for node in snap.nodes.iter().filter(|n| n.role != Role::Window) {
        assert!(node.bounds.x >= 0.0 && node.bounds.right() <= 360.0);
        assert!(node.bounds.y >= 0.0 && node.bounds.bottom() <= hbounds.bottom());
        if node.id != hdr_id {
            assert_eq!(node.clip, Some(hbounds));
        }
    }
}

#[test]
fn signer_tile_stacked_button_widths_match_and_names_cap_at_160() {
    let (mut app, [gid, cid, bid], clicks) = stacked_tile_app();
    let snap = app.a11y_snapshot();
    let btn = snap.node(bid).unwrap();
    assert!(btn.bounds.right() <= 220.0 && btn.name.chars().count() <= 160);
    assert!(snap.node(gid).unwrap().name.chars().count() <= 160);
    assert!(snap.node(cid).unwrap().name.chars().count() <= 160);
    click_point(
        &mut app,
        Point::new(btn.bounds.right() - 4.0, btn.bounds.y + btn.bounds.h * 0.5),
    );
    assert_eq!(clicks.get(), 1);
    assert_eq!(
        app.perform_a11y(cid, A11yAction::Press, None).0,
        A11yResult::Handled
    );
}

fn canvas_has_ink(app: &mut App) -> bool {
    let canvas = app.render();
    canvas.width() > 0
        && canvas
            .pixels()
            .chunks_exact(4)
            .any(|p| p != &canvas.pixels()[..4])
}

#[test]
fn signer_tile_error_recovery_and_decision_31_slot_dedup_hold() {
    let state = SignerTileState::Error {
        recovery: "Reconnect USB cable and retry.".into(),
    };
    let tile = SignerTile::new(info(1, "USB", Assurance::Standard, state));
    let mut err_app = App::new(Box::new(tile), Theme::light().with_text_scale(2.0));
    err_app.resize(Size::new(220.0, 300.0), 1.0);
    assert!(canvas_has_ink(&mut err_app));
    let snap = err_app.a11y_snapshot();
    snap.validate().expect("error tile validates");
    let group = snap.nodes.iter().find(|n| n.role == Role::Group).unwrap();
    let status = snap
        .nodes
        .iter()
        .find(|n| matches!(&n.value, Some(A11yValue::Text(s)) if s.contains("Error")))
        .unwrap();
    assert!(group
        .description
        .as_deref()
        .is_some_and(|d| d.contains("Reconnect")));
    assert!(status.bounds.h > 60.0 && status.bounds.bottom() <= group.bounds.bottom());
    let s1 = info(1, "Phone", Assurance::Standard, SignerTileState::Ready);
    let s2 = info(2, "Tablet", Assurance::Standard, SignerTileState::Ready);
    assert!(standard_assurance_warning(&[s1.clone(), s1.clone()]).is_none());
    assert!(standard_assurance_warning(&[s1, s2]).is_some());
}

#[test]
fn side_rail_boundary_key_scrolls_active_back_and_rejects_disabled_current() {
    let mut ids = NodeIdMap::new();
    let rid = id(&mut ids, "rail");
    let items: Vec<RailItem> = (0..8)
        .map(|i| RailItem::new(format!("Item {i}")).enabled(i > 0))
        .collect();
    let mut app = App::with_id_map(
        Box::new(SideRail::new(items).with_id(rid).current(0)),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(180.0, 100.0), 1.0);
    let i0 = find_id(&app, "Item 0");
    assert!(!app
        .a11y_snapshot()
        .node(i0)
        .unwrap()
        .states
        .contains(States::CURRENT));
    let _ = app.set_focus(Some(rid));
    app.handle(scroll_down(Point::new(40.0, 40.0), 400.0));
    assert!(node_y(&app, "Item 1") < 0.0);
    app.handle(key_down(Key::Up));
    assert!(node_y(&app, "Item 1") >= 0.0);
}

#[test]
fn status_bar_avoids_i64_contradiction_caps_names_and_clips_a11y() {
    let mut ids = NodeIdMap::new();
    let backend = BackendStatus::Connected {
        name: "Core".into(),
        block_height: u64::MAX,
    };
    let bar = StatusBar::new(backend)
        .with_id(id(&mut ids, "sb"))
        .signers(vec![dot(1, &"N".repeat(200)), dot(2, "Vault")])
        .nostr_waiting(usize::MAX);
    let mut app = App::with_id_map(Box::new(bar), Theme::light(), ids);
    app.resize(Size::new(300.0, 30.0), 1.0);
    let snap = app.a11y_snapshot();
    let be = snap.node(find_id(&app, "Backend status")).unwrap();
    let ns = snap.node(find_id(&app, "Nostr requests")).unwrap();
    let s1 = snap
        .nodes
        .iter()
        .find(|n| n.name.starts_with("Signer 1,"))
        .unwrap();
    assert!(matches!(be.value, Some(A11yValue::Text(_))) && be.clip.is_some());
    assert!(matches!(ns.value, Some(A11yValue::Text(_))) && s1.name.chars().count() <= 160);
}

fn backend_bounds(app: &App) -> ofw_ui::Rect {
    app.a11y_snapshot()
        .node(find_id(app, "Backend status"))
        .unwrap()
        .bounds
}

#[test]
fn status_bar_keeps_slot_ids_after_removal_and_wraps_failed_recovery() {
    let mut ids = NodeIdMap::new();
    let offline = BackendStatus::Offline {
        name: "Core".into(),
    };
    let bar = StatusBar::new(offline)
        .with_id(id(&mut ids, "sb2"))
        .signers(vec![dot(1, "Desk"), dot(2, "Vault")]);
    let mut app = App::with_id_map(Box::new(bar), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(300.0, 180.0), 1.0);
    let (s2_before, initial_h) = (find_id(&app, "Signer 2, Vault"), backend_bounds(&app).h);
    let _ = app.update_root(|r, _| {
        let sb = (r as &mut dyn Any).downcast_mut::<StatusBar>().unwrap();
        sb.set_signers(vec![dot(2, "Vault")]);
        sb.set_backend(BackendStatus::Failed {
            name: "Core".into(),
            recovery: "Check RPC port and restart node.".into(),
        });
    });
    let be = backend_bounds(&app);
    assert_eq!(s2_before, find_id(&app, "Signer 2, Vault"));
    assert!(be.h > initial_h && be.bottom() <= 180.0);
    let _ = app.render();
}
