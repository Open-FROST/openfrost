use super::*;

#[test]
fn new_endpoint_arriving_on_another_page_is_used_on_entry() {
    let mut app = section(fixtures::normal(), "Display");
    let mut w = fixtures::normal();
    w.settings.backend = fixtures::hostile().settings.backend;
    let _ = replace_snapshot(&mut app, w);
    click(&mut app, "All settings");
    click(&mut app, "Backend");
    assert!(text(&app, "electrum.example"));
    assert!(text(&app, "TLS on"));
}
#[test]
fn changing_server_during_import_does_not_drop_the_paste() {
    let mut app = section(fixtures::normal(), "Wallet");
    click(&mut app, "Import labels");
    let id = set(&mut app, PASTE, "demo");
    let mut w = fixtures::normal();
    w.settings.backend = fixtures::hostile().settings.backend;
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(id));
    assert!(text(&app, "demo"));
    click(&mut app, "Back to wallet");
    click(&mut app, "All settings");
    click(&mut app, "Backend");
    assert!(text(&app, "electrum.example"));
}
#[test]
fn presence_does_not_dismiss_the_card_but_a_new_signer_does() {
    let mut app = section(fixtures::normal(), "Wallet");
    click(&mut app, "Export wallet card");
    click(&mut app, "Show text");
    let id = button(&app, "Done");
    act(&mut app, id, A11yAction::Focus);
    let mut w = fixtures::normal();
    w.signers[0].state = ofw_app::SignerState::Offline;
    let _ = replace_snapshot(&mut app, w.clone());
    assert_eq!(app.focus(), Some(id));
    w.signers[0].name = "Other".into();
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(button(&app, "Export wallet card")));
    assert!(!app.a11y_snapshot().to_json().contains("tpub"));
}

fn visible(n: &A11yNode) {
    let b = n.bounds;
    assert!(
        !b.is_empty()
            && b.x >= 0.
            && b.y >= 0.
            && b.right() <= MIN_SIZE.w
            && b.bottom() <= MIN_SIZE.h,
        "{n:?}"
    );
    if let Some(c) = n.clip {
        assert!(
            c.x <= b.x && c.y <= b.y && c.right() >= b.right() && c.bottom() >= b.bottom(),
            "{b:?} {c:?}"
        );
    }
}

