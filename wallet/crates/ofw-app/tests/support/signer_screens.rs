use super::*;

fn directory(snapshot: WalletSnapshot) -> App {
    let mut app = wallet(snapshot);
    app.resize(MIN_SIZE, 1.);
    activate(&mut app, Role::Button, "Signers");
    app
}

#[test]
fn checked_signer_details() {
    let mut app = directory(fixtures::normal());
    activate(&mut app, Role::Button, "Details");
    assert_png(&mut app, "normal-device", MIN_SIZE);
    activate(&mut app, Role::Button, "Next");
    assert_png(&mut app, "normal-checks", MIN_SIZE);
}

#[test]
fn focused_backup_warning_and_phone_check() {
    let mut app = directory(fixtures::normal());
    let id = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.name == "Details" && n.description.as_deref() == Some("Signer 3"))
        .unwrap()
        .id;
    app.perform_a11y(id, ofw_ui::A11yAction::Focus, None);
    assert_eq!(app.focus(), Some(id));
    assert_png(&mut app, "normal-phone", MIN_SIZE);
    key(&mut app, Key::Enter);
    activate(&mut app, Role::Button, "Next");
    assert_png(&mut app, "normal-phone-check", MIN_SIZE);
}

#[test]
fn hostile_model_text_and_code_points() {
    let mut app = directory(fixtures::hostile());
    activate(&mut app, Role::Button, "Details");
    activate(&mut app, Role::Button, "Inspect model");
    assert_png(&mut app, "hostile-model", MIN_SIZE);
    activate(&mut app, Role::Button, "Code points");
    assert_png(&mut app, "hostile-model-points", MIN_SIZE);
}

#[test]
fn pairing_preview() {
    let mut app = directory(fixtures::empty());
    activate(&mut app, Role::Button, "Add signer");
    assert_png(&mut app, "empty-pair", MIN_SIZE);
}
