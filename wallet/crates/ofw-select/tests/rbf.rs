mod common;
#[path = "common/pending.rs"]
mod pending;

use common::{coin, pay, rate};
use ofw_select::bump::{
    rbf, BumpError, Original, TxFee, DEFAULT_INCREMENTAL_RELAY_SAT_PER_KVB, MAX_EVICTIONS,
};
use ofw_select::{Coin, Error, FeeRate, Recipient, Script, MAX_MONEY};

fn tx(fee: u64, weight: u64) -> TxFee {
    TxFee { fee, weight }
}

fn original<'a>(inputs: &'a [Coin], recipients: &'a [Recipient], tx: TxFee) -> Original<'a> {
    Original {
        inputs,
        recipients,
        tx,
    }
}

fn increment() -> FeeRate {
    rate(DEFAULT_INCREMENTAL_RELAY_SAT_PER_KVB)
}

#[test]
fn replacement_keeps_all_recipients_in_order_and_spends_change_first() {
    let inputs = [coin(2, 10_000)];
    let recipients = [
        Recipient {
            script: Script::Witness(22),
            value: 2_000,
        },
        Recipient {
            script: Script::Legacy(25),
            value: 3_000,
        },
    ];
    // 42 + 230 + 124 + 136 + 172 = 704 WU. 176 vB at 1,501 sat/kvB costs 265 sat.
    let old = original(&inputs, &recipients, tx(176, 704));
    let paid = rbf(old, &[], &[coin(0, 50_000)], rate(1_501), increment()).unwrap();
    assert_eq!(paid.inputs, inputs);
    assert_eq!((paid.weight, paid.fee), (704, 265));
    assert_eq!(paid.outputs.len(), 3);
    for (output, recipient) in paid.outputs.iter().zip(recipients) {
        assert_eq!(
            (output.script, output.value),
            (recipient.script, recipient.value)
        );
        assert!(!output.is_change);
    }
    assert_eq!(paid.outputs[2].value, 4_735);
    assert_eq!(paid.outputs[2].script, Script::P2TR);
    assert!(paid.outputs[2].is_change);
}

#[test]
fn meets_the_absolute_fee_exactly_and_uses_the_callers_increment() {
    assert_eq!(DEFAULT_INCREMENTAL_RELAY_SAT_PER_KVB, 100);
    let inputs = [coin(0, 10_000)];
    let recipients = [pay(8_000)];
    let old = original(&inputs, &recipients, tx(154, 616));
    let descendants = [tx(44, 444), tx(50, 444)];
    for (incremental, fee) in [(increment(), 264), (rate(1_500), 479)] {
        // Eviction fees total 248. The 154-vB replacement adds 16 or 231 sat.
        let got = rbf(old, &descendants, &[], rate(1_000), incremental).unwrap();
        assert_eq!(got.fee, fee);
        assert_eq!(got.outputs[1].value, 2_000 - fee);
    }
}

#[test]
fn replacement_strictly_beats_each_descendant_using_rounded_virtual_sizes() {
    let inputs = [coin(0, 10_000)];
    let recipients = [pay(8_000)];
    let old = original(&inputs, &recipients, tx(154, 616));
    // 401 WU rounds to 101 vB. Matching 505/101 sat/vB would cost exactly 770 sat.
    for descendants in [[tx(505, 401), tx(20, 444)], [tx(20, 444), tx(505, 401)]] {
        let got = rbf(old, &descendants, &[], rate(1_000), increment()).unwrap();
        assert_eq!((got.fee, got.weight), (771, 616));
    }
}

#[test]
fn consumes_change_and_reprices_the_smaller_replacement_before_adding_inputs() {
    for (value, extra) in [(1_444, 0), (1_500, 56)] {
        let inputs = [coin(0, value)];
        let recipients = [pay(1_000)];
        let old = original(&inputs, &recipients, tx(100, 616));
        let got = rbf(old, &[], &[coin(1, 5_000)], rate(4_000), increment()).unwrap();
        assert_eq!(got.inputs, inputs);
        assert_eq!(got.outputs.len(), 1);
        assert_eq!(
            (got.weight, got.fee, got.extra_fee),
            (444, 444 + extra, extra)
        );
    }
}

