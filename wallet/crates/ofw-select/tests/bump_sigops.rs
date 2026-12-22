mod common;

use common::{coin, pay, rate};
use ofw_select::bump::{rbf, Descendant, Original, TxFee};
use ofw_select::{Recipient, Script};

#[test]
fn bare_multisig_prices_the_target_and_increment_at_the_mempool_size() {
    let old = Original {
        recipient_sigops: 20,
        inputs: &[coin(0, 20_000)],
        recipients: &[Recipient {
            script: Script::Legacy(71),
            ..pay(10_000)
        }],
        tx: TxFee {
            fee: 400,
            weight: 764,
        },
    };
    // CHECKMULTISIG contributes 20 legacy sigops, or 400 policy vB.
    for (target, fee) in [(1_000, 440), (2_000, 800)] {
        let got = rbf(old, &[], &[], rate(target), rate(100)).unwrap();
        assert_eq!((got.weight, got.fee), (764, fee));
        assert_eq!(
            (got.rate.vbytes, got.rate.sat_per_kvb),
            (400, fee * 1_000 / 400)
        );
        assert_eq!(got.outputs[1].value, 10_000 - fee);
    }
}

#[test]
fn the_descendant_rate_uses_the_mempool_size_for_the_strict_floor() {
    let inputs = [
        coin(0, 50_000),
        coin(1, 10_000),
        coin(2, 10_000),
        coin(3, 10_000),
        coin(4, 10_000),
        coin(5, 10_000),
    ];
    let old = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &[pay(10_000)],
        tx: TxFee {
            fee: 442,
            weight: 1_766,
        },
    };
    let descendant = Descendant {
        tx: TxFee {
            fee: 2_000,
            weight: 592,
        },
        vbytes: 400,
    };
    // At 400 policy vB the descendant pays 5 sat/vB. Absolute fees win.
    let got = rbf(old, &[descendant], &[], rate(2_000), rate(100)).unwrap();
    assert_eq!((got.fee, got.rate.vbytes), (2_487, 442));
}

#[test]
fn added_key_path_inputs_can_grow_past_the_sigop_floor() {
    let old = Original {
        inputs: &[coin(0, 10_400)],
        recipients: &[Recipient {
            script: Script::Legacy(71),
            ..pay(10_000)
        }],
        recipient_sigops: 20,
        tx: TxFee {
            fee: 400,
            weight: 592,
        },
    };
    // Four coins leave 1,040 sat, below the 1,060-sat floor. Five reach 436 vB.
    let extras: Vec<_> = (1..=5).map(|i| coin(i, 160)).collect();
    let got = rbf(old, &[], &extras, rate(2_650), rate(100)).unwrap();
    assert_eq!((got.weight, got.fee, got.extra_fee), (1_742, 1_200, 44));
    assert_eq!(got.rate.vbytes, 436);
}

#[test]
fn reject_impossible_sigop_cost_and_inconsistent_descendant_vsize() {
    use ofw_select::bump::BumpError;
    let mut old = Original {
        inputs: &[coin(0, 20_000)],
        recipients: &[pay(10_000)],
        recipient_sigops: 0,
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
    };
    let tx = TxFee {
        fee: 100,
        weight: 401,
    };
    for vbytes in [0, 100, u64::MAX] {
        let descendant = Descendant { tx, vbytes };
        let got = rbf(old, &[descendant], &[], rate(2_000), rate(100));
        assert_eq!(got, Err(BumpError::InvalidDescendantSize));
    }
    for invalid in [4_001, u64::MAX] {
        old.recipient_sigops = invalid;
        assert_eq!(
            rbf(old, &[], &[], rate(2_000), rate(100)),
            Err(BumpError::InvalidOriginal)
        );
    }
}

#[test]
fn policy_size_keeps_an_economic_top_up_eligible() {
    let old = Original {
        inputs: &[coin(0, 11_750)],
        recipients: &[pay(10_000)],
        recipient_sigops: 0,
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
    };
    let descendant = Descendant {
        tx: TxFee {
            fee: 2_000,
            weight: 592,
        },
        vbytes: 400,
    };
    let got = rbf(old, &[descendant], &[coin(1, 421)], rate(2_000), rate(100)).unwrap();
    assert_eq!((got.fee, got.extra_fee, got.added_inputs), (2_171, 0, 1));
}
