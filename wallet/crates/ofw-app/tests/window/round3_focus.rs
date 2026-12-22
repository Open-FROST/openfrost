use super::*;
use ofw_app::{confirm_payment, mark_paid};
fn requests() -> App {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    app
}
fn select(app: &mut App, row: &str) {
    let id = node(app, Role::Row, row).id;
    act(app, id, A11yAction::Select);
}
#[test]
fn retiring_displayed_request_keeps_surviving_focus() {
    for steps in 1..=3 {
        let mut app = requests();
        let row = node(&app, Role::Row, "Row 1").id;
        act(&mut app, row, A11yAction::Press);
        for _ in 0..steps {
            press(&mut app, Key::F6);
        }
        let focus = app.focus().unwrap();
        if steps == 1 {
            let _ = confirm_payment(&mut app, 6);
        } else {
            let _ = mark_paid(&mut app, 6);
        }
        assert_eq!(app.focus(), Some(focus));
        check(&app);
    }
}

#[test]
fn reopen_survives_reselection_and_falls_back_to_table_when_disabled() {
    let mut app = requests();
    select(&mut app, "Row 1");
    let reopen = node(&app, Role::Button, "Reopen request").id;
    act(&mut app, reopen, A11yAction::Focus);
    select(&mut app, "Row 2");
    assert_eq!(app.focus(), Some(reopen));
    assert_eq!(node(&app, Role::Button, "Reopen request").id, reopen);
    let _ = mark_paid(&mut app, 5);
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::Table, "Open requests").id)
    );
    check(&app);
}
