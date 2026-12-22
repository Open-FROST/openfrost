use super::*;
use ofw_app::{replace_snapshot, MIN_SIZE};
use ofw_ui::{AppEffect, Theme};

const WARNING: &str = "Anyone with this file can see every address and payment of this wallet.";
const PASTE: &str = "BIP-329 text";
const OFFLINE: &str = "The demo doesn't connect.";
fn section(w: WalletSnapshot, name: &str) -> App {
    let mut app = wallet(w);
    app.resize(MIN_SIZE, 1.);
    app.set_theme(Theme::light().with_text_scale(2.));
    open(&mut app, "Settings");
    open(&mut app, name);
    check(&app);
    app
}

fn button(app: &App, name: &str) -> NodeId {
    node(app, Role::Button, name).id
}
fn set(app: &mut App, name: &str, value: &str) -> NodeId {
    let id = node(app, Role::TextField, name).id;
    act(app, id, A11yAction::Focus);
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetText, Some(A11yValue::Text(value.into())))
            .0,
        A11yResult::Handled
    );
    check(app);
    id
}

fn click(app: &mut App, name: &str) {
    let (result, effects) = app.perform_a11y(button(app, name), A11yAction::Press, None);
    assert_eq!(result, A11yResult::Handled);
    assert!(!effects.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
    check(app);
}

fn read(app: &App) -> String {
    let n = node(app, Role::Text, "Sanitized text");
    assert!(!n.actions.set_text);
    let Some(A11yValue::Text(value)) = n.value else {
        panic!("no text")
    };
    value.into_string()
}

#[test]
fn backend_and_local_validation() {
    let mut app = section(fixtures::normal(), "Backend");
    for value in [OFFLINE, "Bitcoin Core", "127.0.0.1", "38332", "Cookie"] {
        assert!(text(&app, value), "{value}");
    }
    for (name, bad, good) in [("Host", "url/", "::1"), ("Port", "65536", "1")] {
        let id = set(&mut app, name, bad);
        let (_, effects) =
            app.perform_a11y(button(&app, "Check settings"), A11yAction::Press, None);
        let n = node(&app, Role::TextField, name);
        assert_eq!(app.focus(), Some(id));
        assert!(n.states.contains(States::INVALID));
        assert_eq!(n.relations.described_by.len(), 1);
        assert!(effects.iter().any(|e| matches!(e, AppEffect::Announce(_))));
        assert_eq!(set(&mut app, name, good), id);
        assert!(!node(&app, Role::TextField, name)
            .states
            .contains(States::INVALID));
    }
    click(&mut app, "Check settings");
    assert!(text(&app, "Host and port look valid."));
}
#[test]
fn backend_options() {
    let mut app = section(fixtures::normal(), "Backend");
    click(&mut app, "Use RPC user");
    assert!(text(&app, "RPC user"));
    click(&mut app, "Use cookie");
    click(&mut app, "Use Electrum");
    assert!(text(&app, "TLS on"));
    click(&mut app, "Turn TLS off");
    assert!(text(&app, "TLS off"));
    click(&mut app, "Turn TLS on");
    click(&mut app, "Use Bitcoin Core");
    assert!(text(&app, OFFLINE));
}

#[test]
fn saved_pin_is_bound_to_its_original_endpoint() {
    let mut w = fixtures::normal();
    w.settings.backend = fixtures::hostile().settings.backend;
    let mut app = section(w, "Backend");
    assert!(text(&app, "electrum.example"));
    set(&mut app, "Host", "elsewhere.example");
    click(&mut app, "Saved pin");
    let pin = read(&app);
    assert!(pin.contains("electrum.example:50002"));
    assert!(!pin.contains("elsewhere"));
    assert!(pin.contains("14 Nov 2026"));
    assert!(pin.contains("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"));
    click(&mut app, "Done");
}

#[test]
fn each_public_export_requires_its_own_confirmation() {
    let mut app = section(fixtures::normal(), "Wallet");
    for (name, title) in [
        ("Export wallet card", "Wallet card"),
        ("Export descriptor", "Descriptor"),
    ] {
        let id = button(&app, name);
        click(&mut app, name);
        assert_eq!(app.focus(), Some(button(&app, "Cancel")));
        let dialog = node(&app, Role::AlertDialog, title);
        assert_eq!(dialog.relations.described_by.len(), 1);
        assert!(text(&app, WARNING));
        assert!(!app.a11y_snapshot().to_json().contains("tpub"));
        let stale = button(&app, "Show text");
        press(&mut app, Key::Escape);
        assert_eq!(app.focus(), Some(id));
        click(&mut app, name);
        assert_ne!(
            app.perform_a11y(stale, A11yAction::Press, None).0,
            A11yResult::Handled
        );
        click(&mut app, "Show text");
        assert!(read(&app).contains("tr(tpub"));
        click(&mut app, "Done");
        assert_eq!(app.focus(), Some(id));
    }
}

#[test]
fn inspect_wallet_name_and_export_labels_without_a_file() {
    let mut app = section(fixtures::normal(), "Wallet");
    for value in ["North Shore", "2 of 3", "Signet", "270,000"] {
        assert!(text(&app, value), "{value}");
    }
    click(&mut app, "Read name");
    assert_eq!(read(&app), "North Shore");
    click(&mut app, "Done");
    click(&mut app, "Export labels");
    assert!(read(&app).contains("Opening transfer"));
    click(&mut app, "Next");
    click(&mut app, "Previous");
    click(&mut app, "Code points");
    click(&mut app, "Sanitized text");
    click(&mut app, "Done");
}

#[test]
fn paste_is_a_dry_run_with_line_numbers() {
    let mut app = section(fixtures::normal(), "Wallet");
    click(&mut app, "Import labels");
    let id = node(&app, Role::TextField, PASTE).id;
    act(&mut app, id, A11yAction::Focus);
    let input = format!(
        "{{\"type\":\"tx\",\"ref\":\"{:064x}\",\"label\":\"Summer\"}}\nnope\n{{\"type\":\"new\"}}",
        1
    );
    app.handle(Event::Paste(input));
    click(&mut app, "Preview import");
    for value in [
        "Would apply 1 label",
        "2 refusals",
        "Line 2: invalid record",
        "Line 3: unknown type",
    ] {
        assert!(text(&app, value), "{value}");
    }
    assert!(!app.a11y_snapshot().to_json().contains("Summer"));
    click(&mut app, "Edit text");
    assert!(app.a11y_snapshot().to_json().contains("Summer"));
    click(&mut app, "Back to wallet");
    click(&mut app, "Export labels");
    assert!(!read(&app).contains("Summer"));
}

#[test]
fn each_unlock_action_only_explains_the_phase() {
    let mut app = section(fixtures::normal(), "Unlock");
    for value in ["OS keychain", "Touch ID", "Password", "Security key"] {
        assert!(text(&app, value), "{value}");
    }
    let mut names = vec!["Add keyslot".to_owned()];
    for n in 1..=3 {
        names.extend([format!("Replace {n}"), format!("Remove {n}")]);
    }
    for name in names {
        let id = button(&app, &name);
        click(&mut app, &name);
        assert!(app.a11y_snapshot().to_json().contains("Phase 2"));
        click(&mut app, "Done");
        assert_eq!(app.focus(), Some(id));
    }
}

#[test]
fn display_tracks_the_live_theme() {
    let mut app = section(fixtures::normal(), "Display");
    let id = button(&app, "All settings");
    for (scale, motion, words) in [(1., false, "Standard"), (2., true, "Reduced")] {
        app.set_theme(
            Theme::light()
                .with_text_scale(scale)
                .with_reduced_motion(motion),
        );
        assert!(text(&app, words));
        assert!(text(&app, &format!("{}%", scale * 100.)));
        assert!(!app.a11y_snapshot().to_json().contains("View menu"));
        assert_eq!(app.focus(), Some(id));
    }
    click(&mut app, "All settings");
    assert_eq!(app.focus(), Some(button(&app, "Display")));
}

#[test]
fn about_opens_read_only_bundled_text() {
    let mut app = section(fixtures::normal(), "About");
    for (name, words) in [
        ("Version", env!("CARGO_PKG_VERSION")),
        ("MIT license", "Permission is hereby granted"),
        ("Inter license", "SIL Open Font License, Version 1.1"),
    ] {
        click(&mut app, name);
        assert!(read(&app).contains(words));
        click(&mut app, "Done");
    }
}

#[test]
fn refresh_keeps_draft_ime_focus() {
    let mut app = section(fixtures::normal(), "Backend");
    let id = set(&mut app, "Host", "my");
    app.handle(Event::ImePreedit {
        text: "node".into(),
        caret: 4,
    });
    let before = node(&app, Role::TextField, "Host");
    let mut w = fixtures::normal();
    w.sync.height += 1;
    let _ = replace_snapshot(&mut app, w.clone());
    assert_eq!(app.focus(), Some(id));
    assert_eq!(node(&app, Role::TextField, "Host").text, before.text);
    click(&mut app, "Check settings");
    assert_eq!(app.focus(), Some(id));
    app.handle(Event::ImeCommit("node".into()));
}
#[test]
fn refresh_checks_warning_source() {
    let mut w = fixtures::normal();
    let mut app = section(w.clone(), "Backend");
    click(&mut app, "All settings");
    click(&mut app, "Wallet");
    click(&mut app, "Export wallet card");
    let confirm = button(&app, "Show text");
    let _ = replace_snapshot(&mut app, w.clone());
    assert_eq!(button(&app, "Show text"), confirm);
    w.name = "Another name".into();
    let _ = replace_snapshot(&mut app, w);
    assert_ne!(
        app.perform_a11y(confirm, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert!(!app.a11y_snapshot().to_json().contains("tpub"));
    assert!(text(&app, "Another name"));
    check(&app);
}

#[path = "settings/keys.rs"]
mod keys;

#[path = "settings/updates.rs"]
mod updates;

#[path = "settings/backend.rs"]
mod backend;
