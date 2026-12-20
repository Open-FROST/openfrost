mod common;
#[path = "common/pending.rs"]
mod pending;

use common::{coin, pay, rate};
use ofw_select::bump::{cpfp, rbf, BumpError, Original, Parent, TxFee, TxVersion};
use ofw_select::{Coin, Error};

fn frozen(index: u32, value: u64) -> Coin {
    Coin {
        frozen: true,
        ..coin(index, value)
    }
}

#[test]
fn frozen_inputs_cannot_hide_an_invalid_original() {
    let inputs = [frozen(0, 10_000)];
    for (amount, weight) in [(8_000, 444), (10_000, 616), (9_845, 616)] {
        let old = Original {
            recipient_sigops: 0,
            inputs: &inputs,
            recipients: &[pay(amount)],
            tx: TxFee { fee: 154, weight },
        };
        let got = rbf(old, &[], &[], rate(2_000), rate(100));
        assert_eq!(got, Err(BumpError::InvalidOriginal));
    }
}

#[test]
fn frozen_inputs_cannot_hide_an_overweight_replacement_or_change() {
    let mut inputs: Vec<_> = (0..1_738).map(|i| coin(i, 10_000)).collect();
    inputs[0].frozen = true;
    for (count, amount, fee, weight) in [
        (1_738, 17_280_009, 99_991, 399_962),
        (1_737, 17_270_067, 99_933, 399_732),
    ] {
        let old = Original {
            recipient_sigops: 0,
            inputs: &inputs[..count],
            recipients: &[pay(amount)],
            tx: TxFee { fee, weight },
        };
        let got = rbf(old, &[], &[coin(1_738, 500_000)], rate(2_000), rate(100));
        assert_eq!(got, Err(BumpError::Selection(Error::TooLarge)));
    }
}

#[test]
fn package_and_child_size_errors_precede_frozen_parent_errors() {
    let output = Coin {
        frozen: true,
        ..pending::coin(0, 500)
    };
    for (vbytes, value, error) in [
        (100_000, 1_200_000, BumpError::PackageTooLarge),
        (1_000, 581_000, BumpError::Selection(Error::TooLarge)),
    ] {
        let extras: Vec<_> = (1..=2_000).map(|i| coin(i, value)).collect();
        let parent = Parent {
            version: TxVersion::V2,
            tx: TxFee {
                fee: 0,
                weight: vbytes * 4,
            },
            vbytes,
        };
        let got = cpfp(parent, output, &extras, rate(10_000_000), rate(100));
        assert_eq!(got, Err(error));
    }
}

#[test]
fn a_valid_shortfall_still_lists_frozen_outpoints_in_original_order() {
    let inputs = [frozen(3, 5_000), frozen(1, 5_169)];
    let old = Original {
        recipient_sigops: 0,
        inputs: &inputs,
        recipients: &[pay(10_000)],
        tx: TxFee {
            fee: 169,
            weight: 674,
        },
    };
    let got = rbf(old, &[], &[], rate(2_000), rate(100));
    let blocked = inputs.map(|coin| coin.outpoint).to_vec();
    assert_eq!(got, Err(BumpError::Selection(Error::Frozen(blocked))));
}

fn rich_parent(fee: u64) -> Parent {
    Parent {
        version: TxVersion::V2,
        tx: TxFee { fee, weight: 444 },
        vbytes: 111,
    }
}

#[test]
fn parent_fee_and_child_funds_can_reach_the_supply_cap_but_never_exceed_it() {
    let output = pending::coin(0, 330);
    let bump = |fee| {
        cpfp(
            rich_parent(fee),
            output,
            &[coin(1, 1_000)],
            rate(1_000),
            rate(100),
        )
    };
    let cap = ofw_select::MAX_MONEY;
    let got = bump(cap - 1_330).unwrap();
    assert_eq!((got.fee, got.outputs[0].value), (17, 1_313));
    assert_eq!(got.rate.fee + got.outputs[0].value, cap);
    for fee in [cap - 1_329, cap - 330] {
        assert_eq!(
            bump(fee),
            Err(BumpError::Selection(Error::AmountOutOfRange))
        );
    }
}

#[test]
fn child_pool_cap_includes_unused_coins_before_filtering_or_unfreezing() {
    let parent = rich_parent(ofw_select::MAX_MONEY - 1_000);
    for frozen in [false, true] {
        let output = Coin {
            frozen,
            ..pending::coin(0, 1_000)
        };
        let got = cpfp(parent, output, &[coin(1, 1)], rate(1_000), rate(100));
        assert_eq!(got, Err(BumpError::Selection(Error::AmountOutOfRange)));
    }
}
