use super::receive::enter_key;
use super::*;
use ofw_app::{mark_paid, AddressState, Chain, NetworkKind};
use ofw_ui::{A11yEvent, AppEffect};

const COPY: &str = "Copy used address";
const READ: &str = "Read as character groups";
const TITLE: &str = "Copy a used address?";

fn addresses(w: WalletSnapshot) -> App {
    let mut app = wallet(w);
    open(&mut app, "Addresses");
    app
}

fn lookup_only(app: &App) {
    check(app);
    let snap = app.a11y_snapshot();
    assert!(!snap.to_json().contains("bitcoin:"));
    for n in &snap.nodes {
        assert_ne!(n.role, Role::Image);
        assert!(!matches!(
            n.name.as_str(),
            "Share" | "Copy full receiving address" | "Create request"
        ));
    }
}

fn menu(app: &mut App, row: &str) {
    let id = node(app, Role::Row, row).id;
    act(app, id, A11yAction::ShowMenu);
    node(app, Role::MenuItem, READ);
    lookup_only(app);
}

fn warn(app: &mut App) {
    let id = node(app, Role::MenuItem, COPY).id;
    let (result, effects) = app.perform_a11y(id, A11yAction::Press, None);
    assert_eq!(result, A11yResult::Handled);
    no_copy(&effects);
    let warning = node(app, Role::AlertDialog, TITLE);
    let tree = app.a11y_snapshot();
    let description = tree.node(warning.relations.described_by[0]).unwrap();
    assert!(matches!(&description.value, Some(A11yValue::Text(s)) if s.contains("links payments")));
    assert_eq!(app.focus(), Some(node(app, Role::Button, "Cancel").id));
    lookup_only(app);
}

fn no_copy(effects: &[AppEffect]) {
    assert!(!effects.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
}

#[test]
fn both_chains_expose_complete_addresses_and_an_explained_reuse_warning() {
    let w = fixtures::normal();
    let app = addresses(w.clone());
    node(&app, Role::Table, "Addresses");
    for name in ["Index", "Address", "Label", "State"] {
        node(&app, Role::ColumnHeader, name);
    }
    for (i, a) in w.issuance.addresses().enumerate() {
        let row = format!("Row {}", i + 1);
        assert!(row_has(&app, &row, &format!("{:?} {}", a.chain, a.index)));
        assert!(row_has(&app, &row, a.address));
        assert!(row_has(
            &app,
            &row,
            a.label.as_deref().unwrap_or("No label")
        ));
        let expected = match a.state {
            AddressState::Used => "Used",
            AddressState::Reused => "Address reused",
            AddressState::Disputed => "Disputed",
            AddressState::Open => "Open request",
        };
        assert!(row_has(&app, &row, expected));
    }
    assert_reuse_warning(&app);
    lookup_only(&app);
}

fn assert_reuse_warning(app: &App) {
    let reuse = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.value == Some(A11yValue::Text("Address reused".into())))
        .unwrap();
    assert_eq!(
        reuse.description.as_deref(),
        Some("This address received more than one payment.")
    );
}

#[test]
fn keyboard_cancels_by_default_and_copies_only_raw_text_on_explicit_confirmation() {
    let w = fixtures::normal();
    let raw = w.issuance.get(Chain::Receive, 0).unwrap().address;
    let mut app = keyboard_addresses(w);
    let table = node(&app, Role::Table, "Addresses").id;
    assert_eq!(app.focus(), Some(table));
    for confirm in [false, true] {
        keyboard_choice(&mut app, confirm, raw);
        assert_eq!(app.focus(), Some(table));
        lookup_only(&app);
    }
}

fn keyboard_addresses(w: WalletSnapshot) -> App {
    let mut app = wallet(w);
    for key in [
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Enter,
        Key::Tab,
        Key::Tab,
        Key::Tab,
    ] {
        press(&mut app, key);
    }
    app
}

fn keyboard_choice(app: &mut App, confirm: bool, raw: &str) {
    press(app, Key::Menu);
    node(app, Role::MenuItem, COPY);
    no_copy(&enter_key(app));
    assert_eq!(app.focus(), Some(node(app, Role::Button, "Cancel").id));
    if confirm {
        press(app, Key::Tab);
        let effects = enter_key(app);
        assert!(effects.contains(&AppEffect::Clipboard(raw.into())));
    } else {
        no_copy(&enter_key(app));
    }
}

#[test]
fn all_retired_rows_are_lookup_only_and_stale_buttons_cannot_copy() {
    let w = fixtures::normal();
    let mut app = addresses(w.clone());
    for (i, a) in w.issuance.addresses().enumerate() {
        menu(&mut app, &format!("Row {}", i + 1));
        if a.state == AddressState::Open {
            assert!(!app.a11y_snapshot().nodes.iter().any(|n| n.name == COPY));
            press(&mut app, Key::Escape);
            continue;
        }
        warn(&mut app);
        let stale = node(&app, Role::Button, COPY).id;
        press(&mut app, Key::Escape);
        no_copy(&app.perform_a11y(stale, A11yAction::Press, None).1);
        menu(&mut app, &format!("Row {}", i + 1));
        warn(&mut app);
        let id = node(&app, Role::Button, COPY).id;
        let (_, effects) = app.perform_a11y(id, A11yAction::Press, None);
        assert!(effects.contains(&AppEffect::Clipboard(a.address.into())));
        lookup_only(&app);
    }
}

