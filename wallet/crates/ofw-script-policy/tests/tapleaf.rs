//! Tapscript templates and BIP 342 decoding order.

#![forbid(unsafe_code)]

use ofw_script_policy::LeafForm::{AllOf, SingleKey, Threshold};
use ofw_script_policy::Refusal::{NoSpendingRules, NotActiveYet, Unsupported};
use ofw_script_policy::{check_tapleaf, LeafForm, Refusal};

const TAPSCRIPT: u8 = 0xc0;
const CHECKSIG: u8 = 0xac;
const CHECKSIGVERIFY: u8 = 0xad;
const CHECKSIGADD: u8 = 0xba;
const NUMEQUAL: u8 = 0x9c;
const KEY_BYTES: u8 = 32;
const SUCCESS: u8 = 0x50;

fn check(script: &[u8]) -> Result<LeafForm, Refusal> {
    check_tapleaf(TAPSCRIPT, script)
}

// Every byte of the pushed key would be OP_SUCCESS80 outside the push.
fn signature(len: u8, op: u8) -> Vec<u8> {
    [vec![len], vec![SUCCESS; len.into()], vec![op]].concat()
}

fn distinct_key(id: u8, op: u8) -> Vec<u8> {
    let mut push = signature(KEY_BYTES, op);
    push[1] = id;
    push
}

fn all_of(keys: u8) -> Vec<u8> {
    let mut script = Vec::new();
    for id in 1..keys {
        script.extend(distinct_key(id, CHECKSIGVERIFY));
    }
    script.extend(signature(KEY_BYTES, CHECKSIG));
    script
}

fn add_keys(keys: u8) -> Vec<u8> {
    let mut script = signature(KEY_BYTES, CHECKSIG);
    for id in 1..keys {
        script.extend(distinct_key(id, CHECKSIGADD));
    }
    script
}

fn threshold(required: u8, keys: u8) -> Vec<u8> {
    let mut script = add_keys(keys);
    if required <= 16 {
        script.push(0x50 + required);
    } else {
        script.extend([1, required]);
    }
    script.push(NUMEQUAL);
    script
}

#[test]
fn recognizes_single_all_of_and_every_threshold_through_twenty() {
    assert_eq!(check(&all_of(1)), Ok(SingleKey));
    for keys in 2..=20 {
        assert_eq!(check(&all_of(keys)), Ok(AllOf { keys }));
        for required in 1..=keys {
            assert_eq!(
                check(&threshold(required, keys)),
                Ok(Threshold { required, keys })
            );
        }
    }
}

#[test]
fn all_of_refuses_a_repeated_key() {
    let script = [signature(KEY_BYTES, CHECKSIGVERIFY), all_of(1)].concat();
    assert_eq!(check(&script), Err(Unsupported));
}

#[test]
fn threshold_refuses_a_repeated_key() {
    let mut script = signature(KEY_BYTES, CHECKSIG);
    script.extend(signature(KEY_BYTES, CHECKSIGADD));
    script.extend([0x52, NUMEQUAL]);
    assert_eq!(check(&script), Err(Unsupported));
}

#[test]
fn threshold_refuses_nonadjacent_repeated_keys() {
    let mut script = add_keys(2);
    script.extend(signature(KEY_BYTES, CHECKSIGADD));
    script.extend([0x52, NUMEQUAL]);
    assert_eq!(check(&script), Err(Unsupported));
}

#[test]
fn repeated_unknown_keys_are_unsupported() {
    let script = [signature(48, CHECKSIGVERIFY), signature(48, CHECKSIG)].concat();
    assert_eq!(check(&script), Err(Unsupported));
}

#[test]
fn unknown_keys_suffice_for_single_key_and_one_of_two() {
    for len in (1..=75).filter(|&len| len != KEY_BYTES) {
        let single = signature(len, CHECKSIG);
        for script in [
            single.clone(),
            [
                single,
                signature(KEY_BYTES, CHECKSIGADD),
                vec![0x51, NUMEQUAL],
            ]
            .concat(),
            [all_of(1), signature(len, CHECKSIGADD), vec![0x51, NUMEQUAL]].concat(),
        ] {
            assert_eq!(check(&script), Err(NoSpendingRules), "key length {len}");
        }
    }
    assert_eq!(check(&[0, CHECKSIG]), Err(Unsupported));
}

