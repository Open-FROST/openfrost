//! Serial ports: which ones the picker lists, the link over one, and the port each signer used
//! last.

use serialport::{SerialPort, SerialPortInfo, SerialPortType, TTYPort, UsbPortInfo};
use signer_core::transport::Transport;
use signer_laptop::ports::{remember, remembered, usb_ports, PortInfo, SerialLink};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn usb(path: &str, product: Option<&str>) -> SerialPortInfo {
    SerialPortInfo {
        port_name: path.into(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: 0x0403,
            pid: 0x6001,
            serial_number: None,
            manufacturer: None,
            product: product.map(Into::into),
        }),
    }
}

fn other(path: &str, port_type: SerialPortType) -> SerialPortInfo {
    SerialPortInfo {
        port_name: path.into(),
        port_type,
    }
}

#[test]
fn lists_usb_ports_with_their_product_strings() {
    let found = vec![
        usb("/dev/ttyUSB1", Some("USB Serial")),
        other("/dev/ttyS0", SerialPortType::PciPort),
        usb("/dev/ttyUSB0", Some("FROST Signer")),
        other("/dev/rfcomm0", SerialPortType::BluetoothPort),
        usb("/dev/ttyACM0", None),
    ];
    let listed = usb_ports(found);
    let port = |path: &str, product: Option<&str>| PortInfo {
        path: path.into(),
        product: product.map(Into::into),
    };
    assert_eq!(
        listed,
        [
            port("/dev/ttyACM0", None),
            port("/dev/ttyUSB0", Some("FROST Signer")),
            port("/dev/ttyUSB1", Some("USB Serial")),
        ]
    );
}

#[test]
fn on_macos_only_the_call_out_twin_is_listed() {
    let found = vec![
        usb("/dev/tty.usbserial-A10", Some("FROST Signer")),
        usb("/dev/cu.usbserial-A10", Some("FROST Signer")),
        usb("/dev/tty.usbserial-B22", None),
    ];
    let paths: Vec<String> = usb_ports(found).into_iter().map(|p| p.path).collect();
    assert_eq!(paths, ["/dev/cu.usbserial-A10", "/dev/tty.usbserial-B22"]);
}

#[test]
fn remembers_the_last_port_per_state_directory() {
    let dir = tempfile::tempdir().unwrap();
    let (vault, spare) = (dir.path().join("vault"), dir.path().join("spare"));
    assert_eq!(remembered(&vault), None);

    remember(&vault, "/dev/cu.usbserial-A10").unwrap();
    remember(&vault, "/dev/cu.usbserial-B22").unwrap();
    assert_eq!(remembered(&vault).as_deref(), Some("/dev/cu.usbserial-B22"));
    assert_eq!(remembered(&spare), None);
    assert!(
        dir.path().join("vault.port").exists(),
        "beside the state directory"
    );
}

#[test]
fn a_serial_link_carries_bytes_both_ways_and_times_out_quietly() {
    let (ours, mut theirs) = TTYPort::pair().unwrap();
    theirs.set_timeout(Duration::from_secs(1)).unwrap();
    let mut link = SerialLink::new(Box::new(ours));
    let mut buf = [0u8; 16];

    let started = Instant::now();
    assert_eq!(link.read(&mut buf, Duration::from_millis(30)).unwrap(), 0);
    assert!(started.elapsed() >= Duration::from_millis(25));

    theirs.write_all(b"magic").unwrap();
    let mut got: Vec<u8> = vec![];
    while got.len() < 5 {
        let n = link.read(&mut buf, Duration::from_secs(1)).unwrap();
        assert_ne!(n, 0, "timed out with {got:?}");
        got.extend(&buf[..n]);
    }
    assert_eq!(got, b"magic");

    link.write_all(b"reply").unwrap();
    let mut got = [0u8; 5];
    theirs.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"reply");
}