#[test]
fn context_menu_reads_the_sorted_address_in_groups_of_four() {
    let w = fixtures::normal();
    let mut app = addresses(w.clone());
    let column = node(&app, Role::ColumnHeader, "Address").id;
    act(&mut app, column, A11yAction::Press);
    let first = w.issuance.addresses().map(|a| a.address).min().unwrap();
    assert!(row_has(&app, "Row 1", first));
    menu(&mut app, "Row 1");
    let read = node(&app, Role::MenuItem, READ).id;
    let (result, effects) = app.perform_a11y(read, A11yAction::Press, None);
    assert_eq!(result, A11yResult::Handled);
    assert!(effects.iter().any(|e| matches!(e, AppEffect::Announce(_))));
    let groups: Vec<_> = first
        .as_bytes()
        .chunks(4)
        .map(|v| std::str::from_utf8(v).unwrap())
        .collect();
    assert!(app
        .take_a11y_events()
        .iter()
        .any(|e| matches!(e,A11yEvent::Announcement(a) if a.text==groups.join(" "))));
    lookup_only(&app);
}

#[test]
fn paid_indexes_disappear_from_receive_and_appear_as_used_in_the_live_table() {
    let mut w = fixtures::empty();
    let record = w.issuance.open("Private").unwrap().clone();
    let mut app = addresses(w);
    assert!(row_has(&app, "Row 1", "Open request"));
    let _ = mark_paid(&mut app, record.index);
    assert!(row_has(&app, "Row 1", "Used"));
    menu(&mut app, "Row 1");
    warn(&mut app);
    open(&mut app, "Cancel");
    for title in ["Receive", "Addresses", "Transactions", "Receive"] {
        open(&mut app, title);
        let snap = app.a11y_snapshot();
        assert!(!snap.nodes.iter().any(|n| n.role == Role::Image));
        assert!(!snap.to_json().contains("bitcoin:"));
        if title == "Receive" {
            assert!(!snap.to_json().contains(record.address));
        }
    }
}

#[test]
fn hostile_labels_are_escaped_and_both_chains_reachable_by_keyboard() {
    let w = fixtures::hostile();
    let last = w.issuance.addresses().last().unwrap().address;
    let mut app = addresses(w);
    let json = app.a11y_snapshot().to_json();
    assert!(!json.contains('\u{202e}'));
    let table = node(&app, Role::Table, "Addresses").id;
    act(&mut app, table, A11yAction::Focus);
    press(&mut app, Key::End);
    assert!(text(&app, last));
    press(&mut app, Key::Menu);
    warn(&mut app);
    press(&mut app, Key::Escape);
    assert_eq!(app.focus(), Some(table));
}

#[test]
fn a_different_network_cannot_present_signet_addresses() {
    let mut w = fixtures::normal();
    w.network = NetworkKind::Regtest;
    let app = addresses(w);
    assert!(!app.a11y_snapshot().to_json().contains("tb1p"));
    lookup_only(&app);
}

#[test]
fn all_normal_rows_fit_at_the_minimum_window_size() {
    let w = fixtures::normal();
    let count = w.issuance.addresses().count();
    let mut app = addresses(w);
    app.resize(ofw_app::MIN_SIZE, 1.0);
    let table = node(&app, Role::Table, "Addresses").bounds;
    let last = node(&app, Role::Row, &format!("Row {count}")).bounds;
    assert!(
        last.y + last.h <= table.y + table.h,
        "{last:?} outside {table:?}"
    );
}

#[test]
fn right_click_after_sort_checks_the_same_record_as_the_warning() {
    let w = fixtures::normal();
    let mut app = addresses(w.clone());
    let column = node(&app, Role::ColumnHeader, "Index").id;
    for _ in 0..2 {
        act(&mut app, column, A11yAction::Press);
    }
    let address = w.issuance.get(Chain::Change, 2).unwrap().address;
    assert!(row_has(&app, "Row 1", address));
    let row = node(&app, Role::Row, "Row 1").bounds;
    app.handle(Event::MouseDown {
        at: ofw_ui::Point::new(row.x + 10.0, row.y + row.h / 2.0),
        button: ofw_ui::MouseButton::Right,
        mods: Mods::NONE,
        clicks: 1,
    });
    warn(&mut app);
    let id = node(&app, Role::Button, COPY).id;
    let effects = app.perform_a11y(id, A11yAction::Press, None).1;
    assert!(effects.contains(&AppEffect::Clipboard(address.into())));
}

#[test]
fn payment_clears_a_pending_confirmation_and_the_old_button_cannot_copy() {
    let mut app = addresses(fixtures::normal());
    menu(&mut app, "Row 1");
    warn(&mut app);
    let id = node(&app, Role::Button, COPY).id;
    let _ = mark_paid(&mut app, 5);
    assert!(row_has(&app, "Row 6", "Used"));
    no_copy(&app.perform_a11y(id, A11yAction::Press, None).1);
    lookup_only(&app);
}