#[test]
fn adds_confirmed_economic_inputs_in_selector_order_and_beats_the_original_rate() {
    let inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients, tx(111, 444));
    let mut pool = [
        coin(9, 1_000),
        coin(8, 1_000),
        coin(1, 3_000),
        coin(2, 2_000),
        coin(3, 58),
    ];
    pool[2].frozen = true;
    pool[3] = pending::coin(2, 2_000);
    let got = rbf(old, &[], &pool, rate(1_000), increment()).unwrap();
    // The original paid 1 sat/vB. 846 WU rounds to 212 vB, so 212 sat is insufficient.
    assert_eq!(got.inputs, [inputs[0], pool[1]]);
    assert_eq!((got.weight, got.fee), (846, 213));
    assert_eq!(got.outputs[1].value, 898);
    pool.reverse();
    assert_eq!(rbf(old, &[], &pool, rate(1_000), increment()).unwrap(), got);
}

#[test]
fn unavailable_inputs_never_cover_a_shortfall_and_frozen_originals_block_replacement() {
    let mut inputs = [coin(0, 1_111)];
    let recipients = [pay(1_000)];
    let mut pool = [coin(1, 2_000), coin(2, 2_000), coin(3, 58)];
    pool[0].frozen = true;
    pool[1] = pending::coin(2, 2_000);
    let old = original(&inputs, &recipients, tx(111, 444));
    assert_eq!(
        rbf(old, &[], &pool, rate(1_000), increment()),
        Err(BumpError::NoCoins { shortfall: 12 })
    );
    inputs[0].frozen = true;
    let frozen = original(&inputs, &recipients, tx(111, 444));
    assert_eq!(
        rbf(frozen, &[], &[coin(1, 3_000)], rate(1_000), increment()),
        Err(BumpError::Selection(Error::Frozen(vec![
            inputs[0].outpoint
        ])))
    );
}

#[test]
fn eviction_limit_includes_the_original() {
    assert_eq!(MAX_EVICTIONS, 100);
    let inputs = [coin(0, 10_000)];
    let recipients = [pay(8_000)];
    let old = original(&inputs, &recipients, tx(154, 616));
    let descendants = [tx(1, 444); 100];
    let got = rbf(old, &descendants[..99], &[], rate(1_000), increment()).unwrap();
    assert_eq!(got.fee, 269);
    assert_eq!(
        rbf(old, &descendants, &[], rate(1_000), increment()),
        Err(BumpError::TooManyEvictions { count: 101 })
    );
}

#[test]
fn invalid_weights_and_inconsistent_originals_are_rejected() {
    let coins = [coin(0, 10_000)];
    let recipients = [pay(8_000)];
    let old = original(&coins, &recipients, tx(154, 616));
    for weight in [0, 400_001, u64::MAX] {
        assert!(rbf(old, &[tx(1, weight)], &[], rate(1_000), increment()).is_err());
    }
    for invalid in [tx(154, 444), tx(2_001, 616), tx(1_999, 616), tx(154, 0)] {
        let bad = original(&coins, &recipients, invalid);
        assert!(rbf(bad, &[], &[], rate(1_000), increment()).is_err());
    }
    assert!(rbf(
        original(&[], &recipients, tx(0, 444)),
        &[],
        &[],
        rate(1_000),
        increment()
    )
    .is_err());
    assert!(rbf(
        original(&coins, &[pay(329)], tx(154, 616)),
        &[],
        &[],
        rate(1_000),
        increment()
    )
    .is_err());
}

#[test]
fn replacement_checks_money_sums_and_disjoint_outpoints_even_with_enough_change() {
    let coins = [coin(0, 10_000)];
    let recipients = [pay(8_000)];
    let old = original(&coins, &recipients, tx(154, 616));
    let bump = |descendants: &[TxFee], available: &[Coin]| {
        rbf(old, descendants, available, rate(1_000), increment())
    };
    let bad = Err(BumpError::Selection(Error::AmountOutOfRange));
    for fee in [MAX_MONEY - 154, MAX_MONEY, u64::MAX] {
        assert_eq!(bump(&[tx(fee, 444)], &[]), bad);
    }
    assert_eq!(bump(&[], &[coin(2, MAX_MONEY)]), bad);
    assert_eq!(
        bump(&[], &coins),
        Err(BumpError::Selection(Error::Duplicate(coins[0].outpoint)))
    );
    assert!(bump(&[], &[coin(2, 1_000); 2]).is_err());
}

