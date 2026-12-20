#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yKey, A11yResult, A11yValue, App, BackendStatus, Button, Column, Header,
    NetworkKind, NodeId, NodeIdMap, Politeness, Role, SignerPresence, SignerStatusDot, Size,
    StatusBar, Theme,
};

fn build_header_app(
    network: NetworkKind,
    dev_mode: bool,
    balance: Option<u64>,
) -> (App, NodeId, NodeId, Rc<Cell<usize>>) {
    let mut ids = NodeIdMap::new();
    let hid = ids.id_for_key(A11yKey::widget("hdr"));
    let bid = ids.id_for_key(A11yKey::widget("hdr-btn"));
    let clicks = Rc::new(Cell::new(0_usize));
    let log = clicks.clone();
    let btn = Button::new("Send")
        .with_id(bid)
        .primary()
        .on_press(move |_, _| log.set(log.get() + 1));
    let header = Header::new("Treasury\u{202E}Vault", (2, 3))
        .with_id(hid)
        .network(network, dev_mode)
        .balance_sats(balance)
        .with_action(btn);
    let mut app = App::with_id_map(Box::new(header), Theme::light(), ids);
    app.resize(Size::new(680.0, 96.0), 1.0);
    (app, hid, bid, clicks)
}

#[test]
fn header_publishes_sanitized_heading_network_badge_exact_balance_and_action() {
    let (mut app, hid, bid, clicks) =
        build_header_app(NetworkKind::Signet, false, Some(125_000_000));
    assert!(!app.is_locked());
    let snap = app.a11y_snapshot();
    snap.validate().expect("header validates");
    assert_eq!(snap.node(hid).unwrap().role, Role::Header);
    let heading = snap.nodes.iter().find(|n| n.role == Role::Heading).unwrap();
    assert_eq!(heading.name, "Treasury[U+202E RLO]Vault");
    let badge = Some(A11yValue::Text("Signet network".to_string()));
    assert!(snap.nodes.iter().any(|n| n.value == badge));
    let bal = snap
        .nodes
        .iter()
        .find(|n| n.name == "Wallet balance")
        .unwrap();
    let want = A11yValue::int(125_000_000, "1.25000000 BTC (125,000,000 sats)");
    assert_eq!(bal.value, Some(want));
    let (res, _) = app.perform_a11y(bid, A11yAction::Press, None);
    assert!(res == A11yResult::Handled && clicks.get() == 1);
}

#[test]
fn header_hides_mainnet_badge_without_dev_mode_and_reports_unknown_balance() {
    let (app, _, _, _) = build_header_app(NetworkKind::Mainnet, false, None);
    let snap = app.a11y_snapshot();
    snap.validate().expect("mainnet header validates");
    assert!(!snap
        .nodes
        .iter()
        .any(|n| { matches!(&n.value, Some(A11yValue::Text(t)) if t.contains("network")) }));
    let bal = snap
        .nodes
        .iter()
        .find(|n| n.name == "Wallet balance")
        .expect("balance");
    assert_eq!(bal.value, Some(A11yValue::unknown_int()));

    let (dev_app, _, _, _) = build_header_app(NetworkKind::Mainnet, true, Some(0));
    let dev_snap = dev_app.a11y_snapshot();
    assert!(dev_snap
        .nodes
        .iter()
        .any(|n| { n.value == Some(A11yValue::Text("Mainnet network".to_string())) }));
}

fn sample_status_bar(sid: NodeId) -> StatusBar {
    StatusBar::new(BackendStatus::Connected {
        name: "Electrum".into(),
        block_height: 890_123,
    })
    .with_id(sid)
    .signers(vec![
        SignerStatusDot {
            slot: 1,
            name: "Desk USB".into(),
            presence: SignerPresence::Here,
        },
        SignerStatusDot {
            slot: 2,
            name: "Office\nPhone".into(),
            presence: SignerPresence::Waiting,
        },
        SignerStatusDot {
            slot: 3,
            name: "Vault".into(),
            presence: SignerPresence::Offline,
        },
    ])
    .nostr_waiting(2)
}

#[test]
fn status_bar_publishes_polite_live_region_block_height_signers_and_nostr() {
    let mut ids = NodeIdMap::new();
    let sid = ids.id_for_key(A11yKey::widget("status"));
    let mut app = App::with_id_map(Box::new(sample_status_bar(sid)), Theme::light(), ids);
    app.resize(Size::new(640.0, 48.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("status bar validates");
    let root = snap.node(sid).expect("status root");
    assert!(!app.is_locked() && root.role == Role::StatusBar);
    assert_eq!(root.live.map(|l| l.politeness), Some(Politeness::Polite));
    let backend = snap
        .nodes
        .iter()
        .find(|n| n.name == "Backend status")
        .unwrap();
    let want = A11yValue::int(890_123, "Electrum connected, block 890,123");
    assert_eq!(backend.value, Some(want));
    let groups: Vec<_> = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::Group)
        .collect();
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].value, Some(A11yValue::Text("Here".into())));
    assert_eq!(groups[1].value, Some(A11yValue::Text("Waiting".into())));
    assert_eq!(groups[1].name, "Signer 2, Office[LF]Phone");
    assert_eq!(groups[2].value, Some(A11yValue::Text("Offline".into())));
    let nostr = Some(A11yValue::int(2, "2 waiting on Nostr"));
    assert!(snap.nodes.iter().any(|n| n.value == nostr));
}

