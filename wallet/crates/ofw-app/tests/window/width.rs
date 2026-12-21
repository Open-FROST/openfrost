use super::*;
use ofw_ui::widgets::table::SET_COLUMN_WIDTH_ACTION;

#[test]
fn every_table_opens_a_numeric_editor_by_keyboard_and_accessibility() {
    let mut app = wallet(fixtures::normal());
    for page in ["Transactions", COINS, "Addresses", "Receive"] {
        open(&mut app, page);
        let headers = node(&app, Role::Row, "Column headers").id;
        act(&mut app, headers, A11yAction::Focus);
        press(&mut app, Key::Menu);
        node(&app, Role::Dialog, "Set column width");
        press(&mut app, Key::Escape);
        assert_eq!(app.focus(), Some(headers));
        let label = node(&app, Role::ColumnHeader, "Label");
        assert!(label
            .actions
            .custom
            .iter()
            .any(|a| a.id == SET_COLUMN_WIDTH_ACTION));
        act(
            &mut app,
            label.id,
            A11yAction::Custom(SET_COLUMN_WIDTH_ACTION.into()),
        );
        apply(&mut app);
        assert_eq!(app.focus(), Some(headers));
        assert_eq!(node(&app, Role::ColumnHeader, "Label").bounds.w, 321.0);
    }
}
fn apply(app: &mut App) {
    let field = app.focus().unwrap();
    assert_eq!(
        app.a11y_snapshot().node(field).unwrap().role,
        Role::TextField
    );
    let value = Some(A11yValue::Text("321".into()));
    assert_eq!(
        app.perform_a11y(field, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    open(app, "Apply");
}
