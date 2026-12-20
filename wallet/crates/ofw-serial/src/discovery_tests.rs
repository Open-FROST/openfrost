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
        Self(root)
    }

    fn device(&self, tty: &str) -> PathBuf {
        let node = self.0.join("class/tty").join(tty);
        fs::create_dir_all(&node).unwrap();
        let usb = self.0.join("devices").join(tty);
        let interface = usb.join("interface/port");
        fs::create_dir_all(&interface).unwrap();
        symlink(&interface, node.join("device")).unwrap();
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
