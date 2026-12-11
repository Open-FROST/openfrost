//! Design 24's negative keyslot cases, made by the independent generator: each keyring must be
//! refused with the error the case names.

use crate::format::{Keyring, Platform};
use crate::open::open_with_outputs;

use super::{parse_cases, secret_binding, split_outputs, Case};

const NEGATIVE_TXT: &str = include_str!("../../tests/vectors/negative.txt");

/// The fewest cases the generator writes, so a truncated file can't pass unnoticed.
const MIN_CASES: usize = 18;

fn check_parse_refused(case: &Case, platform: Platform) {
    let err = Keyring::parse(&case.hex("keyring"), platform)
        .expect_err(&format!("{} must not parse", case.name));
    assert_eq!(format!("{err:?}"), case.raw("expect"), "{}", case.name);
}

fn check_open_refused(case: &Case, platform: Platform, slot: &str) {
    let keyring = Keyring::parse(&case.hex("keyring"), platform)
        .unwrap_or_else(|err| panic!("{} must parse: {err}", case.name));
    let index: usize = slot.parse().expect("slot index");
    let outputs = split_outputs(&case.hex("outputs"), &case.name);
    let binding = (platform == Platform::Phone).then(|| secret_binding(case.arr("binding")));
    let slot_id = keyring.slots()[index].id;
    let err = open_with_outputs(&keyring, slot_id, &outputs, binding.as_ref())
        .expect_err(&format!("{} must not open", case.name));
    assert_eq!(format!("{err:?}"), case.raw("expect"), "{}", case.name);
}

#[test]
fn vector_negative_txt() {
    let cases = parse_cases(NEGATIVE_TXT);
    assert!(cases.len() >= MIN_CASES);
    for case in &cases {
        let platform = Platform::from_code(case.u8("platform")).expect("platform");
        match case.opt_raw("slot") {
            None => check_parse_refused(case, platform),
            Some(slot) => check_open_refused(case, platform, slot),
        }
    }
}
