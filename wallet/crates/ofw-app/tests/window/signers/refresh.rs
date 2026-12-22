use super::*;
use ofw_app::{replace_snapshot, SignerState};
use ofw_ui::{MouseButton, Point};

fn assert_origin(app: &App, slot: u16, button: NodeId) {
    check(app);
    assert!(node(app, Role::Button, "Signers")
        .states
        .contains(States::CURRENT));
    assert_eq!(details(app, slot), button);
    assert_eq!(app.focus(), Some(button));
    let b = tile(app, slot).bounds;
    let area = node(app, Role::Main, "Signers").bounds;
    assert!(
        b.y >= area.y - 0.01 && b.bottom() <= area.bottom() + 0.01,
        "{b:?} {area:?}"
    );
}

#[test]
fn focus_and_dot_follow_the_slot_across_insertion_removal_rename_and_state_change() {
    let mut w = fixtures::normal();
    w.signers[0].slot = 41;
    let mut app = view(w.clone(), 2.);
    let id = details(&app, 41);
    let group = tile(&app, 41).id;
    let dot = other_group(&app, group);
    act(&mut app, id, A11yAction::Focus);
    w.signers[0].name = "Kitchen".into();
    w.signers[0].state = SignerState::Offline;
    w.signers[1].slot = 55;
    w.signers.reverse();
    let _ = replace_snapshot(&mut app, w);
    assert_origin(&app, 41, id);
    assert_eq!(tile(&app, 41).id, group);
    assert_eq!(tile(&app, 41).name, "Signer 41, Kitchen");
    assert_eq!(lines(&app, 41)[2], "Plug in");
    let snap = app.a11y_snapshot();
    assert_eq!(snap.node(dot).unwrap().name, "Signer 41, Kitchen");
    assert_eq!(
        snap.node(dot).unwrap().value,
        Some(A11yValue::Text("Offline".into()))
    );
    press(&mut app, Key::Enter);
    node(&app, Role::Dialog, "Signer 41 details");
    assert!(text(&app, "Kitchen"));
}

#[test]
fn status_focus_and_the_return_stop_survive_a_refresh() {
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 2.);
    let button = details(&app, 3);
    act(&mut app, button, A11yAction::Focus);
    press(&mut app, Key::F6);
    let status = node(&app, Role::StatusBar, "Wallet status").id;
    w.signers.remove(0);
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(status));
    app.handle(Event::Key {
        key: Key::F6,
        mods: Mods {
            shift: true,
            ..Mods::NONE
        },
        down: true,
    });
    assert_origin(&app, 3, button);
}

#[test]
fn unchanged_details_keep_the_control_and_page_across_refresh() {
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 2.);
    let button = details(&app, 3);
    act(&mut app, button, A11yAction::Press);
    open(&mut app, "Next");
    let inspect = node(&app, Role::Button, "Inspect phone check").id;
    act(&mut app, inspect, A11yAction::Focus);
    w.signers.remove(0);
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(inspect));
    press(&mut app, Key::Enter);
    node(&app, Role::Dialog, "Signer 3 phone check");
    press(&mut app, Key::Escape);
    assert_origin(&app, 3, button);
}

#[test]
fn changed_facts_close_the_old_dialog_and_return_to_the_same_slot() {
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 2.);
    let button = details(&app, 3);
    act(&mut app, button, A11yAction::Press);
    open(&mut app, "Next");
    let old = node(&app, Role::Button, "Previous").id;
    w.signers[2].backup = ofw_app::BackupStatus::Confirmed;
    let _ = replace_snapshot(&mut app, w);
    assert_origin(&app, 3, button);
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Dialog));
    assert_ne!(
        app.perform_a11y(old, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert!(!text(&app, "Backup not confirmed"));
}

#[test]
fn removed_slot_never_retargets_a_stale_button() {
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 1.);
    let id = details(&app, 2);
    act(&mut app, id, A11yAction::Press);
    w.signers[1].slot = 4;
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Add signer").id));
    assert_ne!(
        app.perform_a11y(id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Dialog));
}

#[test]
fn release_after_a_refresh_cannot_open_a_different_record() {
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 1.);
    let id = details(&app, 2);
    let bounds = app.a11y_snapshot().node(id).unwrap().bounds;
    let at = Point::new(bounds.x + bounds.w / 2., bounds.y + bounds.h / 2.);
    let button = MouseButton::Left;
    app.handle(Event::MouseDown {
        button,
        at,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert_eq!(app.focus(), Some(id));
    w.signers.remove(0);
    let _ = replace_snapshot(&mut app, w);
    app.handle(Event::MouseUp {
        button,
        at,
        mods: Mods::NONE,
    });
    assert_origin(&app, 2, id);
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Dialog));
}

