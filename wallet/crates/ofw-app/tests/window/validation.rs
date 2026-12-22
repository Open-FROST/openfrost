use super::*;

fn failed(app: &mut App, words: &str) {
    let before = node(app, Role::TextField, "Payment label").id;
    let id = node(app, Role::Button, "Create request").id;
    let (_, effects) = app.perform_a11y(id, A11yAction::Press, None);
    absent(app);
    let field = node(app, Role::TextField, "Payment label");
    assert_eq!(field.relations.described_by.len(), 1);
    let snap = app.a11y_snapshot();
    let hint = snap.node(field.relations.described_by[0]).unwrap();
    assert!(matches!(&hint.value,Some(A11yValue::Text(s)) if s.contains(words)));
    assert!(effects
        .iter()
        .any(|e| matches!(e,AppEffect::Announce(a) if a.text.contains(words))));
    assert_eq!(field.id, before);
    assert_eq!(app.focus(), Some(before));
}

#[test]
fn missing_label_error_is_linked_and_announced() {
    failed(&mut receive(fixtures::empty()), "Enter a visible label");
}
#[test]
fn exhausted_error_is_linked_and_announced() {
    let mut w = fixtures::empty();
    while w.issuance.open(LABEL).is_ok() {}
    let mut app = receive(w);
    enter(&mut app, LABEL);
    failed(&mut app, "No fresh demo addresses");
}
#[test]
fn composition_blocks_issuance_until_committed() {
    let mut app = receive(fixtures::empty());
    enter(&mut app, "Rent ");
    app.handle(Event::ImePreedit {
        text: "December".into(),
        caret: 8,
    });
    failed(&mut app, "Finish");
    assert!(node(&app, Role::TextField, "Payment label")
        .text
        .unwrap()
        .marked_range
        .is_some());
    app.handle(Event::ImeCommit("December".into()));
    open(&mut app, "Create request");
    assert!(text(&app, "Request 1"));
    assert!(text(&app, "Private label   /   Rent December"));
}

#[test]
fn descending_open_requests_invert_every_row_key_even_after_removal() {
    let mut w = fixtures::empty();
    for _ in 0..25 {
        w.issuance.open("Item").unwrap();
    }
    let mut app = receive(w);
    for remove in [None, Some(7), Some(24), Some(0)] {
        if let Some(index) = remove {
            let _ = ofw_app::mark_paid(&mut app, index);
        }
        let model = super::super::keys::table(app.root()).unwrap().model();
        for row in 0..model.rows() {
            assert_eq!(model.row_for_key(model.row_key(row)), Some(row));
        }
        if let Some(i) = remove {
            assert_eq!(model.row_for_key(i.into()), None);
        }
    }
}
