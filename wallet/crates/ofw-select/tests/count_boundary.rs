mod common;

use common::{coin, pay, rate};
use ofw_select::{automatic, send_max, Error, Method, Policy, Script, MAX_MONEY};

#[test]
fn over_cap_probe_preserves_both_exact_and_near_matches() {
    for excess in [0, 4] {
        let mut coins = vec![coin(0, MAX_MONEY - 251_581)];
        coins.extend((1..252).map(|i| coin(i, 1_000)));
        coins.push(coin(252, 581));
        let recipients = [pay(MAX_MONEY - 146_021 - excess)];
        let paid = automatic(&coins, &recipients, rate(10_000), Policy::ConfirmedOnly).unwrap();
        assert_eq!(paid.method, Method::BranchAndBound);
        assert_eq!(paid.coins, coins[..252]);
        assert_eq!(paid.extra_fee, excess);
        assert_eq!(paid.fee, 145_440 + excess);
    }
}

#[test]
fn keep_the_better_sweep_across_the_wider_input_count() {
    let mut coins: Vec<_> = (0..252).map(|i| coin(i, 10_000)).collect();
    for value in [581, 590, 591] {
        coins.truncate(252);
        coins.push(coin(252, value));
        let paid = send_max(&coins, Script::P2TR, rate(10_000), Policy::ConfirmedOnly).unwrap();
        let keep = value > 590;
        assert_eq!(paid.coins.len(), if keep { 253 } else { 252 });
        assert_eq!(paid.sent, if keep { 2_374_561 } else { 2_374_560 });
    }
}

#[test]
fn automatic_shortfall_uses_the_best_payout_across_input_253() {
    let mut coins: Vec<_> = (0..252).map(|i| coin(i, 10_000)).collect();
    coins.push(coin(252, 581));
    let rate = rate(10_000);
    let policy = Policy::ConfirmedOnly;
    let sweep = send_max(&coins, Script::P2TR, rate, policy).unwrap();
    assert_eq!(sweep.sent, 2_374_560);
    let exact = automatic(&coins, &[pay(sweep.sent)], rate, policy).unwrap();
    assert_eq!(exact.coins, sweep.coins);
    assert_eq!(exact.extra_fee, 0);
    assert_eq!(
        automatic(&coins, &[pay(sweep.sent + 1)], rate, policy),
        Err(Error::Insufficient { shortfall: 1 })
    );
}

#[test]
fn later_coins_can_cover_the_cost_of_the_wider_count() {
    let mut coins: Vec<_> = (0..252).map(|i| coin(i, 10_000)).collect();
    coins.extend([coin(252, 586), coin(253, 586)]);
    let paid = send_max(&coins, Script::P2TR, rate(10_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.coins.len(), 254);
    assert_eq!(paid.sent, 2_374_562);
}

#[test]
fn avoid_dust_when_the_last_coin_costs_more_than_it_adds() {
    let mut coins = vec![coin(0, 249)];
    coins.extend((1..253).map(|i| coin(i, 117)));
    let paid = send_max(
        &coins,
        Script::Legacy(25),
        rate(2_000),
        Policy::ConfirmedOnly,
    )
    .unwrap();
    assert_eq!(paid.sent, 546);
    assert_eq!(paid.fee, 29_070);
    assert_eq!(paid.coins, coins[..252]);
}
