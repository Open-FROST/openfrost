use super::*;
use ofw_ui::{widgets::table::Table, Widget};

pub(super) fn table(w: &dyn Widget) -> Option<&Table> {
    (w as &dyn std::any::Any)
        .downcast_ref::<Table>()
        .or_else(|| w.children().into_iter().find_map(table))
}

fn keys(app: &App) -> Vec<u64> {
    let data = table(app.root()).unwrap().model();
    (0..data.rows())
        .map(|i| {
            let key = data.row_key(i);
            assert_eq!(data.row_for_key(key), Some(i));
            key
        })
        .collect()
}

#[test]
fn record_keys_follow_full_ids_when_the_source_order_changes() {
    let mut w = fixtures::normal();
    let mut a = wallet(w.clone());
    w.transactions.reverse();
    w.coins.reverse();
    let mut b = wallet(w);
    for title in ["Transactions", COINS] {
        open(&mut a, title);
        open(&mut b, title);
        let mut reversed = keys(&b);
        reversed.reverse();
        assert_eq!(keys(&a), reversed);
    }
}

#[test]
fn change_keys_stay_put_when_a_receive_address_is_added() {
    let mut w = fixtures::normal();
    let mut a = wallet(w.clone());
    w.issuance.open("Fresh").unwrap();
    let mut b = wallet(w);
    open(&mut a, "Addresses");
    open(&mut b, "Addresses");
    assert_eq!(keys(&a).last(), keys(&b).last());
}

#[test]
fn single_selection_query_follows_the_key_across_sorts() {
    let mut app = on_coins(fixtures::normal());
    let selected = |app: &App| table(app.root()).unwrap().single_selected_key();
    assert_eq!(selected(&app), None);
    press(&mut app, Key::Space);
    let key = keys(&app)[0];
    assert_eq!(selected(&app), Some(key));
    let head = node(&app, Role::ColumnHeader, "Amount").id;
    act(&mut app, head, A11yAction::Press);
    assert_eq!(selected(&app), Some(key));
    app.handle(Event::Key {
        key: Key::Char('a'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    });
    assert_eq!(selected(&app), None);
    assert_eq!(
        table(app.root()).unwrap().selection_count(),
        keys(&app).len()
    );
}
