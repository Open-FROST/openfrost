use super::*;

#[test]
fn payment_removes_the_live_code_and_clipboard_action_even_after_refresh() {
    let w = fixtures::empty();
    let mut app = receive(w.clone());
    enter(&mut app, LABEL);
    open(&mut app, "Create request");
    let stale = node(&app, Role::Button, COPY).id;
    retire_and_announce(&mut app);
    let (_, effects) = app.perform_a11y(stale, A11yAction::Press, None);
    assert!(!effects.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
    let _ = ofw_app::confirm_payment(&mut app, 0);
    assert!(text(&app, "Payment received"));
    absent(&app);
    open(&mut app, "New request");
    absent(&app);
    assert_next_after_refresh(app, w);
}

fn retire_and_announce(app: &mut App) {
    let effects = ofw_app::mark_paid(app, 0);
    assert!(effects
        .iter()
        .any(|e| matches!(e,AppEffect::Announce(a) if a.text=="Payment detected")));
    absent(app);
    assert!(text(app, "Payment detected"));
    assert!(app.take_a11y_events().iter().any(|e| matches!(
        e,ofw_ui::A11yEvent::Announcement(a) if a.text == "Payment detected"
    )));
}

fn assert_next_after_refresh(mut app: App, w: WalletSnapshot) {
    let _ = ofw_app::replace_snapshot(&mut app, w.clone());
    open(&mut app, "Receive");
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Row && n.name == "Row 1"));
    enter(&mut app, LABEL);
    open(&mut app, "Create request");
    let mut book = w.issuance;
    book.open(LABEL).unwrap();
    image(&app, book.open(LABEL).unwrap().address);
}

#[test]
fn refresh_preserves_unpaid_indexes_and_retirement_wins_in_either_direction() {
    let mut w = fixtures::normal();
    let index = w.issuance.highest_issued(Chain::Receive).unwrap();
    let mut app = receive(w.clone());
    enter(&mut app, LABEL);
    open(&mut app, "Create request");
    let pending = node(&app, Role::Text, "Receiving address").value;
    let stale = w.clone();
    w.issuance.mark_paid(index);
    let _ = ofw_app::replace_snapshot(&mut app, w);
    let _ = ofw_app::replace_snapshot(&mut app, stale);
    open(&mut app, "Receive");
    assert!(!text(&app, "Project deposit"));
    let row = node(&app, Role::Row, "Row 1");
    act(&mut app, row.id, A11yAction::Press);
    assert_eq!(pending, node(&app, Role::Text, "Receiving address").value);
}

#[test]
fn incoming_payment_invalidates_old_open_rows_without_discarding_typed_label() {
    let w = fixtures::normal();
    let index = w.issuance.highest_issued(Chain::Receive).unwrap();
    let mut app = receive(w);
    let row = node(&app, Role::Row, "Row 1").id;
    enter(&mut app, "A draft");
    let _ = ofw_app::mark_paid(&mut app, index);
    assert_ne!(
        app.perform_a11y(row, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert!(text(&app, "A draft"));
    absent(&app);
}

#[test]
fn the_selected_request_button_and_all_payment_actions_fit_below_a_tall_header() {
    let w = fixtures::hostile();
    let address = w.issuance.open_requests().nth(1).unwrap().address;
    let mut app = receive(w);
    app.resize(MIN_SIZE, 2.0);
    let row = node(&app, Role::Row, "Row 2");
    act(&mut app, row.id, A11yAction::Select);
    open(&mut app, "Reopen request");
    scan(&mut app, address, 2.0);
    for name in [COPY, GROUPS, "New request"] {
        let bounds = node(&app, Role::Button, name).bounds;
        let status = app
            .a11y_snapshot()
            .nodes
            .into_iter()
            .find(|n| n.role == Role::StatusBar)
            .unwrap();
        assert!(
            bounds.h >= 30.0 && bounds.y + bounds.h < status.bounds.y,
            "{bounds:?}"
        );
    }
}

#[test]
fn exhaustion_fails_visibly_without_a_code() {
    let mut w = fixtures::empty();
    while w.issuance.open(LABEL).is_ok() {}
    let mut app = receive(w);
    enter(&mut app, LABEL);
    open(&mut app, "Create request");
    absent(&app);
    assert!(text(&app, "No fresh demo addresses remain."));
}

#[test]
fn divergent_refresh_permanently_blocks_both_payment_requests() {
    let mut snapshot = fixtures::empty();
    let mut app = receive(snapshot.clone());
    enter(&mut app, "Alice");
    open(&mut app, "Create request");
    snapshot.issuance.open("Bob").unwrap();
    for _ in 0..2 {
        let _ = ofw_app::replace_snapshot(&mut app, snapshot.clone());
        open(&mut app, "Receive");
        assert!(!text(&app, "Request 1"));
        assert!(!app
            .a11y_snapshot()
            .nodes
            .iter()
            .any(|n| n.role == Role::Row && n.name == "Row 1"));
        absent(&app);
    }
    enter(&mut app, "next");
    open(&mut app, "Create request");
    assert!(text(&app, "Request 2"));
}