#[test]
fn navigating_away_and_back_does_not_break_f6_resume() {
    let mut app = view(fixtures::normal(), 2.);
    open(&mut app, "Receive");
    open(&mut app, "Signers");
    let id = details(&app, 3);
    act(&mut app, id, A11yAction::Focus);
    for _ in 0..4 {
        press(&mut app, Key::F6);
    }
    assert_origin(&app, 3, id);
}

#[test]
fn duplicate_slots_keep_only_the_first_card() {
    let mut w = fixtures::normal();
    w.signers[1].slot = 1;
    let app = view(w, 1.);
    assert_eq!(tile(&app, 1).name, "Signer 1, Desk");
    assert_eq!(
        app.a11y_snapshot()
            .nodes
            .iter()
            .filter(|n| n.name == "Details")
            .count(),
        2
    );
    assert!(!app.a11y_snapshot().to_json().contains("Vault"));
}

fn other_group(app: &App, group: NodeId) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.name == "Signer 41, Desk" && n.id != group)
        .unwrap()
        .id
}

#[test]
fn a_new_presence_keeps_focus_on_unchanged_check_details() {
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 2.);
    let id = details(&app, 2);
    act(&mut app, id, A11yAction::Press);
    open(&mut app, "Next");
    let health = node(&app, Role::Button, "Inspect last health check").id;
    act(&mut app, health, A11yAction::Focus);
    w.signers[1].state = SignerState::Ready;
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(health));
    press(&mut app, Key::Enter);
    assert!(text(&app, "8 Dec 2026"));
    press(&mut app, Key::Escape);
    assert_origin(&app, 2, id);
    assert_eq!(lines(&app, 2)[2], "Ready");
}

#[test]
fn a_status_inspector_keeps_the_slot_even_when_the_picker_index_changes() {
    let mut w = fixtures::normal();
    w.signers[2].name = format!("{}[phone]", "Z".repeat(1000));
    let mut app = view(w.clone(), 2.);
    let status = node(&app, Role::StatusBar, "Wallet status").id;
    act(&mut app, status, A11yAction::Press);
    open(&mut app, "Signer 3");
    open(&mut app, "Next");
    let previous = node(&app, Role::Button, "Previous").id;
    act(&mut app, previous, A11yAction::Focus);
    w.signers.remove(0);
    let _ = replace_snapshot(&mut app, w.clone());
    assert_eq!(app.focus(), Some(previous));
    assert!(text(&app, "[U+005B]phone]"));
    press(&mut app, Key::Enter);
    assert!(text(&app, &"Z".repeat(1000)));
    w.signers[1].name = "Changed".into();
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(status));
    assert_ne!(
        app.perform_a11y(previous, A11yAction::Press, None).0,
        A11yResult::Handled
    );
}

#[test]
fn backup_regression_follows_identity_across_pages_absence_and_slot_changes() {
    for name in ["Transactions", "Send", "Settings", "Signers"] {
        let mut w = fixtures::normal();
        let mut app = view(w.clone(), 2.);
        open(&mut app, name);
        let _ = replace_snapshot(&mut app, fixtures::empty());
        w.signers[0].backup = ofw_app::BackupStatus::Unconfirmed;
        w.signers[0].slot = 9;
        w.signers[0].name = "Renamed".into();
        let _ = replace_snapshot(&mut app, w);
        open(&mut app, "Signers");
        assert_backup(&mut app, 9, "Possible backup rollback");
    }
}
fn assert_backup(app: &mut App, slot: u16, status: &str) {
    assert!(
        lines(app, slot).contains(&status.to_string()),
        "{:?}",
        lines(app, slot)
    );
    let id = details(app, slot);
    act(app, id, A11yAction::Press);
    open(app, "Next");
    assert!(text(app, status));
    open(app, "Done");
}
#[test]
fn confirmed_backup_shows_on_the_card_and_checks() {
    let mut app = view(fixtures::normal(), 2.);
    assert_backup(&mut app, 1, "Backup confirmed");
}

#[test]
fn no_report_keeps_prior_evidence_without_implicating_a_replacement() {
    use ofw_app::BackupStatus::*;
    let mut w = fixtures::normal();
    let mut app = view(w.clone(), 2.);
    w.signers[0].backup = NoReport;
    let _ = replace_snapshot(&mut app, w.clone());
    assert_backup(&mut app, 1, "No backup report");
    w.signers[0].backup = Unconfirmed;
    let _ = replace_snapshot(&mut app, w.clone());
    assert_backup(&mut app, 1, "Possible backup rollback");
    w.signers[0].device_id = 100;
    let _ = replace_snapshot(&mut app, w);
    assert_backup(&mut app, 1, "Backup not confirmed");
}
