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

fn widen(app: &mut App, name: &str) {
    let head = node(app, Role::ColumnHeader, name).id;
    act(
        app,
        head,
        A11yAction::Custom(SET_COLUMN_WIDTH_ACTION.into()),
    );
    let id = app.focus().unwrap();
    let value = Some(A11yValue::Text("1200".into()));
    assert_eq!(
        app.perform_a11y(id, A11yAction::SetText, value).0,
        A11yResult::Handled
    );
    open(app, "Apply");
}

#[test]
fn oversized_right_aligned_column_starts_at_digits_and_pans_by_keyboard() {
    for scale in [1., 2.] {
        let mut app = wallet(fixtures::normal());
        app.set_theme(ofw_ui::Theme::light().with_text_scale(scale));
        app.resize(ofw_app::MIN_SIZE, 1.);
        widen(&mut app, "Amount");
        widen(&mut app, "Confirmations");
        let id = node(&app, Role::Row, "Column headers").id;
        act(&mut app, id, A11yAction::Focus);
        for key in [Key::Home, Key::Right, Key::Right] {
            press(&mut app, key);
        }
        let amount = || node(&app, Role::ColumnHeader, "Amount").bounds;
        let right = amount().right();
        assert!(
            (right - node(&app, Role::Table, "Transactions").bounds.right()).abs() < 0.01,
            "{right}"
        );
        pan_amount(&mut app, Key::Left);
        assert!(node(&app, Role::ColumnHeader, "Amount").bounds.right() > right);
        pan_amount(&mut app, Key::Right);
        assert!((node(&app, Role::ColumnHeader, "Amount").bounds.right() - right).abs() < 0.01);
        assert_eq!(app.focus(), Some(id));
        check(&app);
    }
}

fn pan_amount(app: &mut App, key: Key) {
    app.handle(Event::Key {
        key,
        mods: Mods {
            shift: true,
            ..Mods::NONE
        },
        down: true,
    });
}

#[test]
fn header_sort_and_unhandled_keys_preserve_the_pan_position() {
    let mut app = wallet(fixtures::normal());
    app.resize(ofw_app::MIN_SIZE, 1.);
    widen(&mut app, "Amount");
    widen(&mut app, "Confirmations");
    let id = node(&app, Role::Row, "Column headers").id;
    act(&mut app, id, A11yAction::Focus);
    for key in [Key::Home, Key::Right, Key::Right] {
        press(&mut app, key);
    }
    pan_amount(&mut app, Key::Left);
    let before = node(&app, Role::ColumnHeader, "Amount").bounds;
    for key in [Key::Down, Key::Enter, Key::Space, Key::PageDown] {
        press(&mut app, key);
        assert_eq!(node(&app, Role::ColumnHeader, "Amount").bounds, before);
    }
}

#[test]
fn held_enter_cannot_apply_a_new_column_width_dialog() {
    for native in [false, true] {
        let mut app = on_coins(fixtures::normal());
        let headers = node(&app, Role::Row, "Column headers").id;
        act(&mut app, headers, A11yAction::Focus);
        let enter = |down| Event::Key {
            key: Key::Enter,
            down,
            mods: Mods::NONE,
        };
        if !native {
            app.handle(enter(true));
        }
        let label = node(&app, Role::ColumnHeader, "Label").id;
        act(
            &mut app,
            label,
            A11yAction::Custom(SET_COLUMN_WIDTH_ACTION.into()),
        );
        let id = node(&app, Role::Dialog, "Set column width").id;
        if !native || app.allow_key_down(Key::Enter, true) {
            app.handle(enter(true));
        }
        assert_eq!(node(&app, Role::Dialog, "Set column width").id, id);
        app.handle(enter(false));
        press(&mut app, Key::Enter);
        assert!(app.a11y_snapshot().node(id).is_none());
    }
}
