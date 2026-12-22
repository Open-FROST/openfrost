mod common;

use common::{coin, pay, rate};
use ofw_select::{automatic, Coin, Error, Policy, Recipient, Script, MAX_MONEY};

fn pool(size: u32) -> Vec<Coin> {
    (0..size).map(|i| coin(i, 1_000)).collect()
}

#[test]
fn a_large_unfunded_pool_reports_the_best_standard_shortfall() {
    let coins = pool(1_739);
    for count in [1_738, 1_739] {
        let got = automatic(
            &coins[..count],
            &[pay(10_000_000)],
            rate(1_000),
            Policy::ConfirmedOnly,
        );
        assert_eq!(
            got,
            Err(Error::Insufficient {
                shortfall: 8_361_991
            })
        );
    }
}

#[test]
fn an_overweight_prefix_must_cover_the_full_fee_to_explain_failure() {
    let coins = pool(1_740);
    let select = |amount| automatic(&coins, &[pay(amount)], rate(1_000), Policy::ConfirmedOnly);
    // Only the last prefix can cover this payment and its 100,106 sat fee.
    assert_eq!(select(1_639_894), Err(Error::TooLarge));
    assert_eq!(
        select(1_639_895),
        Err(Error::Insufficient { shortfall: 1_886 })
    );
}

#[test]
fn a_later_fee_above_the_money_limit_preserves_the_funding_gap() {
    for (size, sats, headroom, available) in [(4, 2_000, 500, 3_048), (253, 1_000, 14_602, 252_058)]
    {
        let got = automatic(
            &pool(size),
            &[pay(MAX_MONEY - headroom)],
            rate(sats),
            Policy::ConfirmedOnly,
        );
        assert_eq!(
            got,
            Err(Error::Insufficient {
                shortfall: MAX_MONEY - available
            })
        );
    }
}

#[test]
fn invalid_single_input_requirements_still_report_the_limit() {
    let large = Recipient {
        script: Script::Legacy(100_000),
        ..pay(400_000)
    };
    for coins in [pool(0), pool(2)] {
        let select =
            |recipient| automatic(&coins, &[recipient], rate(1_000), Policy::ConfirmedOnly);
        assert_eq!(select(large), Err(Error::TooLarge));
        assert_eq!(select(pay(MAX_MONEY - 110)), Err(Error::AmountOutOfRange));
    }
}
