mod common;

use common::{coin, pay, rate};
use ofw_select::{manual, Error, MAX_MONEY};

#[test]
fn manual_keeps_the_picked_order_and_counts_every_input() {
    let mut small = coin(9, 1);
    small.confirmed = false;
    let picks = [small, coin(2, 1_168)];
    let paid = manual(&picks, &[pay(1_000)], rate(1_000)).unwrap();
    assert_eq!(paid.coins, picks);
    assert_eq!(paid.fee, 169);
    assert_eq!(paid.weight, 674);
    assert_eq!(paid.change(), None);
}

#[test]
fn name_every_frozen_pick_in_order_before_testing_funds() {
    let mut picks = [coin(8, 100), coin(5, 10), coin(1, 50)];
    picks[0].frozen = true;
    picks[2].frozen = true;
    let expected = vec![picks[0].outpoint, picks[2].outpoint];
    assert_eq!(
        manual(&picks, &[pay(1_000)], rate(1_000)),
        Err(Error::Frozen(expected))
    );
}

#[test]
fn shortfall_includes_the_exact_changeless_fee() {
    assert_eq!(
        manual(&[coin(0, 1_100)], &[pay(1_000)], rate(1_000)),
        Err(Error::Insufficient { shortfall: 11 })
    );
    assert_eq!(
        manual(&[], &[pay(1_000)], rate(1_000)),
        Err(Error::Insufficient { shortfall: 1_111 })
    );
}

#[test]
fn refuse_duplicate_inputs_and_missing_recipients() {
    let first = coin(0, 5_000);
    let picks = [first, coin(0, 3_000)];
    assert_eq!(
        manual(&picks, &[pay(1_000)], rate(1_000)),
        Err(Error::Duplicate(first.outpoint))
    );
    assert_eq!(manual(&[first], &[], rate(1_000)), Err(Error::NoRecipients));
}

#[test]
fn cap_individual_coins_recipients_totals_and_required_funds() {
    let bad = Err(Error::AmountOutOfRange);
    let max = coin(0, MAX_MONEY);
    let rate = rate(1_000);
    assert_eq!(manual(&[coin(0, MAX_MONEY + 1)], &[pay(400)], rate), bad);
    assert_eq!(manual(&[max, coin(1, 1)], &[pay(400)], rate), bad);
    assert_eq!(manual(&[max], &[pay(MAX_MONEY + 1)], rate), bad);
    assert_eq!(manual(&[max], &[pay(MAX_MONEY), pay(1_000)], rate), bad);
    assert_eq!(manual(&[max], &[pay(MAX_MONEY)], rate), bad);
    assert!(manual(&[max], &[pay(MAX_MONEY - 111)], rate).is_ok());
}

#[test]
fn frozen_picks_cannot_hide_duplicate_outpoints_or_bad_amounts() {
    let mut frozen = coin(0, 1_000);
    frozen.frozen = true;
    let pick = |picks: &[_]| manual(picks, &[pay(1_000)], rate(1_000));
    for other in [frozen, coin(0, 2_000)] {
        assert_eq!(
            pick(&[frozen, other]),
            Err(Error::Duplicate(frozen.outpoint))
        );
    }
    assert_eq!(
        pick(&[frozen, coin(1, MAX_MONEY)]),
        Err(Error::AmountOutOfRange)
    );
    frozen.value = MAX_MONEY + 1;
    assert_eq!(pick(&[frozen]), Err(Error::AmountOutOfRange));
}

#[test]
fn validate_recipients_before_offering_to_unfreeze() {
    let mut frozen = coin(0, 1_000);
    frozen.frozen = true;
    let pick = |outputs: &[_]| manual(&[frozen], outputs, rate(1_000));
    assert_eq!(pick(&[]), Err(Error::NoRecipients));
    assert_eq!(pick(&[pay(MAX_MONEY)]), Err(Error::AmountOutOfRange));
    assert_eq!(pick(&[pay(MAX_MONEY + 1)]), Err(Error::AmountOutOfRange));
    assert_eq!(
        pick(&[pay(329)]),
        Err(Error::Dust {
            index: 0,
            minimum: 330
        })
    );
}

#[test]
fn invalid_weight_cannot_trigger_an_unfreeze_offer() {
    let mut picks: Vec<_> = (0..1_739).map(|i| coin(i, 10_000)).collect();
    picks[0].frozen = true;
    for count in [1_739, 1_738] {
        let result = manual(&picks[..count], &[pay(1_000)], rate(1_000));
        assert_eq!(result.unwrap_err(), Error::TooLarge);
    }
}
