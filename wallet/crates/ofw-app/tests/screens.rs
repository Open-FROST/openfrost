#![forbid(unsafe_code)]

#[path = "support/canonical.rs"]
mod canonical;
use std::path::Path;

use ofw_app::{fixtures, wallet, WalletSnapshot, MIN_SIZE, WINDOW_SIZE};
use ofw_raster::encode_png;
use ofw_ui::{App, Event, Key, Mods, Role, Size};

const SCREENS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/screens");
const VIEWS: [&str; 7] = [
    "Transactions",
    "Send",
    "Receive",
    "Addresses",
    "Coins",
    "Signers",
    "Settings",
];

#[path = "support/matrix.rs"]
mod matrix;

fn assert_png(app: &mut App, name: &str, size: Size) {
    let normal = if name.starts_with("large-") { 2.0 } else { 1.0 };
    let other = if normal == 1.0 {
        "-text200"
    } else {
        "-text100"
    };
    for (scale, tag) in [(normal, ""), (3.0 - normal, other)] {
        for reduced in [false, true] {
            app.set_theme(
                ofw_ui::Theme::light()
                    .with_text_scale(scale)
                    .with_reduced_motion(reduced),
            );
            for (suffix, backing) in [("1x", 1.0), ("2x", 2.0)] {
                app.resize(size, backing);
                let separate = name == "settings-display" && reduced;
                let motion = if separate { "-reduced" } else { "" };
                let file = format!("{name}{tag}{motion}@{suffix}.png");
                matrix::check(app, name, size);
                compare(app, &file, !reduced || separate);
            }
        }
    }
    app.set_theme(ofw_ui::Theme::light().with_text_scale(normal));
}

fn compare(app: &mut App, file: &str, baseline: bool) {
    let actual = encode_png(app.render());
    let path = Path::new(SCREENS).join(file);
    let update = baseline && std::env::var("UPDATE_SCREENS").as_deref() == Ok("1");
    if update {
        std::fs::create_dir_all(SCREENS).expect("create screens directory");
        std::fs::write(&path, &actual).expect("write wallet screen");
    }
    assert_tree(app, &path.with_extension("json"), update);
    let expected = std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    assert!(actual == expected, "screen differs at {}", path.display());
}

fn key(app: &mut App, key: Key) {
    for down in [true, false] {
        app.handle(Event::Key {
            key,
            mods: Mods::NONE,
            down,
        });
    }
}

fn screens(fixture: &str, snapshot: fn() -> WalletSnapshot) {
    for (width, size) in [("standard", WINDOW_SIZE), ("narrow", MIN_SIZE)] {
        let mut app = wallet(snapshot());
        app.resize(size, 1.0);
        for title in VIEWS {
            key(&mut app, Key::Enter);
            let snap = app.a11y_snapshot();
            assert!(snap
                .nodes
                .iter()
                .any(|n| n.role == Role::Main && n.name == title));
            let name = format!("{fixture}-{width}-{}", title.to_ascii_lowercase());
            assert_png(&mut app, &name, size);
            key(&mut app, Key::Down);
        }
    }
}

#[test]
fn normal() {
    screens("normal", fixtures::normal);
}

#[test]
fn empty() {
    screens("empty", fixtures::empty);
}

#[test]
fn hostile() {
    screens("hostile", fixtures::hostile);
}

fn activate(app: &mut App, role: Role, name: &str) {
    let id = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == role && n.name == name)
        .unwrap()
        .id;
    assert_eq!(
        app.perform_a11y(id, ofw_ui::A11yAction::Press, None).0,
        ofw_ui::A11yResult::Handled
    );
}

#[test]
fn payment() {
    for (name, size) in [("standard", WINDOW_SIZE), ("narrow", MIN_SIZE)] {
        let w = fixtures::normal();
        let index = w.issuance.highest_issued(ofw_app::Chain::Receive).unwrap();
        let mut app = wallet(w);
        app.resize(size, 1.0);
        activate(&mut app, Role::Button, "Receive");
        activate(&mut app, Role::Row, "Row 1");
        assert_png(&mut app, &format!("normal-{name}-request"), size);
        let _ = ofw_app::mark_paid(&mut app, index);
        assert_png(&mut app, &format!("normal-{name}-paid"), size);
    }
}

