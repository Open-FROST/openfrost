use super::*;
fn measured(app: &App, name: &str) {
    let field = node(app, Role::TextField, name);
    assert!(field.states.contains(States::INVALID));
    let snap = app.a11y_snapshot();
    let hint = snap.node(field.relations.described_by[0]).unwrap();
    assert!(!hint.bounds.is_empty());
    assert!(matches!(&hint.value,Some(A11yValue::Text(s)) if s.starts_with("Enter a ")));
}
#[test]
fn backend_options_rebuild_the_active_field_error_at_its_measured_width() {
    for (name, bad) in [("Host", "url/"), ("Port", "0")] {
        let mut app = section(fixtures::normal(), "Backend");
        set(&mut app, name, bad);
        click(&mut app, "Check settings");
        measured(&app, name);
        for action in [
            "Use RPC user",
            "Use Electrum",
            "Turn TLS off",
            "Use Bitcoin Core",
        ] {
            click(&mut app, action);
            measured(&app, name);
            app.handle(Event::MouseMove {
                at: ofw_ui::Point::ZERO,
                mods: Mods::NONE,
            });
            measured(&app, name);
        }
    }
}
#[test]
fn checking_a_marked_field_clears_the_previous_success() {
    let mut app = section(fixtures::normal(), "Backend");
    let ok = "Host and port look valid.";
    click(&mut app, "Check settings");
    assert!(text(&app, ok));
    let id = node(&app, Role::TextField, "Host").id;
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::ImePreedit {
        text: "x".into(),
        caret: 1,
    });
    click(&mut app, "Check settings");
    assert!(text(&app, "Finish editing first."));
    assert!(!text(&app, ok));
}
#[test]
fn the_protocol_replacement_survives_endpoint_refresh() {
    for name in ["Use RPC user", "Use Electrum"] {
        let mut app = section(fixtures::normal(), "Backend");
        let id = button(&app, name);
        act(&mut app, id, A11yAction::Focus);
        let mut w = fixtures::normal();
        w.settings.backend.port += 1;
        let _ = replace_snapshot(&mut app, w);
        assert_eq!(app.focus(), Some(button(&app, "Use Electrum")));
        assert_ne!(app.focus(), Some(id));
    }
}
#[test]
fn closing_a_stale_pin_targets_the_new_protocol() {
    let mut app = section(fixtures::hostile(), "Backend");
    click(&mut app, "Saved pin");
    let _ = replace_snapshot(&mut app, fixtures::normal());
    assert_eq!(app.focus(), Some(button(&app, "Use Electrum")));
}
#[test]
fn closing_a_stale_slot_dialog_targets_the_new_slot_or_add() {
    for remove in [false, true] {
        let mut app = section(fixtures::normal(), "Unlock");
        click(&mut app, "Remove 1");
        let mut w = fixtures::normal();
        let target = if remove {
            w.settings.slots.remove(&1);
            "Add keyslot"
        } else {
            w.settings
                .slots
                .insert(1, vec![ofw_app::Factor::SecurityKey]);
            "Remove 1"
        };
        let _ = replace_snapshot(&mut app, w);
        assert_eq!(app.focus(), Some(button(&app, target)));
    }
}
