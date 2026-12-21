use super::*;
use ofw_app::{MIN_SIZE, WINDOW_SIZE};
use ofw_ui::{Size, Theme};

fn table(app: &App) -> &ofw_ui::widgets::table::Table {
    super::keys::table(app.root()).unwrap()
}

#[test]
fn a_frozen_reused_coin_survives_scale_and_window_changes() {
    let mut w = fixtures::normal();
    w.coins[0].reuse = Some(ofw_app::Reuse::RepeatPayments);
    w.coins[0].amount = ofw_ui::MAX_BTC_SATS;
    let mut app = on_coins(w);
    press(&mut app, Key::Space);
    open(&mut app, "Freeze");
    let id = node(&app, Role::Row, "Row 1").id;
    for (scale, size) in changes() {
        app.set_theme(Theme::light().with_text_scale(scale));
        app.resize(size, 1.0);
        check(&app);
        assert_eq!(node(&app, Role::Row, "Row 1").id, id);
        assert!(node(&app, Role::Row, "Row 1")
            .states
            .contains(States::SELECTED));
        assert!(row_has(&app, "Row 1", "Address reused (frozen)"));
        let widths = table(&app).column_widths();
        let bounds = node(&app, Role::Table, "Coins").bounds;
        assert!(
            widths[1] >= 158.0 * scale && widths[3] >= 155.0 * scale,
            "{widths:?} {bounds:?}"
        );
        assert!(
            bounds.h >= table(&app).header_height() + table(&app).row_height(),
            "{bounds:?}"
        );
        check_edges(&mut app);
    }
}

fn check_edges(app: &mut App) {
    let id = node(app, Role::Row, "Column headers").id;
    act(app, id, A11yAction::Focus);
    let bounds = node(app, Role::Table, "Coins").bounds;
    for (key, name) in [
        (Key::End, "Status"),
        (Key::Home, "Label"),
        (Key::Right, "Amount"),
    ] {
        press(app, key);
        let col = node(app, Role::ColumnHeader, name).bounds;
        assert!(
            col.x >= bounds.x && col.right() <= bounds.right() + 0.01,
            "{name} {col:?} {bounds:?}"
        );
    }
}

#[test]
fn both_confirmation_columns_give_the_words_count_and_explanation() {
    let mut app = wallet(fixtures::normal());
    for title in ["Transactions", COINS] {
        open(&mut app, title);
        let snap = app.a11y_snapshot();
        let pending = snap
            .nodes
            .iter()
            .find(|n| n.role == Role::Cell && n.value == Some(A11yValue::Text("Waiting".into())))
            .unwrap();
        assert!(pending.description.is_some());
        let confirmed=snap.nodes.iter().find(|n|matches!(&n.value,Some(A11yValue::Text(t)) if t.starts_with("Confirmed") && t.contains("132"))).unwrap();
        assert!(confirmed.description.as_deref().unwrap().contains("132"));
    }
}

#[test]
fn all_four_views_keep_a_full_row_visible_at_double_text() {
    for w in [fixtures::normal(), fixtures::hostile()] {
        let mut app = wallet(w);
        app.set_theme(Theme::light().with_text_scale(2.0));
        app.resize(MIN_SIZE, 1.0);
        for title in ["Transactions", COINS, "Receive", "Addresses"] {
            open(&mut app, title);
            let snap = app.a11y_snapshot();
            let bounds = snap
                .nodes
                .iter()
                .find(|n| n.role == Role::Table)
                .unwrap()
                .bounds;
            let needed = table(&app).row_height() + table(&app).header_height();
            assert!(bounds.h >= needed, "{title} {bounds:?} needs {needed}");
        }
    }
}

fn changes() -> [(f32, Size); 5] {
    let wide = Size::new(2100.0, 1080.0);
    [
        (2.0, MIN_SIZE),
        (2.0, wide),
        (1.0, WINDOW_SIZE),
        (2.0, MIN_SIZE),
        (1.0, MIN_SIZE),
    ]
}

#[test]
fn moving_to_open_requests_scrolls_the_list_into_view() {
    let mut app = wallet(fixtures::normal());
    app.set_theme(Theme::light().with_text_scale(2.0));
    app.resize(MIN_SIZE, 1.0);
    open(&mut app, "Receive");
    let id = node(&app, Role::Table, "Open requests").id;
    act(&mut app, id, A11yAction::Focus);
    let area = node(&app, Role::Main, "Receive").bounds;
    let row = node(&app, Role::Row, "Row 1").bounds;
    assert!(row.y >= area.y && row.bottom() <= area.bottom());
    press(&mut app, Key::Enter);
    assert!(node(&app, Role::Text, "Receiving address").bounds.w > 0.0);
    check_payment_buttons(app, area);
}
fn check_payment_buttons(mut app: App, area: ofw_ui::Rect) {
    let qr = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == Role::Image)
        .unwrap();
    assert!(
        qr.bounds.y >= area.y && qr.bounds.bottom() <= area.bottom(),
        "{:?} {area:?}",
        qr.bounds
    );
    for name in [
        "Copy full receiving address",
        "Read as character groups",
        "New request",
    ] {
        let button = node(&app, Role::Button, name);
        assert_eq!(app.focus(), Some(button.id));
        assert!(button.bounds.y >= area.y && button.bounds.bottom() <= area.bottom());
        press(&mut app, Key::Tab);
    }
}

#[test]
fn at_double_text_coins_open_with_amounts_visible_and_pan_to_the_full_status() {
    let mut app = wallet(fixtures::normal());
    app.set_theme(Theme::light().with_text_scale(2.0));
    app.resize(MIN_SIZE, 1.0);
    open(&mut app, COINS);
    let viewport = node(&app, Role::Table, "Coins").bounds;
    let amount = node(&app, Role::ColumnHeader, "Amount").bounds;
    assert!(
        amount.right() <= viewport.right(),
        "{amount:?} {viewport:?}"
    );
    let at = ofw_ui::Point::new(viewport.x + 1.0, viewport.y + 1.0);
    app.handle(Event::Scroll {
        at,
        dx: 2000.0,
        dy: 0.0,
    });
    let last = node(&app, Role::ColumnHeader, "Status").bounds;
    assert!(last.x >= viewport.x && last.right() <= viewport.right());
    app.handle(Event::Scroll {
        at,
        dx: -2000.0,
        dy: 0.0,
    });
    assert_eq!(node(&app, Role::ColumnHeader, "Amount").bounds, amount);
}

#[test]
fn normal_history_shows_the_last_digit_without_panning_at_double_text() {
    let frame = |sats| {
        let mut w = fixtures::normal();
        w.transactions[0].net = sats;
        let mut app = wallet(w);
        app.set_theme(Theme::light().with_text_scale(2.0));
        app.resize(MIN_SIZE, 1.0);
        app.render().pixels().to_vec()
    };
    assert!(frame(1) != frame(2));
}

#[test]
fn a_clipped_confirmation_count_never_reads_as_a_smaller_number() {
    let frame = |count| {
        let mut w = fixtures::normal();
        w.coins[1].confirmations = count;
        let mut app = wallet(w);
        app.set_theme(Theme::light().with_text_scale(2.0));
        app.resize(MIN_SIZE, 1.0);
        open(&mut app, COINS);
        assert!(row_has(&app, "Row 2", &format!("Confirmed {count}")));
        app.render().pixels().to_vec()
    };
    assert!(frame(271) == frame(371));
}