#[test]
fn all_of_needs_a_signature_if_any_key_has_the_known_size() {
    let unknown = signature(33, CHECKSIGVERIFY);
    let other = signature(48, CHECKSIG);
    let all_unknown = [unknown.clone(), other.clone()].concat();
    assert_eq!(check(&all_unknown), Err(NoSpendingRules));
    for mixed in [
        [unknown, all_of(1)].concat(),
        [signature(KEY_BYTES, CHECKSIGVERIFY), other].concat(),
    ] {
        assert_eq!(check(&mixed), Err(Unsupported));
    }
}

#[test]
fn threshold_counts_unknown_keys_below_at_and_above_the_requirement() {
    let mut script = signature(33, CHECKSIG);
    script.extend(signature(KEY_BYTES, CHECKSIGADD));
    script.extend(signature(48, CHECKSIGADD));
    for (required, reason) in [(3, Unsupported), (2, NoSpendingRules), (1, NoSpendingRules)] {
        let leaf = [script.clone(), vec![0x50 + required, NUMEQUAL]].concat();
        assert_eq!(check(&leaf), Err(reason), "required {required}");
    }
}

#[test]
fn only_bip342_success_opcodes_override_the_template_check() {
    for op in u8::MIN..=u8::MAX {
        match op {
            80 | 98 | 126..=129 | 131..=134 | 137..=138 | 141..=142 | 149..=153 | 187..=254 => {
                for script in [
                    vec![op],
                    [all_of(1), vec![op]].concat(),
                    vec![0, 0x63, op, 0x68],
                    vec![op, KEY_BYTES, 1],
                ] {
                    assert_eq!(check(&script), Err(NoSpendingRules), "opcode {op}");
                }
            }
            _ => assert_eq!(check(&[op]), Err(Unsupported), "opcode {op}"),
        }
    }
}

#[test]
fn skips_push_data_and_stops_at_the_first_decode_error() {
    for mut push in [
        vec![1],
        vec![0x4c, 1],
        vec![0x4d, 1, 0],
        vec![0x4e, 1, 0, 0, 0],
    ] {
        push.push(SUCCESS);
        assert_eq!(check(&push), Err(Unsupported));
        push.push(SUCCESS);
        assert_eq!(check(&push), Err(NoSpendingRules));
    }
    for truncated in [
        vec![2, SUCCESS],
        vec![0x4c, SUCCESS],
        vec![0x4d, 0, SUCCESS],
        vec![0x4e, 0, 0, SUCCESS],
        vec![0x4e, 0xff, 0xff, 0xff, 0xff, SUCCESS],
    ] {
        assert_eq!(check(&truncated), Err(Unsupported));
    }
}

#[test]
fn rejects_locks_bad_counts_and_other_scripts() {
    let csv = [vec![0x51, 0xb2, 0x75], all_of(1)].concat();
    let hash_lock = [vec![0xa8, KEY_BYTES], vec![1; KEY_BYTES.into()], vec![0x87]].concat();
    for script in [
        csv,
        hash_lock,
        vec![0x51],
        vec![],
        all_of(21),
        threshold(1, 21),
        threshold(1, 1),
        threshold(3, 2),
        [add_keys(2), vec![0, NUMEQUAL]].concat(),
        [add_keys(2), vec![1, 2, NUMEQUAL]].concat(),
        [add_keys(20), vec![2, 17, 0, NUMEQUAL]].concat(),
        [all_of(1), vec![0x51]].concat(),
        [signature(33, CHECKSIG), vec![0x51]].concat(),
        signature(KEY_BYTES, CHECKSIGVERIFY),
        signature(KEY_BYTES, CHECKSIGADD),
        [vec![0x4c], all_of(1)].concat(),
    ] {
        assert_eq!(check(&script), Err(Unsupported), "{script:x?}");
    }
}

#[test]
fn leaf_version_takes_precedence_over_the_script() {
    for script in [signature(48, CHECKSIG), all_of(1), vec![], vec![SUCCESS]] {
        assert_eq!(check_tapleaf(0xc2, &script), Err(NotActiveYet));
    }
    for version in u8::MIN..=u8::MAX {
        if !matches!(version, TAPSCRIPT | 0xc2) {
            assert_eq!(check_tapleaf(version, &all_of(1)), Err(NoSpendingRules));
        }
    }
}