#[test]
fn added_inputs_reprice_the_absolute_cost_and_the_compact_count() {
    let inputs: Vec<_> = (0..252).map(|i| coin(i, 1_000)).collect();
    let recipients = [pay(237_456)];
    let old = original(&inputs, &recipients, tx(14_544, 58_174));
    // At 253 inputs the wider count and a change output bring the total to 58,584 WU.
    let got = rbf(old, &[], &[coin(252, 10_000)], rate(1_000), increment()).unwrap();
    assert_eq!(got.inputs.len(), 253);
    assert_eq!(got.weight, 58_584);
    assert_eq!(got.fee, 14_544 + 1_465);
    assert_eq!(got.outputs[1].value, 8_535);
}

#[test]
fn extra_inputs_cannot_exceed_the_standard_weight_limit() {
    let inputs: Vec<_> = (0..1_738).map(|i| coin(i, 10_000)).collect();
    let recipients = [pay(17_280_009)];
    let old = original(&inputs, &recipients, tx(99_991, 399_962));
    let got = rbf(old, &[], &[coin(1_738, 500_000)], rate(2_000), increment());
    assert_eq!(got, Err(BumpError::Selection(Error::TooLarge)));
}

#[test]
fn keep_an_exactly_spendable_change_output() {
    let inputs = [coin(0, 1_638)];
    let recipients = [pay(1_000)];
    let old = original(&inputs, &recipients, tx(154, 616));
    let got = rbf(old, &[], &[], rate(2_000), increment()).unwrap();
    assert_eq!(got.outputs[1].value, 330);
    assert_eq!(got.fee, 308);
}

#[test]
fn replacement_rejects_script_size_overflow() {
    let recipients = [Recipient {
        value: 8_000,
        script: Script::Legacy(u64::MAX),
    }];
    let inputs = [coin(0, 10_000)];
    let old = original(&inputs, &recipients, tx(154, 616));
    assert_eq!(
        rbf(old, &[], &[], rate(2_000), increment()),
        Err(BumpError::Selection(Error::Overflow))
    );
}

#[test]
fn a_hypothetical_overweight_change_output_cannot_block_an_exact_replacement() {
    let inputs: Vec<_> = (0..1_737).map(|i| coin(i, 10_000)).collect();
    let recipients = [pay(17_270_067)];
    let old = original(&inputs, &recipients, tx(99_933, 399_732));
    // The replacement pays exactly 10,000 sat more. Only the change form is too heavy.
    let got = rbf(old, &[], &[coin(1_737, 10_000)], rate(1_000), increment()).unwrap();
    assert_eq!((got.weight, got.fee), (399_962, 109_933));
    assert_eq!(got.outputs.len(), 1);
    let too_large = rbf(old, &[], &[coin(1_737, 20_000)], rate(1_000), increment());
    assert_eq!(too_large, Err(BumpError::Selection(Error::TooLarge)));
}

#[test]
fn replacement_strictly_increases_whole_satoshis_per_kvb() {
    let inputs: Vec<_> = (0..17).map(|i| coin(i, 6_490)).collect();
    let recipients = [pay(100_020)];
    let old = original(&inputs, &recipients, tx(10_310, 4_124));
    // 11,321 sat at 1,132 vB still displays the original 10,000 sat/kvB.
    let got = rbf(old, &[], &[coin(17, 2_000)], rate(1_000), increment()).unwrap();
    assert_eq!((got.weight, got.fee), (4_526, 11_322));
    assert_eq!(got.rate.sat_per_kvb, 10_001);
}

#[test]
fn rounding_virtual_bytes_cannot_hide_a_lower_rate_per_weight_unit() {
    let inputs = [coin(0, 5_000), coin(1, 5_338)];
    let recipients = [pay(10_000)];
    let old = original(&inputs, &recipients, tx(338, 674));
    // 539 / 269 beats 338 / 169, but 539 / 1,076 falls below 338 / 674.
    let got = rbf(old, &[], &[coin(2, 2_000)], rate(2_001), increment()).unwrap();
    assert_eq!((got.weight, got.fee), (1_076, 540));
}

#[test]
fn overweight_change_does_not_hide_a_smaller_top_up() {
    let inputs: Vec<_> = (0..1_737).map(|i| coin(i, 10_000)).collect();
    let recipients = [pay(17_270_067)];
    let old = original(&inputs, &recipients, tx(99_933, 399_732));
    let coins = [coin(1_737, 20_000), coin(1_738, 10_000)];
    let got = rbf(old, &[], &coins, rate(1_000), increment()).unwrap();
    assert_eq!((got.weight, got.fee), (399_962, 109_933));
    assert_eq!(got.inputs.last(), Some(&coins[1]));
}
