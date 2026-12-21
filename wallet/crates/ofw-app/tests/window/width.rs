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

#[test]
fn widest_amount_is_measured_across_rows() {
    for scale in [1.0, 1.3, 2.0] {
        let mut w = fixtures::normal();
        w.transactions.truncate(2);
        w.transactions[0].net = 11_111_111_111_111;
        w.transactions[1].net = 10_000_000_000_000;
        let mut app = wallet(w);
        app.set_theme(ofw_ui::Theme::light().with_text_scale(scale));
        let table = super::keys::table(app.root()).unwrap();
        assert_eq!(table.model().column_sample(2), table.model().cell(1, 2));
        assert!(table.column_widths()[2] >= 152.0 * scale + 16.0);
    }
}

#[test]
fn widest_confirmation_is_measured_across_rows() {
    let mut w = fixtures::normal();
    w.coins[0].confirmations = 111_111_111;
    w.coins[1].confirmations = 44_444_444;
    let app = on_coins(w);
    let table = super::keys::table(app.root()).unwrap();
    assert!(table
        .model()
        .column_sample(2)
        .ends_with("Confirmed 44,444,444"));
    assert!(table.column_widths()[2] >= 143.0 + 32.0);
}

#[test]
fn fractional_index_width_opens_valid() {
    let mut app = wallet(fixtures::normal());
    app.set_theme(ofw_ui::Theme::light().with_text_scale(1.1));
    open(&mut app, "Addresses");
    let id = node(&app, Role::ColumnHeader, "Index").id;
    act(
        &mut app,
        id,
        A11yAction::Custom(SET_COLUMN_WIDTH_ACTION.into()),
    );
    open(&mut app, "Apply");
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::Dialog));
    assert!(node(&app, Role::ColumnHeader, "Index").bounds.w >= 124.0);
}
