//! A redeem script can wrap SegWit v0. A witness script cannot.

#![forbid(unsafe_code)]

use ofw_script_policy::Refusal::{NoSpendingRules, Unsupported};
use ofw_script_policy::ScriptForm::{Multisig, V0KeyHash, V0ScriptHash};
use ofw_script_policy::{check_redeem_script, check_witness_script};

fn program(version: u8, len: u8) -> Vec<u8> {
    [vec![version, len], vec![1; len.into()]].concat()
}

#[test]
fn only_redeem_scripts_can_wrap_v0() {
    for (len, form) in [(20, V0KeyHash), (32, V0ScriptHash)] {
        let script = program(0, len);
        assert_eq!(check_redeem_script(&script), Ok(form));
        assert_eq!(check_witness_script(&script), Err(Unsupported));
    }
    for len in [19, 21, 31, 33] {
        assert_eq!(check_redeem_script(&program(0, len)), Err(Unsupported));
    }
}

#[test]
fn even_taproot_has_no_spending_rules_inside_p2sh() {
    for version in 0x51..=0x60 {
        for len in 2..=40 {
            let script = program(version, len);
            assert_eq!(check_redeem_script(&script), Err(NoSpendingRules));
            assert_eq!(check_witness_script(&script), Err(Unsupported));
        }
    }
}

fn multisig(required: u8, keys: u8) -> Vec<u8> {
    let mut script = vec![if required == 0 { 0 } else { 0x50 + required }];
    for i in 0..keys {
        script.extend([0x21, 2 + i % 2]);
        script.extend([i; 32]);
    }
    script.extend([0x50 + keys, 0xae]);
    script
}

#[test]
fn both_positions_accept_compressed_key_multisig() {
    for (required, keys) in [(1, 1), (2, 3), (15, 15)] {
        let script = multisig(required, keys);
        let expected = Ok(Multisig { required, keys });
        assert_eq!(check_redeem_script(&script), expected);
        assert_eq!(check_witness_script(&script), expected);
    }
}

#[test]
fn multisig_refuses_repeated_keys_in_both_positions() {
    let a = [&[0x21, 0x02][..], &[1; 32]].concat();
    let u = [&[0x21, 0x03][..], &[2; 32]].concat();
    for (second, third) in [(&a, &u), (&u, &a), (&u, &u)] {
        let script = [&[0x52][..], &a, second, third, &[0x53, 0xae]].concat();
        assert_eq!(check_redeem_script(&script), Err(Unsupported));
        assert_eq!(check_witness_script(&script), Err(Unsupported));
    }
}

#[test]
fn opposite_compressed_prefixes_make_distinct_keys() {
    let even = [&[0x21, 0x02][..], &[1; 32]].concat();
    let odd = [&[0x21, 0x03][..], &[1; 32]].concat();
    let script = [&[0x52][..], &even, &odd, &[0x52, 0xae]].concat();
    let expected = Ok(Multisig {
        required: 2,
        keys: 2,
    });
    assert_eq!(check_redeem_script(&script), expected);
    assert_eq!(check_witness_script(&script), expected);
}

#[test]
fn rejects_bad_counts_keys_and_endings_in_both_positions() {
    let key = [&[0x21, 0x02][..], &[1; 32]].concat();
    for script in [
        multisig(1, 16),
        multisig(2, 1),
        multisig(0, 1),
        [&[0x51, 0x41, 4][..], &[1; 64], &[0x51, 0xae]].concat(),
        [&[0x51, 0x21, 4][..], &[1; 32], &[0x51, 0xae]].concat(),
        [&[0x51, 0x4c][..], &key, &[0x51, 0xae]].concat(),
        [multisig(1, 1), vec![0]].concat(),
        [&[0x51][..], &key, &[0x51, 0xaf]].concat(),
        [&[0x51][..], &key, &[0x52, 0xae]].concat(),
        [&[0x51, 0x21, 2][..], &[1; 31], &[0x51, 0xae]].concat(),
        vec![0x51],
        vec![],
    ] {
        assert_eq!(
            check_redeem_script(&script),
            Err(Unsupported),
            "{script:x?}"
        );
        assert_eq!(
            check_witness_script(&script),
            Err(Unsupported),
            "{script:x?}"
        );
    }
}
