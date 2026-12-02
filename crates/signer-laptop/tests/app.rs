//! The whole window, from the device password to the running signer, with the Frostsnap app's
//! real `UsbSerialManager` on the other end of an in-memory cable.

// This module is signer-core's in-memory serial line. These tests use part of the module.
#[allow(dead_code)]
#[path = "../../signer-core/tests/common/wire.rs"]
mod wire;

use eframe::egui::text_edit::TextEditState;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use frostsnap_coordinator::frostsnap_comms::{CoordinatorSendBody, DeviceName};
use frostsnap_coordinator::frostsnap_core::message::{
    CoordinatorRestoration, CoordinatorToDeviceMessage,
};
use frostsnap_coordinator::frostsnap_core::{DeviceId, EnterPhysicalId};
use frostsnap_coordinator::{DeviceChange, UsbSerialManager};
use signer_laptop::app::App;
use signer_laptop::ports::{self, PortInfo, Ports};
use signer_laptop::state;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use wire::{FakeSerial, SignerEnd, Wire};

const PASSWORD: &str = "device password";
const PORT: &str = "/dev/cu.usbserial-A10";
const PATIENCE: Duration = Duration::from_secs(15);
const LONG: Duration = Duration::from_secs(600);

/// The laptop's serial ports: one adapter, on the in-memory cable.
struct FakePorts(Wire);

impl Ports for FakePorts {
    type Port = SignerEnd;

    fn list(&self) -> Vec<PortInfo> {
        vec![PortInfo {
            path: PORT.into(),
            product: Some("FROST Signer".into()),
        }]
    }

    fn open(&self, path: &str) -> io::Result<SignerEnd> {
        match path {
            PORT => Ok(self.0.signer_end()),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

struct Laptop {
    _dir: tempfile::TempDir,
    path: PathBuf,
    wire: Wire,
}

impl Laptop {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state");
        Laptop {
            _dir: dir,
            path,
            wire: Wire::default(),
        }
    }

    /// A laptop with a signer on it already, which used the adapter last time.
    fn with_signer() -> Self {
        let laptop = Laptop::new();
        drop(state::create(&laptop.path, PASSWORD).unwrap());
        ports::remember(&laptop.path, PORT).unwrap();
        laptop
    }

    fn window(&self, idle_lock: Duration) -> Harness<'static, App<FakePorts>> {
        let app =
            App::new(FakePorts(self.wire.clone()), self.path.clone()).with_idle_lock(idle_lock);
        Harness::builder().with_size([640.0, 900.0]).build_ui_state(
            |ui, app: &mut App<FakePorts>| {
                app.tick(ui.ctx());
                app.show(ui);
            },
            app,
        )
    }
}

fn shows(harness: &Harness<App<FakePorts>>, text: &str) -> bool {
    harness
        .query_all_by(|node| {
            let has = |found: Option<String>| found.is_some_and(|found| found.contains(text));
            has(node.label()) || has(node.value())
        })
        .next()
        .is_some()
}

/// Runs the window, and `also` alongside it, until it shows `text`.
fn until_shows(harness: &mut Harness<App<FakePorts>>, text: &str, mut also: impl FnMut()) {
    let started = Instant::now();
    while !shows(harness, text) {
        assert!(started.elapsed() < PATIENCE, "never showed {text:?}");
        also();
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

// These step the window rather than run it until it settles: a spinner turns while unlocking.
fn type_into(harness: &mut Harness<App<FakePorts>>, label: &str, text: &str) {
    harness.get_by_label(label).click();
    harness.step();
    harness.get_by_label(label).type_text(text);
    harness.step();
}

fn click(harness: &mut Harness<App<FakePorts>>, label: &str) {
    harness.get_by_label(label).click();
    harness.step();
    harness.step();
}

fn unlock(harness: &mut Harness<App<FakePorts>>, password: &str) {
    type_into(harness, "Device password", password);
    click(harness, "Unlock");
}

#[test]
fn a_new_signer_takes_its_device_password_twice_then_its_port() {
    let laptop = Laptop::new();
    let mut harness = laptop.window(LONG);
    harness.run();
    assert!(shows(&harness, "Set up this signer"));
    assert!(shows(&harness, "isn't part of any backup"));
    type_into(&mut harness, "Choose a device password", PASSWORD);
    type_into(&mut harness, "Type it again", "something else");
    click(&mut harness, "Create signer");
    assert!(shows(&harness, "The two passwords don't match."));
    assert!(!laptop.path.exists());

    let mut harness = laptop.window(LONG);
    type_into(&mut harness, "Choose a device password", PASSWORD);
    type_into(&mut harness, "Type it again", PASSWORD);
    click(&mut harness, "Create signer");
    until_shows(&mut harness, "Choose the cable's port", || {});
    harness.run();
    assert!(shows(&harness, "This signer has no name yet."));

    click(&mut harness, &format!("{PORT} (FROST Signer)"));
    assert!(shows(
        &harness,
        "The signer is waiting for the Frostsnap app…"
    ));
    assert_eq!(ports::remembered(&laptop.path).as_deref(), Some(PORT));
}

#[test]
fn a_wrong_device_password_is_refused_plainly() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(LONG);
    harness.run();
    assert!(shows(&harness, "Unlock this signer"));
    unlock(&mut harness, "not it");
    until_shows(&mut harness, "That isn't the device password.", || {});

    unlock(&mut harness, PASSWORD);
    until_shows(&mut harness, "This signer has no name yet.", || {});
}

#[test]
fn unlocked_it_takes_up_its_port_and_the_app_finds_it() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(LONG);
    let mut app = UsbSerialManager::new(Box::new(FakeSerial::new(&laptop.wire)));
    unlock(&mut harness, PASSWORD);
    until_shows(&mut harness, "The Frostsnap app is connected", || {
        app.poll_ports();
    });
    assert!(shows(
        &harness,
        &format!("The cable is in {PORT} (FROST Signer).")
    ));
}

#[test]
fn locking_asks_for_the_device_password_again() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(LONG);
    unlock(&mut harness, PASSWORD);
    until_shows(&mut harness, "This signer has no name yet.", || {});