#[test]
fn check_success_is_visible_with_the_button_at_double_text() {
    let mut app = section(fixtures::normal(), "Backend");
    let id = button(&app, "Check settings");
    act(&mut app, id, A11yAction::Focus);
    press(&mut app, Key::Enter);
    let snap = app.a11y_snapshot();
    visible(snap.node(id).unwrap());
    visible(
        snap.nodes
            .iter()
            .find(|n| matches!(&n.value,Some(A11yValue::Text(s)) if s=="Host and port look valid."))
            .unwrap(),
    );
}
#[test]
fn invalid_field_keeps_a_visible_hint_while_editing() {
    let mut app = section(fixtures::normal(), "Backend");
    for value in ["0", "xx"] {
        set(&mut app, "Port", value);
        click(&mut app, "Check settings");
        let field = node(&app, Role::TextField, "Port");
        visible(&field);
        visible(
            app.a11y_snapshot()
                .node(field.relations.described_by[0])
                .unwrap(),
        );
    }
}
#[test]
fn replaced_factor_retires_old_slot_action_but_keeps_focus() {
    let mut app = section(fixtures::normal(), "Unlock");
    let id = button(&app, "Remove 1");
    act(&mut app, id, A11yAction::Focus);
    let mut w = fixtures::normal();
    w.settings
        .slots
        .insert(1, vec![ofw_app::Factor::SecurityKey]);
    let _ = replace_snapshot(&mut app, w);
    assert_eq!(app.focus(), Some(button(&app, "Remove 1")));
    assert_ne!(
        app.perform_a11y(id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
}

#[test]
fn over_cap_paste_and_composition_cannot_preview_a_prefix() {
    let mut app = section(fixtures::normal(), "Wallet");
    click(&mut app, "Import labels");
    let id = node(&app, Role::TextField, PASTE).id;
    app.handle(Event::Paste("x".repeat(20_000)));
    click(&mut app, "Preview import");
    assert_eq!(app.focus(), Some(id));
    assert!(text(&app, "Paste a smaller batch."));
    set(&mut app, PASTE, "x");
    app.handle(Event::ImePreedit {
        text: "y".into(),
        caret: 1,
    });
    click(&mut app, "Preview import");
    assert_eq!(app.focus(), Some(id));
    assert!(node(&app, Role::TextField, PASTE)
        .states
        .contains(States::INVALID));
    assert!(text(&app, "Finish editing first."));
}

#[test]
fn hostile_wallet_name_has_a_bounded_preview_and_paged_escape_reader() {
    let mut app = section(fixtures::hostile(), "Wallet");
    let snap = app.a11y_snapshot();
    const NAME_BUDGET: usize = 160;
    for n in snap.nodes {
        assert!(!n.name.contains('\u{202e}'));
        assert!(n.name.chars().count() <= NAME_BUDGET);
    }
    click(&mut app, "Read name");
    assert!(!read(&app).contains('\u{202e}'));
    click(&mut app, "Code points");
    assert!(app.a11y_snapshot().to_json().contains("U+202E"));
    click(&mut app, "Done");
}

#[test]
fn absent_name_and_empty_label_store_are_distinct() {
    let mut w = fixtures::empty();
    w.name.clear();
    let mut app = section(w, "Wallet");
    click(&mut app, "Read name");
    assert_eq!(read(&app), "");
    click(&mut app, "Done");
    click(&mut app, "Export labels");
    assert_eq!(read(&app), "No labels.");
}
#[test]
fn invalid_card_is_refused_without_revealing_other_data() {
    let mut app = section(fixtures::hostile(), "Wallet");
    click(&mut app, "Export wallet card");
    click(&mut app, "Show text");
    assert_eq!(read(&app), "Cannot export this demo wallet.");
    assert!(!app.a11y_snapshot().to_json().contains("tpub"));
}
#[test]
fn authorization_goes_away_when_the_network_changes() {
    let mut app = section(fixtures::normal(), "Wallet");
    click(&mut app, "Export descriptor");
    let id = button(&app, "Show text");
    let mut w = fixtures::normal();
    w.network = ofw_app::NetworkKind::Mainnet;
    let _ = replace_snapshot(&mut app, w);
    assert_ne!(
        app.perform_a11y(id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(app.focus(), Some(button(&app, "Export descriptor")));
    click(&mut app, "Export descriptor");
    click(&mut app, "Show text");
    assert_eq!(read(&app), "Cannot export this demo wallet.");
}

#[test]
fn all_five_destinations_fit_together_at_double_text() {
    let mut app = section(fixtures::normal(), "Display");
    click(&mut app, "All settings");
    for name in ["Backend", "Wallet", "Unlock", "Display", "About"] {
        let dest = node(&app, Role::Button, name);
        visible(&dest);
        assert!(dest.description.is_some());
    }
}

#[test]
fn device_identity_controls_card_text_and_refresh() {
    for show in [false, true] {
        let mut app = section(fixtures::normal(), "Wallet");
        click(&mut app, "Export wallet card");
        if show {
            click(&mut app, "Show text");
        }
        let mut w = fixtures::normal();
        w.signers[0].device_id = 100;
        let _ = replace_snapshot(&mut app, w.clone());
        assert!(!app
            .a11y_snapshot()
            .nodes
            .iter()
            .any(|n| matches!(n.role, Role::Dialog | Role::AlertDialog)));
        w.signers[0].slot = 8;
        let _ = replace_snapshot(&mut app, w);
        click(&mut app, "Export wallet card");
        click(&mut app, "Show text");
        assert!(read(&app).contains("demo-100"));
    }
}
#[test]
fn invalid_rosters_cannot_sign_or_export() {
    for duplicate in [true, false] {
        let mut w = fixtures::normal();
        if duplicate {
            w.signers[1].device_id = w.signers[0].device_id;
        } else {
            w.signers[1].slot = 0;
        }
        let mut app = section(w, "Wallet");
        click(&mut app, "Export wallet card");
        click(&mut app, "Show text");
        assert_eq!(read(&app), "Cannot export this demo wallet.");
        click(&mut app, "Done");
        for step in ["Send", "Fill example", "Review"] {
            click(&mut app, step);
        }
        set(&mut app, "Transaction label", "Lunch");
        click(&mut app, "Choose signers");
        assert!(text(&app, "Check the wallet signer threshold."));
        assert!(!app
            .a11y_snapshot()
            .nodes
            .iter()
            .any(|n| n.role == Role::CheckBox));
    }
}

#[test]
fn a_single_incompatible_label_leaves_a_recoverable_export() {
    let mut w = fixtures::normal();
    w.issuance.open("SkippedRent\u{202e}").unwrap();
    w.issuance.open("Garden").unwrap();
    let mut app = section(w, "Wallet");
    click(&mut app, "Export labels");
    assert!(app.a11y_snapshot().to_json().contains("1 label skipped"));
    click(&mut app, "Skipped labels");
    assert!(read(&app).contains("Receive 7"));
    click(&mut app, "Done");
    click(&mut app, "Export labels");
    click(&mut app, "Show valid labels");
    let mut result = read(&app);
    while !node(&app, Role::Button, "Next")
        .states
        .contains(ofw_ui::States::DISABLED)
    {
        click(&mut app, "Next");
        result.push_str(&read(&app));
    }
    assert!(result.contains("Garden") && result.contains("Project deposit"));
    assert!(!result.contains("SkippedRent"));
}

#[test]
fn header_and_status_stay_connected_after_retaining_a_card() {
    let mut app = section(fixtures::normal(), "Wallet");
    click(&mut app, "Export wallet card");
    click(&mut app, "Show text");
    let mut w = fixtures::normal();
    w.signers[0].state = ofw_app::SignerState::Offline;
    let _ = replace_snapshot(&mut app, w);
    click(&mut app, "Done");
    open(&mut app, "Name");
    node(&app, Role::Dialog, "Wallet name");
    open(&mut app, "Done");
    let status = node(&app, Role::StatusBar, "Wallet status").id;
    act(&mut app, status, A11yAction::Press);
    node(&app, Role::Dialog, "Wallet status");
}
