//! The desktop signer's session over a real pseudo-terminal, driven by the real
//! `UsbSerialManager`.
//!
//! The app opens serial ports with the `serialport` library, which can't open a pseudo-terminal
//! on macOS ("Not a typewriter"). So the app's end here opens the pty's path as a plain file,
//! the one thing a dev-only hook in the app would have to do too.

mod tty_port;

use frostsnap_coordinator::frostsnap_core::DeviceId;
use frostsnap_coordinator::signer_identity::SignerIdentity;
use frostsnap_coordinator::{
    DeviceChange, PortDesc, PortOpenError, Serial, SerialPort, UsbSerialManager,
};
use signer_core::flows::Flows;
use signer_core::identity;
use signer_core::session::Session;
use signer_core::signer::Signer;
use signer_core::storage::StateDir;
use signer_desktop::pty::Pty;
use signer_desktop::terminal_ui::{Lines, TerminalUi};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The host's serial ports, as the app sees them: the pty, with the signer's USB identity.
struct PtyPorts(PathBuf);

impl Serial for PtyPorts {
    fn available_ports(&self) -> Vec<PortDesc> {
        vec![PortDesc {
            id: self.0.to_string_lossy().into_owned(),
            vid: 0x1209,
            pid: 0x0001,
            product: Some(identity::USB_PRODUCT.into()),
        }]
    }

    fn open_device_port(&self, id: &str, _: u32) -> Result<SerialPort, PortOpenError> {
        let port = tty_port::TtyPort::open(id).map_err(|e| PortOpenError::Other(Box::new(e)))?;
        Ok(Box::new(port))
    }
}

fn saw(changes: &[DeviceChange], id: DeviceId) -> (Option<SignerIdentity>, bool) {
    let identity = changes.iter().find_map(|change| match change {
        DeviceChange::Connected {
            id: c, identity, ..
        } if *c == id => Some(identity.clone()),
        _ => None,
    });
    let asked_for_name = changes
        .iter()
        .any(|change| matches!(change, DeviceChange::NeedsName { id: n } if *n == id));
    (identity, asked_for_name)
}

#[test]
fn completes_the_handshake_with_the_app_over_a_pty() {
    let pty = Pty::open().unwrap();
    let ports = PtyPorts(pty.path().to_path_buf());
    let dir = tempfile::tempdir().unwrap();
    let state = StateDir::create(&dir.path().join("signer"), "device password").unwrap();
    let (_typing, lines) = Lines::channel();
    let ui = TerminalUi::new(lines, std::io::sink());
    let flows = Flows::new(Signer::open(state).unwrap(), ui);
    let mut session = Session::new(pty, flows, identity::announcement());
    let id = session.device_id();
    let mut manager = UsbSerialManager::new(Box::new(ports));

    let started = Instant::now();
    let mut changes = vec![];
    while !saw(&changes, id).1 && started.elapsed() < Duration::from_secs(10) {
        changes.extend(manager.poll_ports());
        session.step().unwrap();
    }

    let (identity, asked_for_name) = saw(&changes, id);
    assert!(asked_for_name, "{changes:?}");
    assert_eq!(
        identity,
        Some(SignerIdentity::ThirdParty(
            signer_core::identity::announcement()
        ))
    );
}
