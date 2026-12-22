mod common;
#[path = "common/pending.rs"]
mod pending;

use common::{coin, pay, rate};
use ofw_select::bump::{cpfp, rbf, BumpError, Descendant, Original, Parent, TxFee, TxVersion};
use ofw_select::{Coin, Recipient};

fn original<'a>(inputs: &'a [Coin], recipients: &'a [Recipient]) -> Original<'a> {
    Original {
        recipient_sigops: 0,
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
        version: TxVersion::V2,
        tx: TxFee { fee, weight: 616 },
        vbytes: 154,
    }
}

fn output(value: u64) -> Coin {
    pending::coin(0, value)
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
    let descendants = [Descendant {
        tx: TxFee {
            fee: 555,
            weight: 444,
        },
        vbytes: 111,
    }];
    let extras: Vec<_> = (1..=1_738).map(|i| coin(i, 100)).collect();
    let got = rbf(old, &descendants, &extras, rate(1_000), rate(100));
    assert_eq!(got, Err(BumpError::NoCoins { shortfall: 567 }));
}

#[test]
fn replacement_requires_positive_value_at_the_target_even_with_large_evictions() {
    let inputs = [coin(0, 12_000)];
    let old = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &[pay(10_000)],
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
    };
    let descendants = [Descendant {
        tx: TxFee {
            fee: 2_000,
            weight: 846,
        },
        vbytes: 212,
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

#[test]
fn exact_top_up_beats_largest_first_in_either_order() {
    let inputs = [coin(0, 10_111)];
    let recipients = [pay(10_000)];
    let old = original(&inputs, &recipients);
    let exact = coin(2, 396);
    let mut coins = [coin(1, 800), exact];
    for _ in 0..2 {
        let got = rbf(old, &[], &coins, rate(3_000), rate(100)).unwrap();
        assert_eq!(got.inputs, [inputs[0], exact]);
        assert_eq!((got.fee, got.extra_fee), (507, 0));
        coins.reverse();
    }
}

#[test]
fn exact_subset_keeps_mandatory_coins_and_uses_the_actual_fee_floor() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients);
    let descendants = [Descendant {
        tx: TxFee {
            fee: 1_000,
            weight: 4_000,
        },
        vbytes: 1_000,
    }];
    let coins = [coin(1, 800), coin(2, 600), coin(3, 423)];
    // 226 vB costs 23 sat above the 1,111 sat eviction total.
    let got = rbf(old, &descendants, &coins, rate(1_000), rate(100)).unwrap();
    assert_eq!(got.inputs, [inputs[0], coins[1], coins[2]]);
    assert_eq!((got.fee, got.extra_fee), (1_134, 0));
}

#[test]
fn prefer_a_second_input_to_burning_spendable_value() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients);
    let coins = [coin(1, 430), coin(2, 400)];
    let got = rbf(old, &[], &coins, rate(1_000), rate(100)).unwrap();
    assert_eq!((got.fee, got.extra_fee), (270, 0));
    assert_eq!(got.outputs[1].value, 671);
    assert_eq!(got.added_inputs, 2);
}

#[test]
fn drop_a_smaller_remainder_before_adding_another_input() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients);
    // 600 pays the 507 sat minimum with 93 sat left. Another input costs 171.
    let coins = [coin(1, 489), coin(2, 300), coin(3, 267)];
    let got = rbf(old, &[], &coins, rate(3_000), rate(100)).unwrap();
    assert_eq!((got.fee, got.extra_fee, got.added_inputs), (600, 93, 1));
}

#[test]
fn refuse_an_unavoidable_excess_above_the_cost_of_change() {
    let inputs = [coin(0, 10_111)];
    let recipients = [pay(10_000)];
    let old = original(&inputs, &recipients);
    let got = rbf(old, &[], &[coin(1, 800)], rate(3_000), rate(100));
    assert_eq!(
        got,
        Err(BumpError::Selection(ofw_select::Error::ExcessFee {
            extra_fee: 404,
            change_cost: 303,
        }))
    );
}

