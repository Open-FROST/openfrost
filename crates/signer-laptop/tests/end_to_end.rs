//! The laptop signer's session, on its own thread and its cable, against the Frostsnap app's real
//! `UsbSerialManager` over an in-memory serial line. The user answers through the same
//! [`Prompts`] the window draws.

// This module is signer-core's in-memory serial line. These tests use part of the module.
#[allow(dead_code)]
#[path = "../../signer-core/tests/common/wire.rs"]
mod wire;

use frostsnap_coordinator::frostsnap_comms::DeviceName;
use frostsnap_coordinator::frostsnap_core::DeviceId;
use frostsnap_coordinator::signer_identity::SignerIdentity;
use frostsnap_coordinator::{DeviceChange, UsbSerialManager};
use signer_core::ui::Answer;
use signer_laptop::cable::{Cable, Socket};
use signer_laptop::engine::{Ended, Engine};
use signer_laptop::prompts::{Prompts, Screen};
use signer_laptop::state;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use wire::{FakeSerial, SignerEnd, Wire};

const PASSWORD: &str = "device password";
const PATIENCE: Duration = Duration::from_secs(10);

struct Laptop {
    _dir: tempfile::TempDir,
    path: PathBuf,
    engine: Engine,
    prompts: Prompts,
}

impl Laptop {
    /// A new signer, unlocked, on a cable plugged into the wire.
    fn start(wire: &Wire) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state");
        let opened = state::create(&path, PASSWORD).unwrap();
        let prompts = Prompts::new(|| {});
        let engine = run_on(wire, opened.signer, &prompts);
        Laptop {
            _dir: dir,
            path,
            engine,
            prompts,
        }
    }

    fn id(&self) -> DeviceId {
        self.engine.device_id()
    }

    /// Waits for the session to put up a screen, and returns its number.
    fn until_shown(&self, wanted: impl Fn(&Screen) -> bool) -> u64 {
        eventually(|| wanted(&self.prompts.shown().screen));
        self.prompts.shown().number
    }
}

/// Waits for `done`, which another thread makes true.
fn eventually(done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < PATIENCE, "gave up waiting");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run_on(wire: &Wire, signer: signer_core::signer::Signer, prompts: &Prompts) -> Engine {
    let (cable, socket): (Cable<SignerEnd>, Socket<SignerEnd>) = Cable::new(|| {});
    socket.plug(wire.signer_end());
    Engine::start(cable, signer, prompts.clone(), || {})
}

/// Runs the app until it reports a change `wanted` matches, and returns everything it reported.
fn app_until(
    manager: &mut UsbSerialManager,
    wanted: impl Fn(&DeviceChange) -> bool,
) -> Vec<DeviceChange> {
    let started = Instant::now();
    let mut changes = vec![];
    while !changes.iter().any(&wanted) {
        assert!(started.elapsed() < PATIENCE, "the app saw only {changes:?}");
        changes.extend(manager.poll_ports());
        std::thread::sleep(Duration::from_millis(2));
    }
    changes
}

fn connected(id: DeviceId) -> impl Fn(&DeviceChange) -> bool {
    move |change| matches!(change, DeviceChange::Connected { id: c, .. } if *c == id)
}

fn disconnected(id: DeviceId) -> impl Fn(&DeviceChange) -> bool {
    move |change| matches!(change, DeviceChange::Disconnected { id: c } if *c == id)
}

fn app(wire: &Wire) -> UsbSerialManager {
    UsbSerialManager::new(Box::new(FakeSerial::new(wire)))
}

#[test]
fn the_app_finds_the_laptop_signer_and_its_name_preview_shows() {
    let wire = Wire::default();
    let laptop = Laptop::start(&wire);
    let mut manager = app(&wire);

    let changes = app_until(&mut manager, |c| {
        matches!(c, DeviceChange::NeedsName { .. })
    });
    let identity = changes.iter().find_map(|change| match change {
        DeviceChange::Connected { identity, .. } => Some(identity.clone()),
        _ => None,
    });
    let Some(SignerIdentity::ThirdParty(announcement)) = identity else {
        panic!("not announced as a third-party signer: {changes:?}");
    };
    assert_eq!(
        (announcement.maker.as_str(), announcement.model.as_str()),
        ("OpenFROST", "Laptop Signer")
    );
    eventually(|| laptop.engine.status().connected);

    let usb = manager.usb_sender();
    usb.update_name_preview(laptop.id(), DeviceName::try_from("Vault").unwrap());
    manager.poll_ports();
    laptop.until_shown(|screen| *screen == Screen::NamePreview("Vault".into()));
}

#[test]
fn erasing_waits_for_the_user_on_the_laptop() {
    let wire = Wire::default();
    let laptop = Laptop::start(&wire);
    let mut manager = app(&wire);
    let id = laptop.id();
    app_until(&mut manager, connected(id));

    manager.usb_sender().erase_device_data(id);
    manager.poll_ports();
    let number = laptop.until_shown(|screen| *screen == Screen::ConfirmErase);
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        laptop.path.exists(),
        "nothing erased before the user says so"
    );
    assert!(!laptop.engine.has_ended());

    assert!(laptop.prompts.answer(number, Answer::Confirm));
    app_until(&mut manager, disconnected(id));
    let Laptop {
        engine, path, _dir, ..
    } = laptop;
    assert!(matches!(engine.stop(), Ok(Ended::Erased)));
    assert!(!path.exists());
}

#[test]
fn a_cancel_from_the_app_takes_the_prompt_down() {
    let wire = Wire::default();
    let laptop = Laptop::start(&wire);
    let mut manager = app(&wire);
    let id = laptop.id();
    app_until(&mut manager, connected(id));
    manager.usb_sender().erase_device_data(id);
    manager.poll_ports();
    laptop.until_shown(|screen| *screen == Screen::ConfirmErase);

    manager.usb_sender().send_cancel(id);
    manager.poll_ports();
    laptop.until_shown(|screen| *screen == Screen::Home);
    assert!(laptop.path.exists());
}

/// A serial adapter stays plugged in while the signer locks, so the app never sees its port go.
/// The cable's reset signal tells it to start over, and the unlocked signer is found again.
#[test]
fn the_app_finds_the_signer_again_after_it_locks_and_unlocks() {
    let wire = Wire::default();
    let laptop = Laptop::start(&wire);
    let mut manager = app(&wire);
    let id = laptop.id();
    app_until(&mut manager, connected(id));
    manager.accept_device_name(id, "Vault".into());

    let Laptop {
        engine,
        path,
        prompts,
        _dir,
    } = laptop;
    assert!(matches!(engine.stop(), Ok(Ended::Stopped)));
    app_until(&mut manager, disconnected(id));

    let opened = state::unlock(&path, PASSWORD).unwrap();
    let engine = run_on(&wire, opened.signer, &prompts);
    app_until(&mut manager, connected(id));
    assert_eq!(engine.device_id(), id);
}
