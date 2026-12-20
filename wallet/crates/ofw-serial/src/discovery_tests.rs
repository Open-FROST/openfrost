use super::properties::*;
use super::*;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("ofw-tty-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("class/tty")).unwrap();
        fs::create_dir_all(root.join("bus/usb")).unwrap();
        fs::create_dir_all(root.join("bus/usb-serial")).unwrap();
        Self(root)
    }

    fn device(&self, tty: &str) -> PathBuf {
        let node = self.0.join("class/tty").join(tty);
        fs::create_dir_all(&node).unwrap();
        let usb = self.0.join("devices").join(tty);
        let interface = usb.join("interface");
        let port = interface.join("port");
        fs::create_dir_all(&port).unwrap();
        symlink(self.0.join("bus/usb"), usb.join("subsystem")).unwrap();
        symlink(self.0.join("bus/usb"), interface.join("subsystem")).unwrap();
        fs::write(interface.join("bInterfaceNumber"), b"00\n").unwrap();
        symlink(self.0.join("bus/usb-serial"), port.join("subsystem")).unwrap();
        let target = if tty.starts_with("ttyACM") {
            interface
        } else {
            port
        };
        symlink(target, node.join("device")).unwrap();
        fs::write(usb.join("idVendor"), b"ABcd\n").unwrap();
        fs::write(usb.join("idProduct"), b"0007\n").unwrap();
        usb
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn linux_follows_the_device_link_to_the_usb_parent() {
    let sys = Tree::new();
    let usb = sys.device("ttyACM12");
    fs::write(usb.join("serial"), b"00123\n").unwrap();
    fs::write(usb.join("product"), "Clé USB\n").unwrap();
    sys.device("ttyUSB0");
    sys.device("ttyS0");
    let mut ports = linux::list(&sys.0).unwrap();
    ports.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(ports.len(), 2);
    let first = &ports[0];
    assert_eq!(first.path, Path::new("/dev/ttyACM12"));
    assert_eq!((first.vendor_id, first.product_id), (0xabcd, 7));
    assert_eq!(first.serial_number.as_deref(), Some("00123"));
    assert_eq!(first.product_name.as_deref(), Some("Clé USB"));
    assert_eq!(ports[1].path, Path::new("/dev/ttyUSB0"));
    assert!(ports[1].product_name.is_none() && ports[1].serial_number.is_none());
}

#[test]
fn linux_drops_bad_optional_properties_and_skips_malformed_devices() {
    let sys = Tree::new();
    let usb = sys.device("ttyUSB3");
    fs::write(usb.join("product"), vec![b'a'; 4096]).unwrap();
    fs::write(usb.join("serial"), b"hidden\0suffix\n").unwrap();
    for (i, bad) in ["12", "0x01", "0000x", "+abc", "00\n1", "0001\n\n"]
        .iter()
        .enumerate()
    {
        let path = sys.device(&format!("ttyACM{i}"));
        fs::write(path.join("idVendor"), bad).unwrap();
    }
    for bad in ["ttyACM", "ttyUSB-1", "ttyUSB0.bak", "ttyacm99"] {
        sys.device(bad);
    }
    let ports = linux::list(&sys.0).unwrap();
    assert_eq!(ports.len(), 1);
    assert_eq!(ports[0].path, Path::new("/dev/ttyUSB3"));
    assert!(ports[0].serial_number.is_none() && ports[0].product_name.is_none());
}

fn map() -> Properties {
    Properties::from([
        (CALLOUT, Property::Text("/dev/cu.usbmodem123".into())),
        (VENDOR, Property::Integer(0xabcd)),
        (PRODUCT, Property::Integer(7)),
        (NAME, Property::Text("Clé USB".into())),
        (SERIAL, Property::Text("00123".into())),
    ])
}

#[test]
fn mac_reads_typed_properties_and_keeps_the_callout_path() {
    let port = parse(&map()).unwrap();
    assert_eq!(port.path, Path::new("/dev/cu.usbmodem123"));
    assert_eq!((port.vendor_id, port.product_id), (0xabcd, 7));
    assert_eq!(port.serial_number.as_deref(), Some("00123"));
    assert_eq!(port.product_name.as_deref(), Some("Clé USB"));
}

#[test]
fn mac_refuses_non_callout_paths_bad_ids_and_unbounded_strings() {
    for path in [
        "/dev/tty.usb",
        "/dev/cu.",
        "/dev/cu.a/b",
        "/dev/cu.a\0b",
        "/dev/cu.a\n",
    ] {
        let mut props = map();
        props.insert(CALLOUT, Property::Text(path.into()));
        assert!(parse(&props).is_none());
    }
    for bad in [
        Property::Integer(-1),
        Property::Integer(65536),
        Property::Text("7".into()),
    ] {
        let mut props = map();
        props.insert(PRODUCT, bad);
        assert!(parse(&props).is_none());
    }
    let mut props = map();
    props.insert(NAME, Property::Text("a".repeat(4096)));
    props.insert(SERIAL, Property::Integer(123));
    let port = parse(&props).unwrap();
    assert!(port.product_name.is_none() && port.serial_number.is_none());
}

#[test]
fn native_enumeration_gives_distinct_ordered_callout_paths() {
    let ports = list_ports().unwrap();
    assert!(ports.windows(2).all(|pair| pair[0].path < pair[1].path));
    for port in ports {
        assert_eq!(port.path.parent(), Some(Path::new("/dev")));
    }
}

#[test]
fn linux_keeps_the_nearest_usb_identity_even_with_a_hub_above_it() {
    let sys = Tree::new();
    let usb = sys.device("ttyACM1");
    add_hub(&sys, &usb);
    fs::write(usb.join("serial"), format!("{}\n", "a".repeat(MAX_TEXT))).unwrap();
    fs::write(usb.join("product"), [0xff]).unwrap();
    let ports = linux::list(&sys.0).unwrap();
    assert_eq!(ports.len(), 1);
    assert!(!ports[0].is_known_signer());
    assert_eq!(ports[0].serial_number.as_ref().unwrap().len(), MAX_TEXT);
    assert!(ports[0].product_name.is_none());
    fs::remove_file(usb.join("idProduct")).unwrap();
    assert!(linux::list(&sys.0).unwrap().is_empty());
}

#[test]
fn linux_skips_a_disappearing_link_and_limits_the_parent_walk() {
    let sys = Tree::new();
    let usb = sys.device("ttyACM1");
    let link = sys.0.join("class/tty/ttyACM1/device");
    fs::remove_file(&link).unwrap();
    assert!(linux::list(&sys.0).unwrap().is_empty());
    let mut deep = usb;
    for _ in 0..MAX_PARENTS {
        deep.push("x");
        fs::create_dir(&deep).unwrap();
        symlink(sys.0.join("bus/usb-serial"), deep.join("subsystem")).unwrap();
    }
    symlink(deep, link).unwrap();
    assert!(linux::list(&sys.0).unwrap().is_empty());
}

#[test]
fn mac_enforces_byte_limits_and_requires_both_numeric_ids() {
    let mut props = map();
    props.insert(NAME, Property::Text("é".repeat(MAX_TEXT)));
    props.insert(SERIAL, Property::Text("a".repeat(MAX_TEXT)));
    let info = parse(&props).unwrap();
    assert!(info.product_name.is_none());
    assert_eq!(info.serial_number.unwrap().len(), MAX_TEXT);
    props.remove(VENDOR);
    assert!(parse(&props).is_none());
    props.insert(VENDOR, Property::Integer(i64::from(u16::MAX)));
    props.insert(
        CALLOUT,
        Property::Text(format!("/dev/cu.{}", "z".repeat(MAX_TEXT))),
    );
    assert!(parse(&props).is_none());
}

fn add_hub(sys: &Tree, usb: &Path) {
    let hub = usb.parent().unwrap();
    symlink(sys.0.join("bus/usb"), hub.join("subsystem")).unwrap();
    fs::write(hub.join("idVendor"), b"303a\n").unwrap();
    fs::write(hub.join("idProduct"), b"1001\n").unwrap();
}

#[test]
fn linux_never_uses_hub_ids_when_all_child_attributes_vanish() {
    let sys = Tree::new();
    let usb = sys.device("ttyUSB0");
    add_hub(&sys, &usb);
    fs::remove_file(usb.join("idVendor")).unwrap();
    fs::remove_file(usb.join("idProduct")).unwrap();
    assert!(linux::list(&sys.0).unwrap().is_empty());
}

#[test]
fn linux_stops_when_the_child_disappears_after_resolution() {
    let sys = Tree::new();
    let tty = "ttyACM1";
    let usb = sys.device(tty);
    add_hub(&sys, &usb);
    let root = fs::canonicalize(&sys.0).unwrap();
    let device = fs::canonicalize(root.join("class/tty/ttyACM1/device")).unwrap();
    fs::remove_dir_all(usb).unwrap();
    let error = linux::describe(&root, &device, tty).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(linux::list(&sys.0).unwrap().is_empty());
}

#[test]
fn linux_stops_at_a_direct_usb_device_even_without_an_interface() {
    let sys = Tree::new();
    let usb = sys.device("ttyACM1");
    add_hub(&sys, &usb);
    let link = sys.0.join("class/tty/ttyACM1/device");
    fs::remove_file(&link).unwrap();
    symlink(&usb, link).unwrap();
    assert_eq!(linux::list(&sys.0).unwrap()[0].vendor_id, 0xabcd);
    fs::remove_file(usb.join("idVendor")).unwrap();
    fs::remove_file(usb.join("idProduct")).unwrap();
    assert!(linux::list(&sys.0).unwrap().is_empty());
}

#[test]
fn linux_scan_discards_partial_results_on_directory_errors() {
    let sys = Tree::new();
    sys.device("ttyUSB0");
    let root = fs::canonicalize(&sys.0).unwrap();
    for errno in [libc::EIO, libc::ENOENT, libc::EACCES] {
        let entries = fs::read_dir(root.join("class/tty")).unwrap();
        let failure = Err(std::io::Error::from_raw_os_error(errno));
        let result = linux::scan(&root, entries.chain([failure]));
        assert!(
            matches!(&result, Err(Error::Io(e)) if e.raw_os_error() == Some(errno)),
            "{result:?}"
        );
    }
}

#[test]
fn linux_scan_skips_a_vanished_device_but_reports_a_broken_usb_directory() {
    let sys = Tree::new();
    sys.device("ttyUSB0");
    let bad = sys.device("ttyUSB1");
    let link = bad.join("subsystem");
    fs::remove_file(&link).unwrap();
    assert_eq!(linux::list(&sys.0).unwrap().len(), 1);
    symlink("subsystem", &link).unwrap();
    assert!(
        matches!(linux::list(&sys.0), Err(Error::Io(e)) if e.raw_os_error() == Some(libc::ELOOP))
    );
}

#[test]
fn linux_scan_reports_attribute_io_errors() {
    let sys = Tree::new();
    let vendor = sys.device("ttyACM0").join("idVendor");
    fs::remove_file(&vendor).unwrap();
    fs::create_dir(vendor).unwrap();
    assert!(matches!(linux::list(&sys.0), Err(Error::Io(_))));
}

#[test]
fn linux_scan_counts_even_non_serial_entries_toward_the_limit() {
    let sys = Tree::new();
    let repeated =
        std::iter::repeat_with(|| fs::read_dir(sys.0.join("bus")).unwrap().next().unwrap());
    assert!(matches!(
        linux::scan(&sys.0, repeated),
        Err(Error::ScanLimit)
    ));
}