    click(&mut harness, "Lock");
    assert!(shows(&harness, "Unlock this signer"));
}

#[test]
fn left_alone_it_locks_itself() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(Duration::from_millis(300));
    unlock(&mut harness, PASSWORD);
    until_shows(&mut harness, "This signer has no name yet.", || {});

    until_shows(
        &mut harness,
        "The signer locked itself after a while without use.",
        || {},
    );
    assert!(shows(&harness, "Unlock this signer"));
}

/// An app that keeps sending things must not keep an unattended signer unlocked.
#[test]
fn only_the_user_keeps_it_unlocked() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(Duration::from_millis(300));
    let mut app = UsbSerialManager::new(Box::new(FakeSerial::new(&laptop.wire)));
    unlock(&mut harness, PASSWORD);
    let id = app_finds_a_signer(&mut harness, &mut app);
    let name = DeviceName::try_from("Vault").unwrap();

    until_shows(
        &mut harness,
        "The signer locked itself after a while without use.",
        || {
            app.usb_sender().update_name_preview(id, name.clone());
            app.poll_ports();
        },
    );
}

/// Locking drops a half-typed backup with every copy egui kept.
#[test]
fn locking_forgets_backup_words_half_typed() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(LONG);
    let mut app = UsbSerialManager::new(Box::new(FakeSerial::new(&laptop.wire)));
    unlock(&mut harness, PASSWORD);
    let id = app_finds_a_signer(&mut harness, &mut app);
    let restore = CoordinatorRestoration::EnterPhysicalBackup {
        enter_physical_id: EnterPhysicalId([1; 16]),
    };
    let restore = CoordinatorToDeviceMessage::Restoration(restore);
    laptop
        .wire
        .app_sends(id, CoordinatorSendBody::Core(restore));
    until_shows(&mut harness, "Restore a share from its backup", || {
        app.poll_ports();
    });
    harness.run_steps(4);
    type_into(&mut harness, "Word 1", "miss");
    let field = harness.ctx.memory(|memory| memory.focused()).unwrap();
    assert!(TextEditState::load(&harness.ctx, field).is_some());

    click(&mut harness, "Lock");
    assert!(shows(&harness, "Unlock this signer"));
    assert!(TextEditState::load(&harness.ctx, field).is_none());
}

/// Runs the window and the app until the app connects to a signer, and returns its id.
fn app_finds_a_signer(
    harness: &mut Harness<App<FakePorts>>,
    app: &mut UsbSerialManager,
) -> DeviceId {
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < PATIENCE, "the app found no signer");
        for change in app.poll_ports() {
            if let DeviceChange::Connected { id, .. } = change {
                return id;
            }
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn erased_from_the_app_a_new_signer_takes_its_place_on_the_same_cable() {
    let laptop = Laptop::with_signer();
    let mut harness = laptop.window(LONG);
    let mut app = UsbSerialManager::new(Box::new(FakeSerial::new(&laptop.wire)));
    unlock(&mut harness, PASSWORD);
    let old = app_finds_a_signer(&mut harness, &mut app);

    app.usb_sender().erase_device_data(old);
    until_shows(&mut harness, "Erase this signer?", || {
        app.poll_ports();
    });
    harness.run_steps(4);
    type_into(&mut harness, "Type “erase” to erase this signer.", "erase");
    click(&mut harness, "Erase");
    until_shows(
        &mut harness,
        "The signer is erased. Choose a device password",
        || {
            app.poll_ports();
        },
    );
    assert!(!laptop.path.exists());

    type_into(&mut harness, "Choose a device password", PASSWORD);
    type_into(&mut harness, "Type it again", PASSWORD);
    click(&mut harness, "Create signer");
    let new = app_finds_a_signer(&mut harness, &mut app);
    assert_ne!(new, old);
    assert!(
        shows(&harness, &format!("The cable is in {PORT}")),
        "the same port, without asking"
    );
}
