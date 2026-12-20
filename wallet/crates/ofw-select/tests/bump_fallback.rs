mod common;

use common::{coin, pay, rate};
use ofw_select::bump::{rbf, Bump, BumpError, Descendant, Original, TxFee};
use ofw_select::{Coin, Error, Recipient, Script, MAX_MONEY};
use std::collections::BTreeSet;

fn near_limit(count: u32, frozen: bool, extras: &[Coin], target: u64) -> Result<Bump, BumpError> {
    let mut inputs: Vec<_> = (0..count).map(|i| coin(i, 10_000)).collect();
    inputs[0].frozen = frozen;
    let weight = 222 + u64::from(count) * 230;
    let fee = weight.div_ceil(4);
    let old = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &[pay(u64::from(count) * 10_000 - fee)],
        tx: TxFee { fee, weight },
    };
    rbf(old, &[], extras, rate(target), rate(100))
}

#[test]
fn overweight_change_preserves_the_first_funded_rejection() {
    let coins = [coin(2_000, 10_144), coin(2_001, 10_144)];
    let got = near_limit(1_736, false, &coins, 1_000);
    assert_eq!(
        got,
        Err(BumpError::Selection(Error::ExcessFee {
            extra_fee: 150,
            change_cost: 103
        }))
    );
}

#[test]
fn overweight_input_preserves_excess_and_never_reuses_the_smaller_coin() {
    for values in [[10_200, 9_000], [20_000, 10_200]] {
        let coins = [coin(2_000, values[0]), coin(2_001, values[1])];
        let got = near_limit(1_737, false, &coins, 1_000);
        assert_eq!(
            got,
            Err(BumpError::Selection(Error::ExcessFee {
                extra_fee: 200,
                change_cost: 103
            }))
        );
    }
}

#[test]
fn successful_top_ups_contain_only_distinct_outpoints() {
    let extras = [coin(2_000, 20_000), coin(2_001, 10_050)];
    let got = near_limit(1_737, false, &extras, 1_000).unwrap();
    let unique: BTreeSet<_> = got.inputs.iter().map(|c| c.outpoint).collect();
    assert_eq!(unique.len(), got.inputs.len());
    assert_eq!(got.inputs.last(), Some(&extras[1]));
    assert_eq!(got.extra_fee, 50);
    let invalid = [extras[1], extras[1]];
    assert_eq!(
        near_limit(1_737, false, &invalid, 1_000),
        Err(BumpError::Selection(Error::Duplicate(extras[1].outpoint)))
    );
}

#[test]
fn unpayable_overweight_prefixes_preserve_the_best_standard_gap_and_frozen_list() {
    let extras = [coin(2_000, 5_000), coin(2_001, 5_000)];
    for (count, shortfall) in [(1_737, 95_049), (1_738, 99_991)] {
        assert_eq!(
            near_limit(count, false, &extras, 2_000),
            Err(BumpError::NoCoins { shortfall })
        );
        assert_eq!(
            near_limit(count, true, &extras, 2_000),
            Err(BumpError::Selection(Error::Frozen(vec![
                coin(0, 10_000).outpoint
            ])))
        );
    }
    let payable = [coin(2_000, 60_000), coin(2_001, 50_000)];
    assert_eq!(
        near_limit(1_738, false, &payable, 2_000),
        Err(BumpError::Selection(Error::TooLarge))
    );
}

#[test]
fn a_later_requirement_over_the_cap_preserves_the_gap_and_frozen_list() {
    let extras: Vec<_> = (1..=4).map(|i| coin(i, 120)).collect();
    for frozen in [false, true] {
        let input = Coin {
            frozen,
            ..coin(0, MAX_MONEY - 500)
        };
        let old = Original {
            recipient_sigops: 0,
            inputs: &[input],
            recipients: &[pay(MAX_MONEY - 650)],
            tx: TxFee {
                fee: 150,
                weight: 444,
            },
        };
        let got = rbf(old, &[], &extras, rate(2_000), rate(100));
        let expected = if frozen {
            BumpError::Selection(Error::Frozen(vec![input.outpoint]))
        } else {
            BumpError::NoCoins { shortfall: 58 }
        };
        assert_eq!(got, Err(expected));
    }
}

#[test]
fn a_hypothetical_change_cost_above_supply_does_not_block_exact_funding() {
    let old = Original {
        recipient_sigops: 0,
        inputs: &[coin(0, 2_079_000_000_001_001)],
        recipients: &[Recipient {
            script: Script::Witness(22),
            ..pay(1_000)
        }],
        tx: TxFee {
            fee: 142,
            weight: 568,
        },
    };
    // At this rate 99 vB fits the supply, but making and spending change costs 101 vB.
    let descendant = Descendant {
        tx: TxFee {
            fee: 1_365_000_000_000_000,
            weight: 260,
        },
        vbytes: 65,
    };
    let got = rbf(old, &[descendant], &[], rate(1_000), rate(100)).unwrap();
    assert_eq!(got.fee, 2_079_000_000_000_001);
    assert_eq!((got.weight, got.extra_fee), (396, 0));
}

#[test]
fn a_wider_input_count_cannot_inflate_the_replacement_shortfall() {
    let inputs: Vec<_> = (0..252).map(|i| coin(i, 1_000)).collect();
    let old = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &[pay(237_456)],
        tx: TxFee {
            fee: 14_544,
            weight: 58_174,
        },
    };
    let bump = |extras: &[Coin]| rbf(old, &[], extras, rate(10_000_000), rate(100));
    // The 253rd input adds 590,000 sat to the fee.
    assert_eq!(bump(&[coin(252, 585_000)]), bump(&[]));
    let both = [coin(252, 589_000), coin(253, 589_000)];
    assert_eq!(
        bump(&both),
        Err(BumpError::NoCoins {
            shortfall: 145_417_456
        })
    );
}

#[test]
fn overweight_change_does_not_hide_a_smaller_top_up() {
    let coins = [coin(1_737, 20_000), coin(1_738, 10_000)];
    let got = near_limit(1_737, false, &coins, 1_000).unwrap();
    assert_eq!((got.weight, got.fee), (399_962, 109_933));
    assert_eq!(got.inputs.last(), Some(&coins[1]));
}

#[test]
fn a_hypothetical_overweight_change_output_cannot_block_an_exact_replacement() {
    // The replacement pays exactly 10,000 sat more. Only the change form is too heavy.
    let got = near_limit(1_737, false, &[coin(1_737, 10_000)], 1_000).unwrap();
    assert_eq!((got.weight, got.fee), (399_962, 109_933));
    assert_eq!(got.outputs.len(), 1);
    let too_large = near_limit(1_737, false, &[coin(1_737, 20_000)], 1_000);
    assert_eq!(too_large, Err(BumpError::Selection(Error::TooLarge)));
}