#[test]
fn lookup_warning() {
    let mut app = wallet(fixtures::normal());
    for k in [
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Enter,
        Key::Tab,
        Key::Tab,
        Key::Tab,
        Key::Menu,
        Key::Enter,
    ] {
        key(&mut app, k);
    }
    assert!(app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.role == Role::AlertDialog));
    assert_png(&mut app, "normal-narrow-copy-warning", MIN_SIZE);
}

#[test]
fn double_text() {
    let mut app = wallet(fixtures::normal());
    app.set_theme(ofw_ui::Theme::light().with_text_scale(2.0));
    for title in [
        "Transactions",
        "Coins, 1 needs a label",
        "Addresses",
        "Receive",
    ] {
        activate(&mut app, Role::Button, title);
        assert_png(
            &mut app,
            &format!("large-{}", title.split(',').next().unwrap().to_lowercase()),
            MIN_SIZE,
        );
    }
    activate(&mut app, Role::Row, "Row 1");
    assert_png(&mut app, "large-request", MIN_SIZE);
}
#[test]
fn reduced_motion() {
    let mut app = wallet(fixtures::hostile());
    app.set_theme(ofw_ui::Theme::light().with_reduced_motion(true));
    activate(&mut app, Role::Button, "Coins, 1 needs a label");
    assert_png(&mut app, "reduced-coins", MIN_SIZE);
}

fn assert_tree(app: &App, path: &Path, update: bool) {
    let tree = canonical::canonical(app.a11y_snapshot());
    if update {
        std::fs::write(path, &tree).unwrap();
    }
    let expected =
        std::fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    assert!(tree == expected, "tree differs at {}", path.display());
}

#[test]
fn inspection_and_width_dialogs() {
    let mut app = wallet(fixtures::hostile());
    activate(&mut app, Role::Button, "Name");
    assert_png(&mut app, "hostile-name", MIN_SIZE);
    activate(&mut app, Role::Button, "Code points");
    assert_png(&mut app, "hostile-points", MIN_SIZE);
    let mut app = wallet(fixtures::normal());
    for k in [Key::Tab, Key::Tab, Key::Menu] {
        key(&mut app, k);
    }
    assert_png(&mut app, "normal-width", MIN_SIZE);
    let mut app = wallet(fixtures::normal());
    app.set_theme(ofw_ui::Theme::light().with_text_scale(2.0));
    activate(&mut app, Role::Button, "Coins, 1 needs a label");
    let table = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == Role::Table)
        .unwrap();
    app.perform_a11y(table.id, ofw_ui::A11yAction::Focus, None);
    key(&mut app, Key::Space);
    activate(&mut app, Role::Button, "Freeze");
    assert_png(&mut app, "large-frozen", MIN_SIZE);
    activate(&mut app, Role::Button, "ID");
    assert_png(&mut app, "large-outpoint", MIN_SIZE);
}

#[test]
fn status_details_and_address_lookup() {
    let mut app = wallet(fixtures::normal());
    activate(&mut app, Role::StatusBar, "Wallet status");
    assert_png(&mut app, "normal-status", MIN_SIZE);
    activate(&mut app, Role::Button, "Signer 1");
    assert_png(&mut app, "normal-signer", MIN_SIZE);
    key(&mut app, Key::Escape);
    activate(&mut app, Role::StatusBar, "Wallet status");
    activate(&mut app, Role::Button, "Backend");
    assert_png(&mut app, "normal-backend", MIN_SIZE);
    key(&mut app, Key::Escape);
    activate(&mut app, Role::Button, "Addresses");
    let id = app
        .a11y_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.role == Role::Row && n.name == "Row 1")
        .unwrap()
        .id;
    app.perform_a11y(id, ofw_ui::A11yAction::ShowMenu, None);
    activate(&mut app, Role::MenuItem, "Inspect address");
    assert_png(&mut app, "normal-inspect-address", MIN_SIZE);
}

#[path = "support/signer_screens.rs"]
mod signer_screens;

#[path = "support/send_screens.rs"]
mod send_screens;

#[path = "support/settings_screens.rs"]
mod settings_screens;
