use super::*;

#[test]
fn a_backend_refusal_survives_auth_protocol_and_tls_changes() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Settings");
    open(&mut app, "Backend");
    rejected(&mut app, "Host", WIF);
    for command in ["Use RPC user", "Use Electrum", "Turn TLS off"] {
        open(&mut app, command);
        let host = node(&app, Role::TextField, "Host");
        assert_eq!(host.description.as_deref(), Some("Private key refused."));
        assert!(host.states.contains(States::INVALID));
    }
}

#[test]
fn a_native_refusal_measures_the_new_receive_hint_immediately() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let id = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::ImePreedit {
        text: "a".into(),
        caret: 1,
    });
    open(&mut app, "Create request");
    let effects = app.refuse_ime_edit(WIF, None, false).unwrap();
    refusal(&effects);
    let hint = |app: &App| {
        app.a11y_snapshot().nodes.iter()
        .find(|n| matches!(&n.value, Some(A11yValue::Text(s)) if s.starts_with("Enter a visible label"))).unwrap().bounds.w
    };
    let initial = hint(&app);
    app.resize(app.size(), app.scale());
    assert_eq!(initial, hint(&app));
}
