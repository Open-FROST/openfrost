use super::*;
use ofw_app::{Chain, NetworkKind, MIN_SIZE};
use ofw_qr::scan::{read, Frame};
use ofw_ui::AppEffect;

const LABEL: &str = "Studio rent";
const COPY: &str = "Copy full receiving address";
const GROUPS: &str = "Read as character groups";

fn receive(w: WalletSnapshot) -> App {
    let mut app = wallet(w);
    open(&mut app, "Receive");
    app
}

fn enter(app: &mut App, label: &str) {
    let id = node(app, Role::TextField, "Payment label").id;
    act(app, id, A11yAction::Focus);
    app.handle(Event::Text(label.into()));
    check(app);
}

fn absent(app: &App) {
    let tree = app.a11y_snapshot();
    assert!(!tree
        .nodes
        .iter()
        .any(|n| n.role == Role::Image || n.name == COPY));
    assert!(!tree.to_json().contains("bitcoin:"));
}

fn image(app: &App, address: &str) -> A11yNode {
    let name = format!(
        "Payment QR code for {}…{}",
        &address[..10],
        &address[address.len() - 8..]
    );
    node(app, Role::Image, &name)
}

fn scan(app: &mut App, address: &str, scale: f32) {
    app.resize(MIN_SIZE, scale);
    check(app);
    let rect = image(app, address).bounds.to_device(scale);
    assert_eq!(rect.w, rect.h);
    let side = rect.w as usize;
    let mut pixels = Vec::new();
    let canvas = app.render();
    for y in 0..side {
        for x in 0..side {
            let pixel = canvas.pixel(rect.x as u32 + x as u32, rect.y as u32 + y as u32) as u8;
            assert!(pixel == 0 || pixel == u8::MAX);
            pixels.push(pixel);
        }
    }
    let frame = Frame::new(&pixels, side, side, side).unwrap();
    assert_eq!(read(&frame), [format!("bitcoin:{address}").into_bytes()]);
}

#[test]
fn label_first_even_for_recent_labels_then_only_the_address_in_the_code() {
    let mut w = fixtures::normal();
    let mut app = receive(w.clone());
    let address = w.issuance.open(LABEL).unwrap().address;
    let field = node(&app, Role::TextField, "Payment label");
    assert!(field.states.contains(States::REQUIRED));
    absent(&app);
    open(&mut app, "Create request");
    assert!(node(&app, Role::TextField, "Payment label")
        .states
        .contains(States::INVALID));
    assert!(app.take_a11y_events().iter().any(|e|matches!(e,ofw_ui::A11yEvent::Announcement(a) if a.text.starts_with("Enter a visible label"))));
    open(&mut app, "Use 6 · Studio rent");
    assert!(text(&app, LABEL));
    assert!(!app
        .a11y_snapshot()
        .to_json()
        .contains("Enter a visible label"));
    absent(&app);
    assert!(!app.a11y_snapshot().to_json().contains("tb1p"));
    open(&mut app, "Create request");
    assert!(text(&app, "Use this address for one payment."));
    for scale in [1.0, 1.5, 2.0] {
        scan(&mut app, address, scale);
    }
}

#[test]
fn keyboard_can_create_copy_read_and_start_another_request() {
    let mut w = fixtures::empty();
    let mut app = wallet(w.clone());
    let address = w.issuance.open(LABEL).unwrap().address;
    for key in [Key::Down, Key::Down, Key::Enter, Key::Tab, Key::Tab] {
        press(&mut app, key);
    }
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::TextField, "Payment label").id)
    );
    app.handle(Event::Text(LABEL.into()));
    press(&mut app, Key::Tab);
    press(&mut app, Key::Enter);
    assert_eq!(app.focus(), Some(node(&app, Role::Button, COPY).id));
    let effects = enter_key(&mut app);
    assert!(effects.contains(&AppEffect::Clipboard(address.into())));
    press(&mut app, Key::Tab);
    assert_eq!(app.focus(), Some(node(&app, Role::Button, GROUPS).id));
    read_groups(&mut app, address);
    press(&mut app, Key::Tab);
    press(&mut app, Key::Enter);
    absent(&app);
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::TextField, "Payment label").id)
    );
}

pub(super) fn enter_key(app: &mut App) -> Vec<AppEffect> {
    let effects = app.handle(Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: true,
    });
    app.handle(Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: false,
    });
    check(app);
    effects
}

fn read_groups(app: &mut App, address: &str) {
    let address_node = node(app, Role::Text, "Receiving address");
    let info = address_node.text.unwrap();
    assert_eq!(info.value, address);
    assert_eq!(info.char_bounds.len(), address.len());
    let groups: Vec<_> = address
        .as_bytes()
        .chunks(4)
        .map(|v| std::str::from_utf8(v).unwrap())
        .collect();
    let effects = enter_key(app);
    assert!(effects
        .iter()
        .any(|e| matches!(e,AppEffect::Announce(a) if a.text == groups.join(" "))));
}

#[test]
fn only_the_chosen_open_request_is_reopened() {
    let mut w = fixtures::normal();
    let mut app = receive(w.clone());
    let first = w.issuance.open_requests().next().unwrap().address;
    let second = w.issuance.open("Project deposit").unwrap().address;
    enter(&mut app, "Project deposit");
    open(&mut app, "Create request");
    image(&app, second);
    open(&mut app, "Transactions");
    open(&mut app, "Receive");
    absent(&app);
    let table = node(&app, Role::Table, "Open requests").id;
    act(&mut app, table, A11yAction::Focus);
    press(&mut app, Key::Down);
    press(&mut app, Key::Enter);
    image(&app, first);
    open(&mut app, "New request");
    let row = node(&app, Role::Row, "Row 1").id;
    act(&mut app, row, A11yAction::Press);
    image(&app, second);
}

#[test]
fn labels_stay_untrusted_on_every_request_screen() {
    let mut app = receive(fixtures::hostile());
    assert!(!app.a11y_snapshot().to_json().contains('\u{202e}'));
    let row = node(&app, Role::Row, "Row 1").id;
    act(&mut app, row, A11yAction::Press);
    let json = app.a11y_snapshot().to_json();
    assert!(json.contains("Workshop"));
    assert!(!json.contains('\u{202e}'));
}

#[test]
fn signet_fixtures_are_unavailable_on_a_different_network() {
    let mut w = fixtures::normal();
    w.network = NetworkKind::Mainnet;
    let app = receive(w);
    absent(&app);
    assert!(!app.a11y_snapshot().to_json().contains("Create request"));
}

#[test]
fn correcting_the_label_in_place_clears_the_error_before_submission() {
    let mut app = receive(fixtures::empty());
    open(&mut app, "Create request");
    let id = node(&app, Role::TextField, "Payment label").id;
    assert_eq!(app.focus(), Some(id));
    assert!(app.take_a11y_events().iter().any(|e|matches!(e,ofw_ui::A11yEvent::Announcement(a) if a.text.starts_with("Enter a visible label"))));
    app.handle(Event::Text(LABEL.into()));
    let field = node(&app, Role::TextField, "Payment label");
    assert_eq!(field.id, id);
    assert!(!field.states.contains(States::INVALID));
    assert!(!app
        .a11y_snapshot()
        .to_json()
        .contains("Enter a visible label"));
    absent(&app);
}

#[path = "payments.rs"]
mod payments;

#[path = "validation.rs"]
mod validation;

#[path = "request_layout.rs"]
mod request_layout;
