#![forbid(unsafe_code)]

//! A plain field that takes a secure field's id keeps that id. Text sent to the id is wiped and
//! reaches no widget while the plain field holds it, so text the platform aimed at the secure field
//! never shows. Text typed into the focused plain field still arrives.

use ofw_ui::{
    A11yKey, A11yValue, App, Event, Handled, NodeIdMap, SecureTextField, TextField, Theme,
};

fn shows_text(app: &App, text: &str) -> bool {
    let snap = app.a11y_snapshot();
    snap.nodes
        .iter()
        .any(|n| matches!(&n.value, Some(A11yValue::Text(v)) if v.contains(text)))
}

#[test]
fn late_text_for_a_secure_id_a_plain_field_took_is_wiped_and_never_shown() {
    let mut ids = NodeIdMap::new();
    let pw = ids.id_for_key(A11yKey::widget("pw"));
    let secure = SecureTextField::new(32).with_id(pw);
    let mut app = App::with_id_map(Box::new(secure), Theme::light(), ids);
    let _ = app.set_focus(Some(pw));
    let _ = app.set_root(Box::new(TextField::new().with_id(pw)));
    let late = [
        (Event::Text("hunter2".into()), Event::Text(String::new())),
        (
            Event::ImeCommit("hunter2".into()),
            Event::ImeCommit(String::new()),
        ),
    ];
    for (mut ev, wiped) in late {
        assert_eq!(app.deliver_to_mut(pw, &mut ev).0, Handled::No);
        assert_eq!(ev, wiped);
    }
    assert!(!shows_text(&app, "hunter2"));
    assert_eq!(app.handle_event(Event::Text("abc".into())).0, Handled::Yes);
    assert!(shows_text(&app, "abc"));
}
