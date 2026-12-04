//! The setup files in `pi/` agree with the code: the USB identity the app looks for, the
//! bonnet's pins, and the signer's paths. The shell scripts parse, and the gadget script says why
//! when it refuses to start.

use signer_core::identity::{USB_MANUFACTURER, USB_PRODUCT};
use signer_pi::bonnet::{BACKLIGHT_PIN, BUTTON_PINS, SERIAL_PORT, STATE_DIR};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn pi_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pi")
}

fn read(name: &str) -> String {
    fs::read_to_string(pi_dir().join(name)).unwrap_or_else(|e| panic!("pi/{name}: {e}"))
}

/// The value of `NAME=value` or `NAME="value"` in a shell script.
fn shell_value(script: &str, name: &str) -> String {
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .unwrap_or_else(|| panic!("no {name}= in the script"));
    line.split(" #")
        .next()
        .unwrap()
        .trim()
        .trim_matches('"')
        .to_owned()
}

fn config_lines() -> Vec<String> {
    let config = read("config.txt");
    let lines = config.lines().map(str::trim);
    lines
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

#[test]
fn the_gadget_has_the_usb_identity_the_app_looks_for() {
    let gadget = read("usb-gadget.sh");
    assert_eq!(shell_value(&gadget, "PRODUCT"), USB_PRODUCT);
    assert_eq!(USB_PRODUCT, "FROST Signer");
    assert_eq!(shell_value(&gadget, "MANUFACTURER"), USB_MANUFACTURER);
    assert_eq!(shell_value(&gadget, "VENDOR_ID"), "0x1209", "pid.codes");
    assert_eq!(
        shell_value(&gadget, "PRODUCT_ID"),
        "0x0001",
        "pid.codes' test id"
    );
    assert!(
        gadget.contains("functions/acm."),
        "a CDC-ACM serial function"
    );
}

/// The USB port can only be a device port, so no cable or adapter can make the Pi a host.
#[test]
fn config_txt_forces_peripheral_mode_and_sets_up_the_bonnet() {
    let lines = config_lines();
    for wanted in [
        "dtoverlay=dwc2,dr_mode=peripheral",
        "dtoverlay=disable-wifi",
        "dtoverlay=disable-bt",
        "dtparam=spi=on",
    ] {
        assert!(lines.iter().any(|l| l == wanted), "{wanted} missing");
    }
    let mut pins: Vec<u32> = BUTTON_PINS.iter().map(|(_, pin)| *pin).collect();
    pins.sort();
    let list: Vec<String> = pins.iter().map(u32::to_string).collect();
    let pull_ups = format!("gpio={}=ip,pu", list.join(","));
    assert!(lines.contains(&pull_ups), "{pull_ups} missing");
    let backlight = format!("gpio={BACKLIGHT_PIN}=op,dh");
    assert!(lines.contains(&backlight), "{backlight} missing");
}

#[test]
fn the_gadget_refuses_to_start_unless_usb_is_peripheral_only() {
    let gadget = read("usb-gadget.sh");
    assert!(gadget.contains("dr_mode"));
    assert!(gadget.contains("peripheral"));
}

/// These shell functions stand in for the commands that change the computer. A gadget script that
/// got past its refusals stops at the first of them, with status 99, before it loads a module,
/// mounts configfs or makes the gadget.
const NO_CHANGES: &str = "\
modprobe() { echo 'test: the script reached modprobe' >&2; exit 99; }
mount() { echo 'test: the script reached mount' >&2; exit 99; }
mountpoint() { echo 'test: the script reached mountpoint' >&2; exit 99; }
mkdir() { echo 'test: the script reached mkdir' >&2; exit 99; }
";

/// `gadget_refusal` runs the gadget script with `device_tree` in place of `/proc/device-tree`, with
/// [`NO_CHANGES`] and then `stand_ins` defined. It returns the reason the script gave for refusing
/// to start.
fn gadget_refusal(device_tree: &Path, stand_ins: &str) -> String {
    let real_tree = "DEVICE_TREE=/proc/device-tree\n";
    let script = read("usb-gadget.sh");
    assert!(
        script.contains(real_tree),
        "usb-gadget.sh doesn't set {real_tree}"
    );
    // The path comes through the environment, so no character in it needs quoting.
    let fake_tree = format!("DEVICE_TREE=$FAKE_DEVICE_TREE\n{NO_CHANGES}{stand_ins}");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usb-gadget.sh");
    fs::write(&path, script.replace(real_tree, &fake_tree)).unwrap();
    let output = Command::new("sh")
        .arg(&path)
        .env("FAKE_DEVICE_TREE", device_tree)
        .output()
        .unwrap();
    let refusal = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{refusal}");
    refusal
}

/// `usb_node` makes the USB controller's node in a fake device tree, with its `dr_mode`.
fn usb_node(tree: &Path, mode: &str) {
    let usb = tree.join("soc/usb@7e980000");
    fs::create_dir_all(&usb).unwrap();
    fs::write(usb.join("dr_mode"), format!("{mode}\0")).unwrap();
}

#[test]
fn the_gadget_says_why_without_a_device_tree() {
    let dir = tempfile::tempdir().unwrap();
    let refusal = gadget_refusal(&dir.path().join("missing"), "");
    assert!(refusal.contains("no device tree"), "{refusal}");
}

#[test]
fn the_gadget_says_why_when_no_node_sets_the_usb_mode() {
    let tree = tempfile::tempdir().unwrap();
    let refusal = gadget_refusal(tree.path(), "");
    assert!(refusal.contains("has no dr_mode"), "{refusal}");
}

/// A node that `find` couldn't read might hold a `dr_mode` that allows host mode, so a peripheral
/// node that `find` did list isn't enough. The stand-in `find` lists the tree, then fails the way
/// `find` fails on a node it can't read.
#[test]
fn the_gadget_refuses_a_device_tree_it_cant_read_whole() {
    let tree = tempfile::tempdir().unwrap();
    usb_node(tree.path(), "peripheral");
    let partial_find = "find() { command find \"$@\"; return 1; }\n";
    let refusal = gadget_refusal(tree.path(), partial_find);
    assert!(
        refusal.contains("couldn't read the whole device tree"),
        "{refusal}"
    );
}

#[test]
fn the_gadget_refuses_a_usb_port_that_can_become_a_host() {
    let tree = tempfile::tempdir().unwrap();
    usb_node(tree.path(), "otg");
    let refusal = gadget_refusal(tree.path(), "");
    assert!(refusal.contains("isn't peripheral-only"), "{refusal}");
}

#[test]
fn the_services_match_the_signers_paths() {
    let signer = read("openfrost-signer.service");
    let state_root = STATE_DIR
        .strip_prefix("/var/lib/")
        .unwrap()
        .split('/')
        .next()
        .unwrap();
    assert!(signer.contains(&format!("StateDirectory={state_root}\n")));
    assert!(signer.contains("Requires=openfrost-usb-gadget.service"));
    assert!(signer.contains("After=openfrost-usb-gadget.service"));
    assert!(signer.contains("ExecStart=/usr/local/bin/signer-pi\n"));
    assert!(
        signer.contains("Restart=always"),
        "an erase restarts it as a new signer"
    );
    let gadget = read("openfrost-usb-gadget.service");
    assert!(gadget.contains("ExecStart=/usr/local/sbin/openfrost-usb-gadget\n"));
    let setup = read("setup.sh");
    for installed in [
        "/usr/local/bin/signer-pi",
        "/usr/local/sbin/openfrost-usb-gadget",
    ] {
        assert!(
            setup.contains(installed),
            "setup.sh doesn't install {installed}"
        );
    }
    assert!(setup.contains(&format!(
        "serial-getty@{}",
        SERIAL_PORT.trim_start_matches("/dev/")
    )));
}

#[test]
fn the_scripts_parse() {
    for script in ["usb-gadget.sh", "setup.sh"] {
        let status = Command::new("sh")
            .arg("-n")
            .arg(pi_dir().join(script))
            .status()
            .unwrap();
        assert!(status.success(), "{script} doesn't parse");
    }
}

/// The signer locks its memory: its unit must let it, and must not let it dump core.
#[test]
fn the_signer_may_lock_its_memory_and_never_dumps_core() {
    let signer = read("openfrost-signer.service");
    assert!(signer.contains("LimitMEMLOCK=infinity\n"));
    assert!(signer.contains("LimitCORE=0\n"));
}
