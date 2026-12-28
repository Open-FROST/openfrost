//! Exercise the four payment checks with arbitrary scripts and leaf versions.
//! Check recognized outputs against bitcoin and enforce the template count limits.

#![no_main]
#![forbid(unsafe_code)]

use bitcoin::Script;
use libfuzzer_sys::fuzz_target;
use ofw_script_policy::{
    check_output, check_redeem_script, check_tapleaf, check_witness_script, LeafForm, OutputForm,
    ScriptForm,
};

const MAX_MULTISIG_KEYS: u8 = 15;
const MAX_LEAF_KEYS: u8 = 20;
const TAPSCRIPT: u8 = 0xc0;

fn check_destination(data: &[u8]) {
    let script = Script::from_bytes(data);
    if let Ok(form) = check_output(data) {
        assert!(match form {
            OutputForm::P2pkh => script.is_p2pkh(),
            OutputForm::P2sh => script.is_p2sh(),
            OutputForm::V0KeyHash => script.is_p2wpkh(),
            OutputForm::V0ScriptHash => script.is_p2wsh(),
            OutputForm::V1Taproot => script.is_p2tr(),
        });
    }
}

fn check_disclosures(data: &[u8]) {
    let redeem = check_redeem_script(data);
    let witness = check_witness_script(data);
    if let Ok(ScriptForm::Multisig { required, keys }) = redeem {
        assert_eq!(witness, redeem);
        assert!((1..=keys).contains(&required));
        assert!(keys <= MAX_MULTISIG_KEYS);
    } else {
        assert!(witness.is_err());
    }
}

fn check_leaf(version: u8, script: &[u8]) {
    let Ok(form) = check_tapleaf(version, script) else {
        return;
    };
    assert_eq!(version, TAPSCRIPT);
    match form {
        LeafForm::SingleKey => {}
        LeafForm::AllOf { keys } => assert!((2..=MAX_LEAF_KEYS).contains(&keys)),
        LeafForm::Threshold { required, keys } => {
            assert!((2..=MAX_LEAF_KEYS).contains(&keys));
            assert!((1..=keys).contains(&required));
        }
    }
}

fuzz_target!(|data: &[u8]| {
    check_destination(data);
    check_disclosures(data);
    // Exercise the templates even when the first byte is an unknown version.
    check_leaf(TAPSCRIPT, data);
    if let Some((&version, script)) = data.split_first() {
        check_leaf(version, script);
    }
});
