use super::keys::table;
use super::*;
use ofw_app::{confirm_payment, mark_paid};

#[test]
fn payment_keeps_a_surviving_request_and_status_focus() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let row = node(&app, Role::Row, "Row 1").id;
    act(&mut app, row, A11yAction::Select);
    let table = node(&app, Role::Table, "Open requests").id;
    act(&mut app, table, A11yAction::Focus);
    press(&mut app, Key::F6);
    let focus = app.focus();
    let _ = mark_paid(&mut app, 5);
    check(&app);
    assert_eq!(app.focus(), focus);
    assert!(app
        .a11y_snapshot()
        .node(row)
        .unwrap()
        .states
        .contains(States::SELECTED));
    assert_eq!(node(&app, Role::Table, "Open requests").id, table);
    assert!(!row_has(&app, "Row 1", "Request 6"));
    open(&mut app, "Reopen request");
    assert!(text(&app, "Request 7"));
}

#[test]
fn payment_keeps_caret_and_preedit() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, "Receive");
    let id = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, id, A11yAction::Focus);
    app.handle(Event::Text("AC".into()));
    press(&mut app, Key::Left);
    let _ = mark_paid(&mut app, 5);
    assert_eq!(
        node(&app, Role::TextField, "Payment label")
            .text
            .unwrap()
            .caret,
        1
    );
    app.handle(Event::ImePreedit {
        text: "B".into(),
        caret: 1,
    });
    let before = node(&app, Role::TextField, "Payment label").text.unwrap();
    assert!(before.marked_range.is_some());
    let _ = confirm_payment(&mut app, 5);
    assert_eq!(app.focus(), Some(id));
    assert!(node(&app, Role::TextField, "Payment label").text.unwrap() == before);
    app.handle(Event::ImeCommit("B".into()));
    assert!(text(&app, "ABC"));
}

#[test]
fn payment_keeps_the_addresses_table_and_sort_selection_and_scroll() {
    let mut app = wallet(fixtures::hostile());
    open(&mut app, "Addresses");
    let head = node(&app, Role::ColumnHeader, "State").id;
    act(&mut app, head, A11yAction::Press);
    let id = node(&app, Role::Table, "Addresses").id;
    act(&mut app, id, A11yAction::Focus);
    press(&mut app, Key::End);
    let current = || table(app.root()).unwrap();
    let (key, order, offset) = (
        current().single_selected_key(),
        current().sort_state(),
        current().scroll_offset(),
    );
    assert!(offset > 0.0 && order.is_some() && key.is_some());
    let _ = mark_paid(&mut app, 998);
    check(&app);
    let now = table(app.root()).unwrap();
    assert_eq!(now.sort_state(), order);
    assert_eq!(now.single_selected_key(), key);
    assert_eq!(now.scroll_offset(), offset);
    assert_eq!(app.focus(), Some(id));
    let row = now.model().row_for_key(998).unwrap();
    assert_eq!(now.model().cell(row, 3), "Used");
}

#[test]
fn accessibility_scroll_reveals_rows_without_moving_focus() {
    for (row_action, action) in [
        (true, A11yAction::ScrollTo),
        (false, A11yAction::ScrollToRow(0)),
    ] {
        let mut app = wallet(fixtures::normal());
        app.set_theme(ofw_ui::Theme::light().with_text_scale(2.));
        app.resize(ofw_app::MIN_SIZE, 1.);
        open(&mut app, "Receive");
        let focus = app.focus();
        let row = node(&app, Role::Row, "Row 1");
        let table = node(&app, Role::Table, "Open requests");
        let id = if row_action { row.id } else { table.id };
        act(&mut app, id, action);
        let row = node(&app, Role::Row, "Row 1");
        let clip = row.clip.unwrap();
        assert!(
            row.bounds.y >= clip.y - 0.01 && row.bounds.bottom() <= clip.bottom() + 0.01,
            "{:?} {clip:?}",
            row.bounds
        );
        assert_eq!(app.focus(), focus);
    }
}

#[test]
fn cancelling_uncommitted_text_replaces_the_composition_error() {
    let mut app = wallet(fixtures::empty());
    open(&mut app, "Receive");
    let field = node(&app, Role::TextField, "Payment label").id;
    act(&mut app, field, A11yAction::Focus);
    app.handle(Event::ImePreedit {
        text: "A".into(),
        caret: 1,
    });
    open(&mut app, "Create request");
    assert!(text(&app, "Finish entering the label first."));
    let _ = app.cancel_composition(field);
    assert!(!text(&app, "Finish entering the label first."));
    assert!(text(&app, "Enter a visible label (up to 80 characters)."));
    assert!(node(&app, Role::TextField, "Payment label")
        .states
        .contains(States::INVALID));
    assert_eq!(app.focus(), Some(field));
}

fn hint_width(app: &App) -> f32 {
    const HINT: &str = "Payment label   /   Only visible in this wallet";
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| matches!(&n.value,Some(A11yValue::Text(value)) if value==HINT))
        .unwrap()
        .bounds
        .w
}
#[test]
fn privacy_hint_recovers_its_full_width_on_typing_or_commit() {
    for scale in [1., 2.] {
        for ime in [false, true] {
            let mut app = wallet(fixtures::empty());
            app.set_theme(ofw_ui::Theme::light().with_text_scale(scale));
            app.resize(ofw_app::MIN_SIZE, 1.);
            open(&mut app, "Receive");
            let before = hint_width(&app);
            let field = node(&app, Role::TextField, "Payment label").id;
            act(&mut app, field, A11yAction::Focus);
            if ime {
                app.handle(Event::ImePreedit {
                    text: "A".into(),
                    caret: 1,
                });
            }
            open(&mut app, "Create request");
            app.handle(if ime {
                Event::ImeCommit("A".into())
            } else {
                Event::Text("A".into())
            });
            assert_eq!(before, hint_width(&app));
        }
    }
}

#[test]
fn status_speaks_grouped_heights_only_when_online() {
    for (w, expected) in [
        (fixtures::hostile(), "Offline."),
        (fixtures::normal(), "Connected at block 275,041."),
    ] {
        let mut app = wallet(w);
        let id = node(&app, Role::StatusBar, "Wallet status").id;
        act(&mut app, id, A11yAction::Press);
        let snap = app.a11y_snapshot();
        assert!(snap.to_json().contains(expected));
        assert!(!snap.to_json().contains("Offline at block"));
    }
}

#[test]
fn change_and_waiting_coins_announce_outputs() {
    let mut app = wallet(fixtures::normal());
    open(&mut app, COINS);
    for (name, expected) in [
        ("Row 6", "This output has 1570 confirmations."),
        ("Row 1", "This output is unconfirmed."),
    ] {
        let row = node(&app, Role::Row, name);
        let snap = app.a11y_snapshot();
        assert!(row
            .children
            .iter()
            .any(|&id| snap.node(id).unwrap().description.as_deref() == Some(expected)));
    }
    open(&mut app, "Transactions");
    assert!(app
        .a11y_snapshot()
        .to_json()
        .contains("This payment has 132 confirmations."));
}
