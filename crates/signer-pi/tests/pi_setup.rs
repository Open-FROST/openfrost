//! The setup files in `pi/` agree with the code: the USB identity the app looks for, the
//! bonnet's pins, and the signer's paths. And the shell scripts parse.

use signer_core::identity::{USB_MANUFACTURER, USB_PRODUCT};
use signer_pi::bonnet::{BACKLIGHT_PIN, BUTTON_PINS, SERIAL_PORT, STATE_DIR};
use std::path::{Path, PathBuf};
use std::process::Command;

fn pi_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pi")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(pi_dir().join(name)).unwrap_or_else(|e| panic!("pi/{name}: {e}"))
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
