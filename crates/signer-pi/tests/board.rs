use signer_core::storage::{OpenError, StateDir};
use signer_pi::board::{binding, Board, RaspberryPi};
use std::io;
use std::path::Path;

struct FakeBoard(&'static str);

impl Board for FakeBoard {
    fn serial(&self) -> io::Result<String> {
        Ok(self.0.into())
    }
}

const CPUINFO: &str = "processor\t: 0\nBogoMIPS\t: 38.40\n\nHardware\t: BCM2835\n\
Revision\t: 902120\nSerial\t\t: 00000000C0FFEE42\nModel\t\t: Raspberry Pi Zero 2 W Rev 1.0\n";

fn write(dir: &Path, name: &str, contents: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn reads_the_serial_from_the_device_tree() {
    let dir = tempfile::tempdir().unwrap();
    let tree = write(dir.path(), "serial-number", b"00000000c0ffee42\0");
    let cpuinfo = write(dir.path(), "cpuinfo", b"Serial : 00000000deadbeef\n");
    let pi = RaspberryPi::at(&tree, &cpuinfo);
    assert_eq!(pi.serial().unwrap(), "00000000c0ffee42");
}

#[test]
fn falls_back_to_cpuinfo() {
    let dir = tempfile::tempdir().unwrap();
    let cpuinfo = write(dir.path(), "cpuinfo", CPUINFO.as_bytes());
    let pi = RaspberryPi::at(&dir.path().join("no-such-file"), &cpuinfo);
    assert_eq!(pi.serial().unwrap(), "00000000c0ffee42");
}

/// A board with no serial, or a made-up one, can't bind a signer's state.
#[test]
fn refuses_a_missing_or_blank_serial() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let blank = [
        "Serial\t\t: 0000000000000000\n",
        "Hardware : BCM2835\n",
        "Serial : \n",
        "Serial : not-hex!\n",
    ];
    for cpuinfo in blank {
        let cpuinfo = write(dir.path(), "cpuinfo", cpuinfo.as_bytes());
        assert!(
            RaspberryPi::at(&missing, &cpuinfo).serial().is_err(),
            "{cpuinfo:?}"
        );
    }
    assert!(RaspberryPi::at(&missing, &missing).serial().is_err());
}

#[test]
fn state_from_another_serial_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signer");
    let ours = binding(&FakeBoard("00000000c0ffee42")).unwrap();
    drop(StateDir::create_bound(&path, "pw", &ours).unwrap());

    let theirs = binding(&FakeBoard("00000000c0ffee43")).unwrap();
    assert!(matches!(
        StateDir::open_bound(&path, "pw", &theirs),
        Err(OpenError::OtherBoard)
    ));
    assert!(StateDir::open_bound(&path, "pw", &ours).is_ok());
}

/// The same board, with its serial read in either case, gives the same binding.
#[test]
fn binding_ignores_case() {
    assert_eq!(
        binding(&FakeBoard("00000000C0FFEE42")).unwrap(),
        binding(&FakeBoard("00000000c0ffee42")).unwrap()
    );
}

#[test]
fn a_blank_device_tree_serial_falls_back_to_cpuinfo() {
    let dir = tempfile::tempdir().unwrap();
    let tree = write(dir.path(), "serial-number", b"\0");
    let cpuinfo = write(dir.path(), "cpuinfo", CPUINFO.as_bytes());
    assert_eq!(
        RaspberryPi::at(&tree, &cpuinfo).serial().unwrap(),
        "00000000c0ffee42"
    );
}
