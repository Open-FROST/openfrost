mod common;

use common::{coin, pay, rate};
use ofw_select::bump::{cpfp, rbf, BumpError, Original, Parent, TxFee};
use ofw_select::{Coin, Recipient};

fn original<'a>(inputs: &'a [Coin], recipients: &'a [Recipient]) -> Original<'a> {
    Original {
        inputs,
        recipients,
        tx: TxFee {
            fee: 111,
            weight: 444,
        },
    }
}

fn parent(fee: u64) -> Parent {
    Parent {
        tx: TxFee { fee, weight: 616 },
        vbytes: 154,
    }
}

fn output(value: u64) -> Coin {
    Coin {
        confirmed: false,
        ..coin(0, value)
    }
}

#[test]
fn replacement_skips_coins_worth_only_the_incremental_charge() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients);
    let got = rbf(
        old,
        &[],
        &[coin(1, 580), coin(2, 580)],
        rate(1_000),
        rate(10_000),
    );
    assert_eq!(got, Err(BumpError::NoCoins { shortfall: 1_110 }));
}

#[test]
fn a_high_eviction_rate_cannot_turn_a_shortfall_into_an_oversized_payment() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients);
    let descendants = [TxFee {
        fee: 555,
        weight: 444,
    }];
    let extras: Vec<_> = (1..=1_738).map(|i| coin(i, 100)).collect();
    let got = rbf(old, &descendants, &extras, rate(1_000), rate(100));
    assert_eq!(got, Err(BumpError::NoCoins { shortfall: 567 }));
}

#[test]
fn replacement_requires_positive_value_at_the_target_even_with_large_evictions() {
    let inputs = [coin(0, 12_000)];
    let old = Original {
        inputs: &inputs,
        recipients: &[pay(10_000)],
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
    };
    let descendants = [TxFee {
        fee: 2_000,
        weight: 846,
    }];
    let got = rbf(old, &descendants, &[coin(1, 506)], rate(10_000), rate(100));
    assert_eq!(got, Err(BumpError::NoCoins { shortfall: 166 }));
}

#[test]
fn child_minimum_can_make_additional_coins_uneconomic() {
    let got = cpfp(
        parent(100),
        output(1_000),
        &[coin(1, 500)],
        rate(1_000),
        rate(10_000),
    );
    assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall: 440 }));
}

#[test]
fn parent_surplus_can_cover_the_package_target_even_after_a_top_up() {
    let got = cpfp(
        parent(5_000),
        output(335),
        &[coin(1, 500)],
        rate(10_000),
        rate(100),
    )
    .unwrap();
    assert_eq!((got.fee, got.outputs[0].value), (17, 818));
}

#[test]
fn an_uneconomic_child_input_cannot_trigger_the_package_limit() {
    let large = Parent {
        vbytes: 100_850,
        ..parent(100)
    };
    let got = cpfp(large, output(500), &[coin(1, 116)], rate(2_000), rate(100));
    assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall: 201_652 }));
}
