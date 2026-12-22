mod common;

use common::{coin, pay, rate};
use ofw_select::{
    automatic, manual, send_max, transaction_weight, Error, Method, Policy, Recipient, Script,
    MIN_STANDARD_TX_STRIPPED_BYTES,
};

const ANCHOR: Script = Script::Witness(4);

fn payment(script: Script) -> [Recipient; 1] {
    [Recipient {
        script,
        ..pay(1_000)
    }]
}

#[test]
fn manual_refuses_short_payments_before_offering_to_unfreeze() {
    let mut picks = [coin(0, 1_081)];
    for frozen in [false, true] {
        picks[0].frozen = frozen;
        assert_eq!(
            manual(&picks, &payment(ANCHOR), rate(1_000)),
            Err(Error::TooSmall)
        );
    }
}

#[test]
fn automatic_refuses_a_funded_but_undersized_payment() {
    for value in [1_081, 1_300] {
        let got = automatic(
            &[coin(0, value)],
            &payment(ANCHOR),
            rate(1_000),
            Policy::ConfirmedOnly,
        );
        assert_eq!(got, Err(Error::TooSmall));
    }
}

#[test]
fn sweep_needs_a_second_input_for_a_four_byte_script() {
    let picks = [coin(0, 1_081), coin(1, 59)];
    let sweep = |coins: &[_]| send_max(coins, ANCHOR, rate(1_000), Policy::ConfirmedOnly);
    assert_eq!(sweep(&picks[..1]), Err(Error::TooSmall));
    let paid = sweep(&picks).unwrap();
    assert_eq!(paid.coins, picks);
    assert_eq!(paid.sent, 1_001);
    assert_eq!(paid.weight, 554);
}

#[test]
fn all_modes_accept_exactly_sixty_five_stripped_bytes() {
    // Version, counts and locktime take 10 bytes. The input takes 41 and the output takes 14.
    assert_eq!(MIN_STANDARD_TX_STRIPPED_BYTES, 65);
    let script = Script::Witness(5);
    let recipients = payment(script);
    let picks = [coin(0, 1_082)];
    let rate = rate(1_000);
    for result in [
        manual(&picks, &recipients, rate),
        automatic(&picks, &recipients, rate, Policy::ConfirmedOnly),
        send_max(&picks, script, rate, Policy::ConfirmedOnly),
    ] {
        let paid = result.unwrap();
        assert_eq!(paid.weight, 328);
        assert_eq!(paid.fee, 82);
        assert_eq!(paid.sent, 1_000);
    }
}

#[test]
fn skip_a_short_exact_match_and_make_change() {
    let picks = [coin(0, 3_000), coin(1, 1_081)];
    let recipients = payment(ANCHOR);
    assert_eq!(transaction_weight(1, &recipients, false), Ok(324));
    let rate = rate(1_000);
    let auto = automatic(&picks, &recipients, rate, Policy::ConfirmedOnly).unwrap();
    assert_eq!(auto.method, Method::LargestFirst);
    for paid in [auto, manual(&picks[..1], &recipients, rate).unwrap()] {
        assert_eq!(paid.coins, picks[..1]);
        assert_eq!(paid.change(), Some(1_876));
        assert_eq!(paid.fee, 124);
    }
}

#[test]
fn both_search_and_fallback_can_extend_a_short_exact_match() {
    for (second, method, change) in [
        (59, Method::BranchAndBound, None),
        (431, Method::LargestFirst, Some(330)),
    ] {
        let picks = [coin(0, 1_081), coin(1, second)];
        let paid = automatic(&picks, &payment(ANCHOR), rate(1_000), Policy::ConfirmedOnly).unwrap();
        assert_eq!(paid.coins, picks);
        assert_eq!(paid.method, method);
        assert_eq!(paid.change(), change);
    }
}
