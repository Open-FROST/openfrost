mod common;
#[path = "common/pending.rs"]
mod pending;

use common::{coin, pay, rate};
use ofw_select::bump::{cpfp, BumpError, Parent, TxFee, TxVersion, DEFAULT_MIN_RELAY_SAT_PER_KVB};
use ofw_select::{Coin, Error, FeeRate, Script, MAX_MONEY};

fn output(value: u64) -> Coin {
    pending::coin(0, value)
}

fn parent() -> Parent {
    Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
        vbytes: 154,
    }
}

fn relay() -> FeeRate {
    rate(DEFAULT_MIN_RELAY_SAT_PER_KVB)
}

#[test]
fn exact_parent_output_leaves_one_spendable_wallet_output() {
    // 154 + 111 = 265 vB. At 2 sat/vB the child needs 530 - 154 = 376 sat.
    let got = cpfp(parent(), output(706), &[], rate(2_000), relay()).unwrap();
    assert_eq!(got.inputs, [output(706)]);
    assert_eq!((got.weight, got.fee, got.extra_fee), (444, 376, 0));
    assert_eq!(got.outputs.len(), 1);
    assert_eq!(got.outputs[0].value, pay(330).value);
    assert_eq!(got.outputs[0].script, Script::P2TR);
    assert!(!got.outputs[0].is_change);
}

#[test]
fn one_sat_below_child_fee_and_dust_is_too_small() {
    let mut frozen = coin(1, 2_000);
    frozen.frozen = true;
    let pending = pending::coin(2, 2_000);
    for extra in [&[][..], &[frozen, pending, coin(3, 116)][..]] {
        let got = cpfp(parent(), output(705), extra, rate(2_000), relay());
        assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall: 1 }));
    }
}

#[test]
fn parent_overpayment_never_waives_the_child_relay_minimum() {
    assert_eq!(DEFAULT_MIN_RELAY_SAT_PER_KVB, 100);
    let rich = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 1_000,
            weight: 616,
        },
        vbytes: 154,
    };
    for (minimum, fee) in [(relay(), 12), (rate(1_501), 167)] {
        let got = cpfp(
            rich,
            output(1_000),
            &[coin(3, 50_000)],
            rate(1_000),
            minimum,
        )
        .unwrap();
        assert_eq!(got.fee, fee);
        assert_eq!(got.outputs[0].value, 1_000 - fee);
        assert_eq!(got.inputs, [output(1_000)]);
    }
}

#[test]
fn top_up_with_confirmed_coins_and_round_each_package_member_separately() {
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 100,
            weight: 613,
        },
        vbytes: 154,
    };
    let mut coins = [coin(1, 2_000), coin(2, 1_000), coin(3, 3_000)];
    coins[0].frozen = true;
    coins[2] = pending::coin(3, 3_000);
    // 154 + 169 = 323 vB. Adding the weights before rounding would give only 322 vB.
    let got = cpfp(parent, output(400), &coins, rate(2_001), relay()).unwrap();
    assert_eq!(got.inputs, [output(400), coins[1]]);
    assert_ne!(got.inputs[0].outpoint.txid, got.inputs[1].outpoint.txid);
    assert_eq!((got.weight, got.fee), (674, 547));
    assert_eq!(got.outputs[0].value, 853);
}

#[test]
fn frozen_parent_output_blocks_the_child_even_with_extra_coins() {
    let mut frozen = output(1_000);
    frozen.frozen = true;
    assert_eq!(
        cpfp(parent(), frozen, &[coin(1, 1_000)], rate(2_000), relay()),
        Err(BumpError::Selection(Error::Frozen(vec![frozen.outpoint])))
    );
}

#[test]
fn only_an_unconfirmed_parent_can_use_the_package_calculation() {
    assert_eq!(
        cpfp(parent(), coin(0, 1_000), &[], rate(2_000), relay()),
        Err(BumpError::ConfirmedParent)
    );
    for weight in [0, 400_001, u64::MAX] {
        let invalid = Parent {
            version: TxVersion::V2,
            tx: TxFee { fee: 1_000, weight },
            ..parent()
        };
        assert_eq!(
            cpfp(invalid, output(2_000), &[], rate(2_000), relay()),
            Err(BumpError::InvalidWeight)
        );
    }
}

#[test]
fn child_rejects_duplicate_inputs_and_amounts_over_the_money_cap() {
    let invalid = Err(BumpError::Selection(Error::AmountOutOfRange));
    for fee in [MAX_MONEY, MAX_MONEY + 1, u64::MAX] {
        let over = Parent {
            version: TxVersion::V2,
            tx: TxFee { fee, weight: 616 },
            ..parent()
        };
        assert_eq!(cpfp(over, output(706), &[], rate(2_000), relay()), invalid);
    }
    assert_eq!(
        cpfp(parent(), output(MAX_MONEY + 1), &[], rate(2_000), relay()),
        invalid
    );
    assert_eq!(
        cpfp(
            parent(),
            output(706),
            &[coin(1, MAX_MONEY)],
            rate(2_000),
            relay()
        ),
        invalid
    );
    let duplicate = output(706);
    assert_eq!(
        cpfp(parent(), output(706), &[duplicate], rate(2_000), relay()),
        Err(BumpError::Selection(Error::Duplicate(duplicate.outpoint)))
    );
}