#[test]
fn avoid_burning_original_change_when_one_extra_input_saves_fees() {
    let old = Original {
        recipient_sigops: 0,
        inputs: &[coin(0, 1_484)],
        recipients: &[pay(1_000)],
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
    };
    // Dropping change would pay 484 sat. A second input can return 666 sat.
    let got = rbf(old, &[], &[coin(1, 500)], rate(1_500), rate(100)).unwrap();
    assert_eq!((got.fee, got.extra_fee), (318, 0));
    assert_eq!(got.outputs[1].value, 666);
}

#[test]
fn a_single_exact_coin_wins_even_beyond_the_subset_search_limit() {
    let inputs = [coin(0, 10_111)];
    let recipients = [pay(10_000)];
    let old = original(&inputs, &recipients);
    let limit = u32::try_from(ofw_select::MAX_BNB_STEPS).unwrap();
    let mut coins: Vec<_> = (1..=limit).map(|i| coin(i, 2_000)).collect();
    let exact = coin(limit + 1, 396);
    coins.push(exact);
    let got = rbf(old, &[], &coins, rate(3_000), rate(100)).unwrap();
    assert_eq!(got.inputs.last(), Some(&exact));
    assert_eq!(got.fee, 507);
}

fn subset_price(values: &[u64], evicted: u64) -> Option<(u64, usize)> {
    // At 3 sat/vB the target beats both eviction rates. The increment is 0.1 sat/vB.
    let mut best = None;
    for mask in 1usize..(1 << values.len()) {
        let picked = values
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0);
        let count = picked.clone().count();
        let budget = 111 + picked.map(|(_, v)| v).sum::<u64>();
        let size = (444 + 230 * count as u64).div_ceil(4);
        let fee = |vbytes: u64| (3 * vbytes).max(evicted + vbytes.div_ceil(10));
        let paid = if budget >= fee(size + 43) + 330 {
            fee(size + 43)
        } else if (fee(size)..=fee(size) + 303).contains(&budget) {
            budget
        } else {
            continue;
        };
        let score = (paid, count);
        if best.is_none_or(|old| score < old) {
            best = Some(score);
        }
    }
    best
}

#[test]
fn small_top_ups_match_the_cheapest_valid_subset() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients);
    let values = [810, 400, 301, 299, 197, 180];
    let coins: Vec<_> = (1..).zip(values).map(|(i, v)| coin(i, v)).collect();
    for fee in (0..2_400).step_by(7) {
        let descendants = [Descendant {
            tx: TxFee {
                fee,
                weight: 12_000,
            },
            vbytes: 3_000,
        }];
        let got = rbf(old, &descendants, &coins, rate(3_000), rate(100));
        let actual = got.ok().map(|bump| (bump.fee, bump.added_inputs));
        assert_eq!(
            actual,
            subset_price(&values, fee + 111),
            "descendant fee {fee}"
        );
    }
}

#[test]
fn compare_the_cheapest_sufficient_single_coin_even_if_search_is_exhausted() {
    let inputs = [coin(0, 10_111)];
    let recipients = [pay(10_000)];
    let old = original(&inputs, &recipients);
    let mut coins: Vec<_> = (1..=500).map(|i| coin(i, 800)).collect();
    coins.extend([coin(502, 397), coin(501, 397), coin(503, 395)]);
    let got = rbf(old, &[], &coins, rate(3_000), rate(100)).unwrap();
    assert_eq!((got.added_inputs, got.fee, got.extra_fee), (1, 508, 1));
    assert_eq!(got.inputs.last(), Some(&coin(501, 397)));
}

#[test]
fn a_small_sufficient_single_can_still_cost_more_than_a_matching_pair() {
    let inputs = [coin(0, 10_111)];
    let recipients = [pay(10_000)];
    let old = original(&inputs, &recipients);
    let coins = [coin(1, 600), coin(2, 300), coin(3, 267)];
    let got = rbf(old, &[], &coins, rate(3_000), rate(100)).unwrap();
    assert_eq!((got.added_inputs, got.fee, got.extra_fee), (2, 678, 0));
}
