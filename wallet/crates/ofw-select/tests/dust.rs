mod common;
use common::{coin, pay, rate};
use ofw_select::{automatic, dust_limit, manual, Error, Policy, Recipient, Script, P2TR_DUST};

#[test]
fn change_must_pay_for_its_weight_and_leave_at_least_330_sats() {
    let min = manual(&[coin(0, 1_484)], &[pay(1_000)], rate(1_000)).unwrap();
    assert_eq!(min.change(), Some(330));
    assert_eq!(min.fee, 154);
    let below = manual(&[coin(0, 1_483)], &[pay(1_000)], rate(1_000)).unwrap();
    assert_eq!(below.change(), None);
    assert_eq!(below.weight, 444);
    assert_eq!(below.fee, 483);
}

#[test]
fn dust_limits_follow_the_recipient_script() {
    for (script, minimum) in [
        (Script::P2TR, 330),
        (Script::Witness(22), 294),
        (Script::Legacy(25), 546),
        (Script::Legacy(23), 540),
        (Script::Legacy(34), 573),
        (Script::Legacy(253), 1_236),
    ] {
        let output = Recipient {
            script,
            value: minimum,
        };
        let low = Recipient {
            script,
            value: minimum - 1,
        };
        let coins = [coin(0, 10_000)];
        assert!(manual(&coins, &[output], rate(1_000)).is_ok());
        assert!(manual(&coins, &[low], rate(1_000)).is_err(), "{script:?}");
        assert!(automatic(&coins, &[low], rate(1_000), Policy::ConfirmedOnly).is_err());
    }
}

#[test]
fn adding_the_253rd_output_costs_two_more_vbytes() {
    let payments = [pay(1_000); 252];
    let change_fee = (42_u64 + 230 + 253 * 172 + 8).div_ceil(4);
    let enough = 252_000 + change_fee + 330;
    let at = manual(&[coin(0, enough)], &payments, rate(1_000)).unwrap();
    assert_eq!(at.change(), Some(330));
    let low = manual(&[coin(0, enough - 1)], &payments, rate(1_000)).unwrap();
    assert_eq!(low.change(), None);
}

#[test]
fn never_burn_non_dust_change_inside_a_high_fee_search_window() {
    // Cost of creating and spending change is 1,010 at this rate.
    let coins = [coin(0, 11_870)];
    let got = automatic(&coins, &[pay(10_000)], rate(10_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(got.change(), Some(330));
    assert_eq!(got.fee, 1_540);
}

#[test]
fn report_the_index_and_dust_floor_of_a_later_recipient() {
    assert_eq!(P2TR_DUST, 330);
    assert_eq!(dust_limit(Script::P2TR), Ok(P2TR_DUST));
    let low = Recipient {
        script: Script::Legacy(25),
        value: 545,
    };
    let got = manual(&[coin(0, 5_000)], &[pay(500), low], rate(1_000));
    assert_eq!(
        got,
        Err(Error::Dust {
            index: 1,
            minimum: 546
        })
    );
}

#[test]
fn report_every_satoshi_of_extra_fee_in_all_three_strategies() {
    let amount = [pay(1_000)];
    for extra in [0, 1, 42, 43, 101, 102, 372] {
        let coins = [coin(0, 1_111 + extra)];
        let manual = manual(&coins, &amount, rate(1_000)).unwrap();
        let auto = automatic(&coins, &amount, rate(1_000), Policy::ConfirmedOnly);
        if extra > 101 {
            assert_eq!(
                auto,
                Err(Error::ExcessFee {
                    extra_fee: extra,
                    change_cost: 101
                })
            );
        } else {
            assert!(auto.is_ok());
        }
        for got in std::iter::once(manual).chain(auto) {
            assert_eq!(got.change(), None);
            assert_eq!(got.extra_fee, extra);
            assert_eq!(got.fee, 111 + extra);
        }
    }
}