#[test]
fn additional_coins_must_also_pay_for_their_own_weight() {
    let extras = [coin(2, 200), coin(1, 200)];
    // One addition leaves 208 sat, two leave 294 sat. The target is 2 sat/vB.
    assert_eq!(
        cpfp(parent(), output(500), &extras, rate(2_000), relay()),
        Err(BumpError::OutputTooSmall { shortfall: 36 })
    );
    let child = cpfp(parent(), output(536), &extras, rate(2_000), relay()).unwrap();
    assert_eq!(child.inputs, [output(536), extras[1], extras[0]]);
    assert_eq!(child.fee, 606);
    assert_eq!(child.outputs[0].value, 330);
}

#[test]
fn child_stops_at_the_standard_weight_limit() {
    let extras: Vec<_> = (1..=2_000).map(|i| coin(i, 581_000)).collect();
    let big = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 0,
            weight: 4_000,
        },
        vbytes: 1_000,
    };
    let got = cpfp(big, output(500), &extras, rate(10_000_000), relay());
    assert_eq!(got, Err(BumpError::Selection(Error::TooLarge)));
}

#[test]
fn parent_sigops_can_increase_the_package_size_and_fee() {
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 200,
            weight: 600,
        },
        vbytes: 200,
    };
    let got = cpfp(parent, output(1_000), &[], rate(2_000), relay()).unwrap();
    assert_eq!((got.fee, got.outputs[0].value), (422, 578));
    assert_eq!((got.rate.fee, got.rate.vbytes), (622, 311));
    assert_eq!(got.rate.sat_per_kvb, 2_000);
}

#[test]
fn parent_vsize_must_cover_its_rounded_weight() {
    for vbytes in [0, 153] {
        let parent = Parent {
            version: TxVersion::V2,
            tx: TxFee {
                fee: 100,
                weight: 613,
            },
            vbytes,
        };
        let got = cpfp(parent, output(1_000), &[], rate(2_000), relay());
        assert_eq!(got, Err(BumpError::InvalidParentSize));
    }
}

#[test]
fn package_size_includes_the_last_added_input() {
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 100_000,
            weight: 400_000,
        },
        vbytes: 100_000,
    };
    let coins: Vec<_> = (1..=17).map(|i| coin(i, 6_000)).collect();
    // The first funded child has 18 inputs and needs 1,089 vB.
    let got = cpfp(parent, output(1_000), &coins, rate(2_000), relay());
    assert_eq!(got, Err(BumpError::PackageTooLarge));
}

#[test]
fn a_package_can_use_exactly_the_mempool_limit() {
    let bump = |vbytes| {
        let parent = Parent { vbytes, ..parent() };
        cpfp(parent, output(300_000), &[], rate(2_000), relay())
    };
    assert_eq!(bump(100_889).unwrap().rate.vbytes, 101_000);
    for size in [100_890, u64::MAX] {
        assert_eq!(bump(size), Err(BumpError::PackageTooLarge));
    }
}

#[test]
fn an_unfunded_oversized_package_preserves_the_standard_gap_and_frozen_parent() {
    let large = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 100,
            weight: 616,
        },
        vbytes: 100_850,
    };
    let mut required = output(500);
    let extras = [coin(1, 117)];
    let got = cpfp(large, required, &extras, rate(2_000), relay());
    assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall: 201_652 }));
    required.frozen = true;
    let got = cpfp(large, required, &extras, rate(2_000), relay());
    assert_eq!(
        got,
        Err(BumpError::Selection(Error::Frozen(vec![required.outpoint])))
    );
}

#[test]
fn an_unfunded_overweight_child_keeps_the_last_standard_gap() {
    let extras: Vec<_> = (1..=2_000).map(|i| coin(i, 580_001)).collect();
    let parent = Parent {
        version: TxVersion::V2,
        tx: TxFee {
            fee: 0,
            weight: 4_000,
        },
        vbytes: 1_000,
    };
    let got = cpfp(parent, output(500), &extras, rate(10_000_000), relay());
    let shortfall = 330 + 100_991 * 10_000 - 500 - 1_737 * 580_001;
    assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall }));
}

#[test]
fn a_wider_input_count_cannot_inflate_the_child_shortfall() {
    // At 252 inputs the child needs 147,156 sat. The next coin adds 581
    // sat but increases the fee by 590 sat because the input count grows.
    let extras: Vec<_> = (1..=252).map(|i| coin(i, 581)).collect();
    let got = cpfp(parent(), output(900), &extras, rate(10_000), relay());
    assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall: 425 }));
}
