mod common;

use common::{coin, pay, rate};
use ofw_select::{
    automatic, manual, send_max, Coin, Error, Method, Policy, Recipient, Script,
    MAX_STANDARD_TX_WEIGHT,
};

fn pool(size: u32) -> Vec<Coin> {
    (0..size).map(|i| coin(i, 10_000)).collect()
}

#[test]
fn overweight_exact_match_cannot_displace_a_single_viable_coin() {
    let mut coins: Vec<_> = (0..20_000).map(|i| coin(i, 1_000)).collect();
    coins.push(coin(20_000, 19_000_000));
    let paid = automatic(
        &coins,
        &[pay(18_849_944)],
        rate(1_000),
        Policy::ConfirmedOnly,
    )
    .unwrap();
    assert_eq!(paid.weight, 616);
    assert_eq!(paid.method, Method::LargestFirst);
    assert_eq!(paid.change(), Some(149_902));
}

#[test]
fn sweep_uses_the_largest_coins_that_fit_and_excludes_ineligible_coins() {
    let mut coins = pool(2_000);
    coins[1_999].value += 1;
    coins[1_998].frozen = true;
    coins[1_997].confirmed = false;
    coins[1_996].value = 580;
    let paid = send_max(&coins, Script::P2TR, rate(10_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.coins.len(), 1_738);
    assert_eq!(paid.coins[0], coins[1_999]);
    assert_eq!(paid.coins.last(), Some(&coins[1_736]));
    assert_eq!(paid.weight, 399_962);
    assert_eq!(paid.skipped_inputs, 259);
    assert_eq!(paid.fee, 999_910);
    assert_eq!(paid.sent, 16_380_091);
}

#[test]
fn refuse_overweight_manual_picks_and_largest_first_prefixes() {
    let coins = pool(1_739);
    let outputs = [pay(17_289_950)];
    assert_eq!(
        manual(&coins, &outputs, rate(1_000)).unwrap_err(),
        Error::TooLarge
    );
    assert_eq!(
        automatic(&coins, &outputs, rate(1_000), Policy::ConfirmedOnly).unwrap_err(),
        Error::TooLarge
    );
}

#[test]
fn an_overweight_probe_keeps_the_first_funded_prefix_fee_error() {
    let recipients = [pay(1_000); 2_323];
    let coins = [coin(0, 2_423_061), coin(1, 100)];
    for count in [1, 2] {
        let got = automatic(
            &coins[..count],
            &recipients,
            rate(1_000),
            Policy::ConfirmedOnly,
        );
        assert_eq!(
            got,
            Err(Error::ExcessFee {
                extra_fee: 102,
                change_cost: 101
            })
        );
    }
}

#[test]
fn a_large_pool_can_pay_the_fee_but_cannot_make_change_within_the_limit() {
    let coins = pool(1_739);
    let recipients = [pay(17_279_800)];
    let picked = manual(&coins[..1_738], &recipients, rate(1_000)).unwrap();
    assert_eq!(picked.weight, 399_962);
    assert_eq!(picked.extra_fee, 209);
    assert_eq!(
        automatic(&coins, &recipients, rate(1_000), Policy::ConfirmedOnly),
        Err(Error::ExcessFee {
            extra_fee: 209,
            change_cost: 101
        })
    );
}

#[test]
fn change_cannot_make_a_standard_transaction_overweight() {
    let coins = pool(1_738);
    let exact = manual(&coins, &[pay(17_280_009)], rate(1_000)).unwrap();
    assert_eq!(exact.weight, 399_962);
    assert_eq!(
        manual(&coins, &[pay(1_000)], rate(1_000)).unwrap_err(),
        Error::TooLarge
    );
}

#[test]
fn the_weight_limit_includes_script_lengths_and_accepts_equality() {
    let coins = pool(1_737);
    let pay_script = |len| Recipient {
        script: Script::Legacy(len),
        value: 17_270_000,
    };
    let exact = manual(&coins, &[pay_script(101)], rate(1_000)).unwrap();
    assert_eq!(MAX_STANDARD_TX_WEIGHT, 400_000);
    assert_eq!(exact.weight, MAX_STANDARD_TX_WEIGHT);
    assert_eq!(
        send_max(
            &[coin(0, 1_000_000)],
            Script::Legacy(100_000),
            rate(1),
            Policy::ConfirmedOnly
        )
        .unwrap_err(),
        Error::TooLarge
    );
    assert_eq!(
        manual(&coins, &[pay_script(102)], rate(1)).unwrap_err(),
        Error::TooLarge
    );
}
