use super::*;
#[test]
fn payment_preserves_the_confirmation_target_until_dismissal() {
    let mut app = addresses(fixtures::normal());
    menu(&mut app, "Row 1");
    warn(&mut app);
    let id = node(&app, Role::Button, COPY).id;
    let focus = app.focus();
    for index in [5, 0] {
        no_copy(&mark_paid(&mut app, index));
        no_copy(&ofw_app::confirm_payment(&mut app, index));
        assert_eq!(app.focus(), focus);
        assert_eq!(node(&app, Role::Button, COPY).id, id);
    }
    let effects = app.perform_a11y(id, A11yAction::Press, None).1;
    let expected = fixtures::normal()
        .issuance
        .get(Chain::Receive, 0)
        .unwrap()
        .address;
    let copies: Vec<_> = effects
        .iter()
        .filter_map(|e| match e {
            AppEffect::Clipboard(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(copies, [expected]);
    assert!(row_has(&app, "Row 6", "Used"));
    no_copy(&app.perform_a11y(id, A11yAction::Press, None).1);
    lookup_only(&app);
}

#[test]
fn inspect_used_address_by_character_and_return_to_table() {
    let w = fixtures::normal();
    let raw = w.issuance.get(Chain::Receive, 0).unwrap().address;
    let mut app = keyboard_addresses(w);
    app.set_theme(ofw_ui::Theme::light().with_text_scale(2.0));
    app.resize(ofw_app::MIN_SIZE, 2.0);
    let focus = app.focus();
    for key in [Key::Menu, Key::Down, Key::Down, Key::Enter] {
        press(&mut app, key);
    }
    let text = node(&app, Role::Text, "Address");
    assert!(text.states.contains(States::READ_ONLY));
    let info = text.text.unwrap();
    assert_eq!(info.value, raw);
    assert_eq!(info.char_bounds.len(), raw.len());
    assert!(info
        .char_bounds
        .iter()
        .all(|c| !c.is_empty() && c.right() <= text.bounds.right() + 0.01));
    lookup_only(&app);
    open(&mut app, "Done");
    assert_eq!(app.focus(), focus);
}
#[test]
fn change_warning_describes_use_without_claiming_a_payment() {
    let w = fixtures::normal();
    let slot = w
        .issuance
        .addresses()
        .position(|a| a.chain == Chain::Change)
        .unwrap();
    let mut app = addresses(w);
    menu(&mut app, &format!("Row {}", slot + 1));
    warn(&mut app);
    assert!(app
        .a11y_snapshot()
        .to_json()
        .contains("This address has already been used."));
}
