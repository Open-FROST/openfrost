mod common;
#[path = "common/pending.rs"]
mod pending;

use common::{coin, pay, rate};
use ofw_select::bump::{
    cpfp, rbf, Bump, BumpError, BumpKind, Descendant, Original, Parent, TxFee, TxVersion,
};
use ofw_select::{transaction_weight, Recipient, MAX_MONEY};

fn check_balance(bump: &Bump) {
    let total: u64 = bump.inputs.iter().map(|coin| coin.value).sum();
    let paid: u64 = bump.outputs.iter().map(|output| output.value).sum();
    assert_eq!(total, paid + bump.fee);
    let outputs: Vec<_> = bump
        .outputs
        .iter()
        .map(|output| Recipient {
            script: output.script,
            value: output.value,
        })
        .collect();
    let weight = transaction_weight(bump.inputs.len() as u64, &outputs, false).unwrap();
    assert_eq!(bump.weight, weight);
    assert_eq!(bump.flags.dropped_change, bump.extra_fee != 0);
}

#[test]
fn report_the_actual_replacement_rate_including_a_dropped_remainder() {
    let original = Original {
        recipient_sigops: 0,
        inputs: &[coin(0, 1_500)],
        recipients: &[pay(1_000)],
        tx: TxFee {
            fee: 100,
            weight: 616,
        },
    };
    let got = rbf(original, &[], &[], rate(4_000), rate(100)).unwrap();
    check_balance(&got);
    assert_eq!(got.kind, BumpKind::Replacement);
    assert_eq!(got.added_inputs, 0);
    assert_eq!((got.fee, got.weight, got.extra_fee), (500, 444, 56));
    assert_eq!((got.rate.fee, got.rate.vbytes), (500, 111));
    assert_eq!(got.rate.sat_per_kvb, 4_504);
    assert!(got.flags.high_fee && got.flags.dropped_change);
}

#[test]
fn warn_on_the_actual_fee_and_exclude_replacement_change() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let original = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &recipients,
        tx: TxFee {
            fee: 111,
            weight: 444,
        },
    };
    let got = rbf(original, &[], &[coin(1, 20_000)], rate(1_000), rate(100)).unwrap();
    check_balance(&got);
    assert_eq!(got.added_inputs, 1);
    assert_eq!(got.fee, 213);
    assert_eq!((got.rate.fee, got.rate.vbytes), (213, 212));
    assert_eq!(got.rate.sat_per_kvb, 1_004);
    assert!(got.flags.high_fee);
    assert!(!got.flags.dropped_change);
}

#[test]
fn report_the_combined_rate_separately_from_the_child_fee() {
    let output = pending::coin(0, 400);
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 100,
            weight: 613,
        },
        vbytes: 154,
    };
    let got = cpfp(parent, output, &[coin(1, 1_000)], rate(2_001), rate(100)).unwrap();
    check_balance(&got);
    assert_eq!(
        got.kind,
        BumpKind::Child {
            version: TxVersion::V2
        }
    );
    assert_eq!(got.added_inputs, 1);
    assert_eq!((got.fee, got.weight), (547, 674));
    assert_eq!((got.rate.fee, got.rate.vbytes), (647, 323));
    assert_eq!(got.rate.sat_per_kvb, 2_003);
    assert!(got.flags.high_fee);
    assert!(!got.flags.dropped_change);
}

#[test]
fn child_warning_uses_the_new_fee_and_the_wallet_return() {
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 1_000,
            weight: 616,
        },
        vbytes: 154,
    };
    for (value, warn) in [(1_221, false), (1_220, true)] {
        let output = pending::coin(0, value);
        let got = cpfp(parent, output, &[], rate(1_000), rate(1_000)).unwrap();
        check_balance(&got);
        assert_eq!(got.fee, 111);
        assert_eq!(got.flags.high_fee, warn);
        assert_eq!(got.added_inputs, 0);
    }
}

#[test]
fn actual_rates_can_exceed_the_estimate_limit_without_wrapping() {
    let output = pending::coin(0, 1_000);
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: MAX_MONEY - 1_000,
            weight: 444,
        },
        vbytes: 111,
    };
    let got = cpfp(parent, output, &[], rate(1_000), rate(100)).unwrap();
    check_balance(&got);
    let total = MAX_MONEY - 1_000 + 12;
    assert_eq!(got.rate.fee, total);
    assert_eq!(got.rate.sat_per_kvb, total * 1_000 / 222);
}

#[test]
fn callers_can_distinguish_eviction_and_funding_failures() {
    let payment = Original {
        recipient_sigops: 0,
        inputs: &[coin(0, 1_111)],
        recipients: &[pay(1_000)],
        tx: TxFee {
            fee: 111,
            weight: 444,
        },
    };
    let parent = Parent {
        version: TxVersion::V2,
        tx: payment.tx,
        vbytes: 111,
    };
    let child = cpfp(parent, pending::coin(0, 500), &[], rate(2_000), rate(100)).unwrap_err();
    let bump = |desc: &[Descendant]| rbf(payment, desc, &[], rate(2_000), rate(100)).unwrap_err();
    let missing = bump(&[]);
    let evicted = Descendant {
        tx: parent.tx,
        vbytes: parent.vbytes,
    };
    let evictions = bump(&[evicted; 100]);
    assert_eq!(child, BumpError::OutputTooSmall { shortfall: 163 });
    assert_eq!(missing, BumpError::NoCoins { shortfall: 111 });
    assert_eq!(evictions, BumpError::TooManyEvictions { count: 101 });
    for (err, detail) in [(child, "163"), (missing, "111"), (evictions, "101")] {
        assert!(err.to_string().contains(detail));
    }
}

#[test]
fn large_replacement_preserves_the_strict_rate_and_reports_its_exact_fee() {
    let inputs: Vec<_> = (0..1_000).map(|i| coin(i, 2_000_000_000_000)).collect();
    let original = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &[pay(1_000)],
        tx: TxFee {
            fee: 57_599,
            weight: 230_394,
        },
    };
    // Comparing 57,599 vB with this 50,000-vB descendant exceeds a u64 product.
    let descendant = Descendant {
        tx: TxFee {
            fee: 1_000_000_000_000_000,
            weight: 200_000,
        },
        vbytes: 50_000,
    };
    let got = rbf(original, &[descendant], &[], rate(1_000), rate(100)).unwrap();
    check_balance(&got);
    assert_eq!(got.fee, 1_151_980_000_000_058);
    assert_eq!(got.rate.fee, got.fee);
    assert_eq!(got.rate.vbytes, 57_599);
    assert_eq!(got.rate.sat_per_kvb, 20_000_000_000_001);
    assert!(got.flags.high_fee);
}
