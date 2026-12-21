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
