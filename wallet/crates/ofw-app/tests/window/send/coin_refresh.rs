use super::*;
use ofw_app::replace_snapshot;

fn coins() -> App {
    let mut app = start(2.);
    open(&mut app, "Coin control");
    app
}

#[test]
fn coin_refresh_follows_the_outpoint_and_action() {
    let mut app = coins();
    let id = node(&app, Role::Button, "Pick 4").id;
    act(&mut app, id, A11yAction::Focus);
    let mut w = fixtures::normal();
    w.coins[0].confirmations += 1;
    let _ = replace_snapshot(&mut app, w.clone());
    assert_eq!(app.focus(), Some(id));
    w.coins.swap(0, 3);
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(id));
    assert_eq!(node(&app, Role::Button, "Pick 1").id, id);
    press(&mut app, Key::Space);
    assert!(present(&app, "Remove 1"));
}

#[test]
fn coin_reader_lasts_only_while_the_inspected_value_applies() {
    let mut app = coins();
    let id = node(&app, Role::Button, "Label 4").id;
    open(&mut app, "Label 4");
    let done = node(&app, Role::Button, "Done").id;
    let mut w = fixtures::normal();
    w.coins[0].confirmations += 1;
    let _ = replace_snapshot(&mut app, w.clone());
    check(&app);
    assert_eq!(node(&app, Role::Button, "Done").id, done);
    open(&mut app, "Done");
    assert_eq!(app.focus(), Some(id));
    open(&mut app, "Label 4");
    w.coins[3].label = Some("Updated".into());
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    assert!(!present(&app, "Done"));
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Label 4").id));
}

#[test]
fn an_outpoint_reader_can_follow_a_reordered_coin_and_changed_label() {
    let mut app = coins();
    let opener = node(&app, Role::Button, "ID 4").id;
    open(&mut app, "ID 4");
    let focus = app.focus();
    let mut w = fixtures::normal();
    w.coins[3].label = Some("Changed".into());
    w.coins.swap(0, 3);
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    assert_eq!(app.focus(), focus);
    open(&mut app, "Done");
    assert_eq!(app.focus(), Some(opener));
    assert_eq!(node(&app, Role::Button, "ID 1").id, opener);
}

#[test]
fn freezing_a_coin_retires_pick_and_moves_focus_to_the_heading() {
    let mut app = coins();
    let pick = node(&app, Role::Button, "Pick 4").id;
    act(&mut app, pick, A11yAction::Focus);
    let mut w = fixtures::normal();
    w.coins[3].frozen = true;
    let _ = replace_snapshot(&mut app, w);
    check(&app);
    assert!(app.a11y_snapshot().node(pick).is_none());
    let heading = node(&app, Role::Heading, "Coin control").id;
    assert_eq!(app.focus(), Some(heading));
    let old = app.perform_a11y(pick, A11yAction::Press, None).0;
    assert_ne!(old, A11yResult::Handled);
    assert!(present(&app, "Unfreeze and pick 4"));
    app.release_destroyed_a11y(&[pick]);
    let _ = replace_snapshot(&mut app, fixtures::normal());
    assert_eq!(node(&app, Role::Button, "Pick 4").id, pick);
}

#[test]
fn an_old_press_never_unfreezes_a_coin() {
    let mut app = coins();
    let old = node(&app, Role::Button, "Unfreeze and pick 3").id;
    let mut w = fixtures::normal();
    w.coins[2].frozen = false;
    let _ = replace_snapshot(&mut app, w);
    app.release_destroyed_a11y(&[old]);
    let _ = replace_snapshot(&mut app, fixtures::normal());
    let now = node(&app, Role::Button, "Unfreeze and pick 3").id;
    assert_ne!(now, old);
    let answer = app.perform_a11y(old, A11yAction::Press, None).0;
    assert_ne!(answer, A11yResult::Handled);
    act(&mut app, now, A11yAction::Focus);
    press(&mut app, Key::Space);
    let picked = node(&app, Role::Button, "Remove 3").id;
    assert_eq!(app.focus(), Some(picked));
}

#[test]
fn txid_case_preserves_the_reader_pick_and_funding() {
    let mut app = coins();
    open(&mut app, "Pick 2");
    let id = node(&app, Role::Button, "Label 2").id;
    open(&mut app, "Label 2");
    let done = node(&app, Role::Button, "Done").id;
    let mut w = fixtures::normal();
    let before = w.coins[1].outpoint.clone();
    w.coins[1].outpoint.make_ascii_uppercase();
    assert_ne!(before, w.coins[1].outpoint);
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(node(&app, Role::Button, "Done").id, done);
    open(&mut app, "Done");
    assert_eq!(app.focus(), Some(id));
    assert!(present(&app, "Remove 2"));
    open(&mut app, "Use coins");
    fill(&mut app, "Address 1", DEST);
    fill(&mut app, "Amount 1 in sats", "5000");
    open(&mut app, "Review");
    assert!(present(&app, "Choose signers"));
}

#[test]
fn manually_chosen_funding_follows_txid_bytes() {
    use ofw_app::send::{Draft, Payee};
    let mut w = fixtures::normal();
    let mut draft = Draft::default();
    draft.payees[0] = Payee::new(DEST, "5000");
    let chosen = w.coins[1].outpoint.to_ascii_uppercase();
    draft.picks = Some([chosen].into());
    let plan = draft.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert_eq!(plan.diagram().inputs[0].outpoint, w.coins[1].outpoint);
}

#[test]
fn different_invalid_ids_do_not_share_a_control() {
    let mut w = fixtures::normal();
    w.coins[1].outpoint = "BAD:0".into();
    let mut app = wallet(w.clone());
    open(&mut app, "Send");
    open(&mut app, "Coin control");
    let id = node(&app, Role::Button, "Label 2").id;
    open(&mut app, "Label 2");
    w.coins[1].outpoint = "bad:0".into();
    let _ = replace_snapshot(&mut app, w);
    assert!(!present(&app, "Done"));
    assert_ne!(node(&app, Role::Button, "Label 2").id, id);
}
