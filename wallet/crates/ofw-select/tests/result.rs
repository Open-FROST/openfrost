mod common;

use common::{coin, pay, rate};
use ofw_select::{
    automatic, manual, send_max, transaction_weight, Output, Policy, Recipient, Script, Selection,
    HIGH_FEE_PERCENT, MAX_MONEY,
};

#[test]
fn preserve_recipient_order_and_mark_only_the_final_change_output() {
    let items = [
        Recipient {
            script: Script::Legacy(25),
            value: 5_000,
        },
        pay(1_500),
    ];
    let got = manual(&[coin(0, 10_000)], &items, rate(1_000)).unwrap();
    assert_eq!(got.weight, 752);
    assert_eq!(got.fee, 188);
    assert_eq!(got.sent, 6_500);
    let out = |script, value, is_change| Output {
        script,
        value,
        is_change,
    };
    assert_eq!(
        got.outputs,
        [
            out(Script::Legacy(25), 5_000, false),
            out(Script::P2TR, 1_500, false),
            out(Script::P2TR, 3_312, true),
        ]
    );
    assert!(!got.flags.dropped_change);
    assert!(!got.flags.high_fee);
}

#[test]
fn high_fee_uses_strictly_more_than_ten_percent_of_sent_value() {
    assert_eq!(HIGH_FEE_PERCENT, 10);
    let send = |value| manual(&[coin(0, 50_000)], &[pay(value)], rate(1_000)).unwrap();
    assert!(!send(1_541).flags.high_fee);
    assert!(!send(1_540).flags.high_fee);
    assert!(send(1_539).flags.high_fee);
    assert!(!send(1_539).flags.dropped_change);
    let large = manual(&[coin(0, MAX_MONEY)], &[pay(MAX_MONEY - 111)], rate(1_000)).unwrap();
    assert!(!large.flags.high_fee);
}

#[test]
fn count_dropped_change_in_actual_fee_and_warn_even_for_one_sat() {
    let send = |value| manual(&[coin(0, value)], &[pay(1_110)], rate(1_000)).unwrap();
    let exact = send(1_221);
    assert!(!exact.flags.dropped_change);
    assert!(!exact.flags.high_fee);
    let extra = send(1_222);
    assert!(extra.flags.dropped_change);
    assert!(extra.flags.high_fee);
    assert_eq!(extra.extra_fee, 1);
    assert_eq!(extra.fee, 112);
    assert_eq!(extra.outputs.len(), 1);
    assert!(!extra.outputs[0].is_change);
}

fn check_balance(got: &Selection, rate_sat: u64) {
    let sum_in: u64 = got.coins.iter().map(|c| c.value).sum();
    let sum_out: u64 = got.outputs.iter().map(|o| o.value).sum();
    let sent = got
        .outputs
        .iter()
        .filter(|o| !o.is_change)
        .map(|o| Recipient {
            script: o.script,
            value: o.value,
        })
        .collect::<Vec<_>>();
    let weight = transaction_weight(got.coins.len() as u64, &sent, got.change().is_some()).unwrap();
    assert_eq!(sum_in, sum_out + got.fee);
    assert_eq!(got.weight, weight);
    assert_eq!(got.sent, sum_out - got.change().unwrap_or_default());
    assert_eq!(
        got.fee,
        rate(rate_sat).fee_for_weight(weight).unwrap() + got.extra_fee
    );
    assert_eq!(got.flags.dropped_change, got.extra_fee != 0);
    assert_eq!(got.flags.high_fee, got.fee * 10 > got.sent);
}

#[test]
fn every_mode_balances_inputs_outputs_and_fee() {
    let pool = [coin(1, 4_000), coin(2, 2_500), coin(3, 1_000)];
    let policy = Policy::ConfirmedOnly;
    for sat in [1, 1_000, 1_212, 10_000] {
        for send in [500, 1_111, 2_389, 3_700, 5_900] {
            let manual = manual(&pool, &[pay(send)], rate(sat));
            let auto = automatic(&pool, &[pay(send)], rate(sat), policy);
            if sat == 10_000 && send == 5_900 {
                assert!(manual.is_err() && auto.is_err());
                continue;
            }
            check_balance(&manual.unwrap(), sat);
            check_balance(&auto.unwrap(), sat);
        }
        let max = send_max(&pool, Script::Witness(22), rate(sat), policy).unwrap();
        assert_eq!(max.outputs.len(), 1);
        assert_eq!(max.outputs[0].script, Script::Witness(22));
        assert!(!max.outputs[0].is_change);
        check_balance(&max, sat);
    }
}
