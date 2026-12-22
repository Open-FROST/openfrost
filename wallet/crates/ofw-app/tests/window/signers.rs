use super::*;
use ofw_app::MIN_SIZE;
use ofw_ui::Theme;

fn view(w: WalletSnapshot, scale: f32) -> App {
    let mut app = wallet(w);
    app.set_theme(Theme::light().with_text_scale(scale));
    app.resize(MIN_SIZE, 1.);
    open(&mut app, "Signers");
    app
}

fn details(app: &App, slot: u16) -> NodeId {
    let desc = format!("Signer {slot}");
    app.a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| {
            n.role == Role::Button
                && n.name == "Details"
                && n.description.as_deref() == Some(desc.as_str())
        })
        .unwrap()
        .id
}

fn tile(app: &App, slot: u16) -> A11yNode {
    let snap = app.a11y_snapshot();
    let parent = snap.node(details(app, slot)).unwrap().parent.unwrap();
    let group = snap.node(parent).unwrap();
    assert_eq!(group.role, Role::Group);
    group.clone()
}

fn lines(app: &App, slot: u16) -> Vec<String> {
    let snap = app.a11y_snapshot();
    tile(app, slot)
        .children
        .into_iter()
        .filter_map(|id| match &snap.node(id)?.value {
            Some(A11yValue::Text(s)) => Some(s.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn every_signer_has_one_card_with_an_independent_badge_step_and_backup() {
    let app = view(fixtures::normal(), 1.);
    assert_eq!(tile(&app, 1).name, "Signer 1, Desk");
    assert_eq!(
        lines(&app, 1),
        ["Frostsnap Gen 1", "Checked", "Ready", "Backup confirmed"]
    );
    assert_eq!(
        lines(&app, 2),
        [
            "Acme S1",
            "Not checked",
            "Scan its code",
            "Backup confirmed"
        ]
    );
    assert_eq!(
        lines(&app, 3),
        [
            "Google Pixel 8",
            "Not checked",
            "Asked over Nostr",
            "Backup not confirmed"
        ]
    );
    check_dots(&app);
}

fn check_dots(app: &App) {
    let snap = app.a11y_snapshot();
    assert_eq!(snap.nodes.iter().filter(|n| n.name == "Details").count(), 3);
    assert!(!snap.nodes.iter().any(|n| n.role == Role::CheckBox));
    for (slot, state) in [(1, "Here"), (2, "Offline"), (3, "Waiting")] {
        let card = tile(app, slot);
        let dot = snap
            .nodes
            .iter()
            .find(|n| n.name == card.name && n.id != card.id)
            .unwrap();
        assert_eq!(dot.value, Some(A11yValue::Text(state.into())));
    }
}

#[test]
fn odd_models_cannot_displace_the_badge_or_warning() {
    let app = view(fixtures::hostile(), 2.);
    assert_eq!(tile(&app, 1).name, format!("Signer 1, {}", "W".repeat(14)));
    assert_eq!(lines(&app, 1)[2], "Plug in");
    assert_eq!(lines(&app, 3)[2], "Waiting");
    let second = lines(&app, 2);
    assert!(second[0].contains("[U+2066 LRI][U+005B]lab]"));
    assert!(second[0].contains("label truncated") && second[0].chars().count() <= 160);
    assert_eq!(
        &second[1..],
        ["Not checked", "Open a file", "Backup not confirmed"]
    );
    assert!(!app.a11y_snapshot().to_json().contains('\u{202e}'));
}

#[test]
fn no_signers_gives_a_way_to_get_started() {
    let mut app = view(fixtures::empty(), 2.);
    assert!(text(&app, "No signers yet"));
    assert!(text(&app, "Choose Add signer to pair a device."));
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.name == "Details"));
    open(&mut app, "Add signer");
    node(&app, Role::Dialog, "Add signer");
}

#[test]
fn demo_actions_only_explain_the_phase_and_return_focus() {
    for action in ["Add signer", "Health check", "Check an address"] {
        let mut app = view(fixtures::normal(), 2.);
        let id = node(&app, Role::Button, action).id;
        act(&mut app, id, A11yAction::Focus);
        press(&mut app, Key::Enter);
        node(&app, Role::Dialog, action);
        assert!(app.a11y_snapshot().to_json().contains("Phase 3"));
        open(&mut app, "Done");
        assert_eq!(app.focus(), Some(id));
    }
}

#[test]
fn tab_reveals_whole_cards_and_f6_resumes_on_details() {
    for scale in [1., 2.] {
        let mut app = view(fixtures::hostile(), scale);
        let rail = node(&app, Role::Navigation, "Wallet sections").id;
        act(&mut app, rail, A11yAction::Focus);
        press(&mut app, Key::F6);
        press(&mut app, Key::F6);
        assert_eq!(app.focus(), Some(node(&app, Role::Button, "Add signer").id));
        let area = node(&app, Role::Main, "Signers").bounds;
        for slot in 1..=3 {
            press(&mut app, Key::Tab);
            assert_eq!(app.focus(), Some(details(&app, slot)));
            let b = tile(&app, slot).bounds;
            assert!(
                b.y >= area.y - 0.01 && b.bottom() <= area.bottom() + 0.01,
                "{b:?} {area:?}"
            );
        }
        for _ in 0..4 {
            press(&mut app, Key::F6);
        }
        assert_eq!(app.focus(), Some(details(&app, 3)));
        for button in ["Health check", "Check an address"] {
            press(&mut app, Key::Tab);
            assert_eq!(app.focus(), Some(node(&app, Role::Button, button).id));
        }
    }
}

#[test]
fn keyboard_details_cover_identity_and_checks_on_separate_pages() {
    let mut app = view(fixtures::normal(), 2.);
    let id = details(&app, 1);
    act(&mut app, id, A11yAction::Focus);
    press(&mut app, Key::Enter);
    node(&app, Role::Dialog, "Signer 1 details");
    for item in ["Slot 1", "Desk", "Frostsnap", "Gen 1", "USB"] {
        assert!(text(&app, item), "{item}");
    }
    let focus = app.focus();
    press(&mut app, Key::F6);
    assert_eq!(app.focus(), focus);
    press(&mut app, Key::Tab);
    assert_eq!(app.focus(), Some(node(&app, Role::Button, "Next").id));
    press(&mut app, Key::Enter);
    for item in [
        "Manufacturer checked",
        "Genuine Frostsnap hardware",
        "3 Dec 2026",
        "12 Dec 2026",
        "Backup confirmed",
    ] {
        assert!(text(&app, item), "{item}");
    }
    open(&mut app, "Previous");
    assert!(text(&app, "Slot 1"));
    press(&mut app, Key::Escape);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn a_phone_check_never_checks_the_manufacturer() {
    let mut app = view(fixtures::normal(), 2.);
    let id = details(&app, 3);
    act(&mut app, id, A11yAction::Press);
    assert!(text(&app, "Nostr"));
    open(&mut app, "Next");
    assert!(text(&app, "Manufacturer not checked"));
    assert!(text(
        &app,
        "Android checked this Pixel 8. The app isn't checked."
    ));
    assert!(text(&app, "Never"));
    open(&mut app, "Done");
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn inspect_full_invalid_names_and_models_with_distinct_escapes() {
    let mut w = fixtures::hostile();
    w.signers[1].name = format!("{}\u{202e}[end]", "w".repeat(1000));
    let mut app = view(w, 2.);
    let id = details(&app, 2);
    act(&mut app, id, A11yAction::Press);
    assert!(text(&app, "Invalid name"));
    open(&mut app, "Inspect name");
    open(&mut app, "Next");
    assert!(text(&app, "[U+202E RLO][U+005B]end]"));
    open(&mut app, "Code points");
    assert!(app.a11y_snapshot().to_json().contains("U+0077"));
    open(&mut app, "Back");
    open(&mut app, "Inspect model");
    let content = node(&app, Role::Text, "Sanitized text");
    assert!(
        matches!(content.value,Some(A11yValue::Text(s)) if s.starts_with("Office[U+202E RLO]99[LF]"))
    );
    for _ in 0..12 {
        open(&mut app, "Next");
    }
    assert!(
        matches!(node(&app,Role::Text,"Sanitized text").value,Some(A11yValue::Text(s)) if s.ends_with("aaaa"))
    );
    press(&mut app, Key::Escape);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn manufacturer_badges_follow_the_model_and_keep_their_whole_width() {
    for scale in [1., 2.] {
        for w in [fixtures::normal(), fixtures::hostile()] {
            let app = view(w, scale);
            let snap = app.a11y_snapshot();
            for slot in 1..=3 {
                let card = tile(&app, slot);
                let model = snap.node(card.children[0]).unwrap().bounds;
                let badge = snap.node(card.children[1]).unwrap().bounds;
                let gap = badge.x - model.right();
                assert!((0.0..=24.0 * scale).contains(&gap), "{gap}");
                assert!(
                    badge.w > 0.
                        && badge.right() < snap.node(details(&app, slot)).unwrap().bounds.x
                );
                assert_eq!(model.y, badge.y);
                if slot == 2 {
                    assert_eq!(
                        badge.w,
                        snap.node(tile(&app, 3).children[1]).unwrap().bounds.w
                    );
                }
            }
        }
    }
}

#[path = "signers/refresh.rs"]
mod refresh;