#[test]
fn header_and_status_bar_reflow_cleanly_at_200_percent_text_scale() {
    let header = Header::new("Family Reserve", (2, 3))
        .network(NetworkKind::Testnet4, false)
        .balance_sats(Some(50_000_000));
    let status = StatusBar::new(BackendStatus::Failed {
        name: "Bitcoin Core".into(),
        recovery: "Check RPC port 38332.".into(),
    })
    .signers(vec![SignerStatusDot {
        slot: 1,
        name: "Phone".into(),
        presence: SignerPresence::Waiting,
    }])
    .nostr_waiting(1);
    let root = Column::new().push(header).push(status);
    let mut app = App::new(Box::new(root), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(360.0, 240.0), 2.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("200% chrome validates");
    assert!(!app.is_locked());
    let _ = app.render();
    assert!(snap.nodes.iter().any(|n| {
        matches!(&n.value, Some(A11yValue::Text(t)) if t.contains("Check RPC port 38332."))
    }));
}

fn syncing(current_height: u64) -> BackendStatus {
    BackendStatus::Syncing {
        name: "Core".into(),
        current_height,
        target_height: 870_000,
    }
}

fn update_backend(app: &mut App, updates: Vec<BackendStatus>) -> Vec<ofw_ui::AppEffect> {
    app.update_root(|root, _| {
        let bar = (root as &mut dyn std::any::Any)
            .downcast_mut::<StatusBar>()
            .unwrap();
        for update in updates {
            bar.set_backend(update);
        }
    })
}

#[test]
fn sync_progress_names_the_unit_in_the_backend_value() {
    let mut app = App::new(Box::new(StatusBar::new(syncing(812_400))), Theme::light());
    app.resize(Size::new(640.0, 48.0), 1.0);
    let snap = app.a11y_snapshot();
    let backend = snap
        .nodes
        .iter()
        .find(|n| n.name == "Backend status")
        .unwrap();
    assert_eq!(
        backend.value,
        Some(A11yValue::int(
            812_400,
            "Core syncing. Block 812,400 of 870,000"
        ))
    );
}

#[test]
fn sync_progress_speaks_the_latest_block_once_and_drops_stale_progress() {
    use ofw_ui::{A11yEvent, Announcement, AppEffect};

    let mut app = App::new(Box::new(StatusBar::new(syncing(812_398))), Theme::light());
    app.resize(Size::new(640.0, 48.0), 1.0);
    let _ = app.take_a11y_events();
    let effects = update_backend(&mut app, vec![syncing(812_399), syncing(812_400)]);
    let expected = Announcement::polite("Block 812,400 of 870,000");
    let speech = |fx: &AppEffect| matches!(fx, AppEffect::Announce(_));
    assert_eq!(effects.iter().filter(|e| speech(e)).count(), 1);
    assert!(effects.contains(&AppEffect::Announce(expected.clone())));
    assert!(app
        .take_a11y_events()
        .contains(&A11yEvent::Announcement(expected)));
    assert!(!update_backend(&mut app, vec![syncing(812_400)])
        .iter()
        .any(speech));
    let offline = BackendStatus::Offline {
        name: "Core".into(),
    };
    let effects = update_backend(&mut app, vec![syncing(812_401), offline]);
    assert!(!effects.iter().any(speech));
}

#[test]
fn over_cap_balance_is_invalid() {
    let (app, _, _, _) = build_header_app(NetworkKind::Mainnet, false, Some(u64::MAX));
    let snap = app.a11y_snapshot();
    let balance = snap
        .nodes
        .iter()
        .find(|n| n.name == "Wallet balance")
        .unwrap();
    assert_eq!(
        balance.value,
        Some(A11yValue::Int {
            value: None,
            text: "Amount invalid".into()
        })
    );
}

fn assert_quiet(app: &mut App, effects: &[ofw_ui::AppEffect]) {
    assert!(!effects
        .iter()
        .any(|fx| matches!(fx, ofw_ui::AppEffect::Announce(_))));
    assert!(!app
        .take_a11y_events()
        .iter()
        .any(|ev| matches!(ev, ofw_ui::A11yEvent::Announcement(_))));
}

#[test]
fn sync_setup_is_the_initial_baseline_for_the_first_event() {
    use ofw_ui::{Event, Mods, Point};
    let mut bar = StatusBar::new(BackendStatus::Offline {
        name: "Core".into(),
    });
    bar.set_backend(syncing(812_400));
    let mut app = App::new(Box::new(bar), Theme::light());
    app.resize(Size::new(640.0, 48.0), 1.0);
    let before = app.a11y_snapshot().revision;
    let effects = app.handle(Event::MouseMove {
        at: Point::new(1.0, 1.0),
        mods: Mods::NONE,
    });
    assert_quiet(&mut app, &effects);
    assert_eq!(app.a11y_snapshot().revision, before);
}

#[test]
fn sync_behind_a_dialog_stays_quiet_even_after_dismissal() {
    use ofw_ui::Dialog;
    use std::any::Any;
    let mut dlg = Dialog::new(StatusBar::new(syncing(100)), Button::new("OK"));
    let _ = dlg.open_from(None);
    let mut app = App::new(Box::new(dlg), Theme::light());
    let effects = app.update_root(|root, _| {
        let dlg = (root as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        let bar = (dlg.background_mut() as &mut dyn Any)
            .downcast_mut::<StatusBar>()
            .unwrap();
        bar.set_backend(syncing(101));
    });
    assert_quiet(&mut app, &effects);
    let effects = app.update_root(|root, _| {
        let dlg = (root as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        let _ = dlg.close();
    });
    assert_quiet(&mut app, &effects);
}
