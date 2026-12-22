#![forbid(unsafe_code)]
use ofw_app::fixtures;

#[test]
fn new_wallet_has_no_paired_signers() {
    assert!(fixtures::empty().signers.is_empty());
    assert!(wallet(fixtures::empty())
        .a11y_snapshot()
        .to_json()
        .contains("No signers"));
}

#[test]
fn hostile_fixture_exercises_both_name_limits() {
    let w = fixtures::hostile();
    let lengths: Vec<_> = w.signers.iter().map(|s| s.name.len()).collect();
    assert!(lengths.contains(&1) && lengths.contains(&14), "{lengths:?}");
    assert!(w
        .signers
        .iter()
        .all(|s| s.name.is_ascii() && s.name.len() <= 14));
}

use ofw_app::{wallet, SignerBadge, SignerPresence, SignerState, SignerTransport};

#[test]
fn slots_transport_badges_and_presence_match_the_fixture() {
    let w = fixtures::normal();
    let [desk, vault, phone] = w.signers.as_slice() else {
        panic!("three signers")
    };
    assert_eq!([desk.slot, vault.slot, phone.slot], [1, 2, 3]);
    assert_eq!(desk.kind, SignerTransport::Usb);
    assert_eq!(vault.kind, SignerTransport::Qr);
    assert_eq!(phone.kind, SignerTransport::Nostr);
    assert_eq!(desk.state, SignerState::Ready);
    assert_eq!(phone.state, SignerState::AskedOverNostr);
    assert_eq!(phone.state.presence(), SignerPresence::Waiting);
    assert_eq!(SignerState::Waiting.presence(), SignerPresence::Waiting);
    assert!(
        matches!(&desk.badge,SignerBadge::Checked{what,when} if !what.is_empty() && !when.is_empty())
    );
    assert!(matches!(
        &phone.badge,
        SignerBadge::NotChecked {
            phone_check: Some(_)
        }
    ));
    assert_eq!(desk.backup, ofw_app::BackupStatus::Confirmed);
    assert_eq!(phone.backup, ofw_app::BackupStatus::Unconfirmed);
    assert!(desk.last_health_check.is_some());
    for signer in &w.signers {
        assert!(!signer.manufacturer.is_empty() && !signer.model.is_empty());
        assert!(format!("{:?}", signer.badge).ends_with("{ .. }"));
    }
}
#[test]
fn printable_names_have_a_strict_boundary_and_raw_input_is_retained() {
    let mut s = fixtures::normal().signers.remove(0);
    for raw in [
        "",
        " A",
        "A ",
        "123456789012345",
        "café",
        "a\nb",
        "\u{7f}",
        "\u{202e}",
    ] {
        s.name = raw.to_owned();
        assert!(!s.has_valid_name());
        assert_eq!(s.name, raw);
    }
    for raw in ["Z", "!~", "Home 2", "ABCDEFGHIJKLMN"] {
        s.name = raw.to_owned();
        assert!(s.has_valid_name());
    }
}
#[test]
fn hostile_fields_include_a_long_model_and_file_transport() {
    let hostile = fixtures::hostile();
    assert!(hostile.signers.iter().all(|s| s.has_valid_name()));
    assert!(hostile
        .signers
        .iter()
        .any(|s| s.model.contains('\u{202e}') && s.model.len() > 1000));
    assert!(hostile
        .signers
        .iter()
        .any(|s| s.kind == SignerTransport::File));
}
#[test]
fn status_uses_real_slot_numbers_in_both_the_dots_and_picker() {
    let mut w = fixtures::normal();
    w.signers[0].slot = 41;
    w.signers.reverse();
    let mut app = wallet(w);
    let snap = app.a11y_snapshot();
    let dot = snap
        .nodes
        .iter()
        .find(|n| n.name == "Signer 41, Desk")
        .unwrap();
    assert_eq!(dot.value, Some(ofw_ui::A11yValue::Text("Here".into())));
    let bar = snap
        .nodes
        .iter()
        .find(|n| n.role == ofw_ui::Role::StatusBar)
        .unwrap()
        .id;
    app.perform_a11y(bar, ofw_ui::A11yAction::Press, None);
    assert!(app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.name == "Signer 41"));
}
