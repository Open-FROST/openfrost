//! Exact output bytes, including the boundaries around BIP 141 witness programs.

#![forbid(unsafe_code)]

use ofw_script_policy::check_output;
use ofw_script_policy::OutputForm::{P2pkh, P2sh, V0KeyHash, V0ScriptHash, V1Taproot};
use ofw_script_policy::Refusal::{NoSpendingRules, NotActiveYet, Unsupported};

fn program(version: u8, len: u8) -> Vec<u8> {
    [vec![version, len], vec![0x42; len.into()]].concat()
}

#[test]
fn accepts_the_five_payment_forms() {
    let p2pkh = [&[0x76, 0xa9, 0x14][..], &[1; 20], &[0x88, 0xac]].concat();
    let p2sh = [&[0xa9, 0x14][..], &[2; 20], &[0x87]].concat();
    assert_eq!(check_output(&p2pkh), Ok(P2pkh));
    assert_eq!(check_output(&p2sh), Ok(P2sh));
    assert_eq!(check_output(&program(0, 20)), Ok(V0KeyHash));
    assert_eq!(check_output(&program(0, 32)), Ok(V0ScriptHash));
    assert_eq!(check_output(&program(0x51, 32)), Ok(V1Taproot));
}

#[test]
fn anchor_has_no_spending_rules() {
    let anchor = [0x51, 0x02, 0x4e, 0x73];
    assert_eq!(check_output(&anchor), Err(NoSpendingRules));
}

#[test]
fn every_witness_version_and_direct_push_length() {
    for version in [0].into_iter().chain(0x4f..=0x61) {
        for len in 0..=76 {
            let expected = match (version, len) {
                (0, 20) => Ok(V0KeyHash),
                (0, 32) => Ok(V0ScriptHash),
                (0x51, 32) => Ok(V1Taproot),
                (0x52, 32) => Err(NotActiveYet),
                (0x51..=0x60, 2..=40) => Err(NoSpendingRules),
                _ => Err(Unsupported),
            };
            let script = program(version, len);
            assert_eq!(check_output(&script), expected, "{version:x} {len}");
        }
    }
}

#[test]
fn malformed_pushes_and_extra_bytes_are_unsupported() {
    for script in [
        [&[0x52, 0x4c, 0x20][..], &[1; 32]].concat(),
        program(0x52, 41),
        vec![0x52, 1, 0],
        [program(0x51, 32), vec![0]].concat(),
        [&[0x52, 0x20][..], &[1; 31]].concat(),
        [&[0x76, 0xa9, 0x13][..], &[1; 19], &[0x88, 0xac]].concat(),
        [&[0xa9, 0x14][..], &[1; 20], &[0x87, 0]].concat(),
        program(0x4f, 32),
    ] {
        assert_eq!(check_output(&script), Err(Unsupported), "{script:x?}");
    }
}

#[test]
fn refuses_empty_true_return_pubkey_and_bare_multisig() {
    let key = [&[0x21, 0x02][..], &[1; 32]].concat();
    for script in [
        vec![],
        vec![0x51],
        vec![0x6a],
        vec![0x6a, 4, 1, 2, 3, 4],
        [key.as_slice(), &[0xac]].concat(),
        [&[0x51][..], &key, &[0x51, 0xae]].concat(),
    ] {
        assert_eq!(check_output(&script), Err(Unsupported), "{script:x?}");
    }
}

#[test]
fn refusal_text_is_exact() {
    assert_eq!(NotActiveYet.text(), "This address type isn't active on Bitcoin yet. Anyone could take this payment. Ask for another address.");
    assert_eq!(NoSpendingRules.text(), "Bitcoin has no spending rules for this address type. Anyone could take this payment. Ask for another address.");
    assert_eq!(Unsupported.text(), "OpenFROST Wallet can't check this payment script. The payment could be lost. Ask for another address.");
}
