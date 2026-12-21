mod common;

use common::{coin, pay, rate};
use ofw_select::{
    automatic, transaction_weight, Coin, Error, Policy, Recipient, MAX_STANDARD_TX_WEIGHT,
};

fn check_rejection(coins: &[Coin], recipients: &[Recipient], extra_fee: u64) {
    let count = u64::try_from(coins.len()).unwrap();
    assert!(transaction_weight(count, recipients, false).unwrap() <= MAX_STANDARD_TX_WEIGHT);
    assert!(transaction_weight(count, recipients, true).unwrap() > MAX_STANDARD_TX_WEIGHT);
    let expected = Err(Error::ExcessFee {
        extra_fee,
        change_cost: 101,
    });
    // The final coin makes change spendable but leaves no room for its output.
    for picks in [&coins[..coins.len() - 1], coins] {
        assert_eq!(
            automatic(picks, recipients, rate(1_000), Policy::ConfirmedOnly),
            expected
        );
    }
}

#[test]
fn adding_the_last_input_keeps_the_first_excess_fee() {
    let mut coins: Vec<_> = (0..1_737).map(|i| coin(i, 10_000)).collect();
    coins.push(coin(1_737, 1_000));
    // The first 1,737 inputs leave 267 sat after a fee of 99,933 sat.
    check_rejection(&coins, &[pay(17_269_800)], 267);
}

#[test]
fn adding_change_to_many_recipients_keeps_the_first_excess_fee() {
    let coins = [coin(0, 2_422_066), coin(1, 500)];
    // The first input leaves 150 sat after a fee of 99,916 sat.
    check_rejection(&coins, &[pay(1_000); 2_322], 150);
}
