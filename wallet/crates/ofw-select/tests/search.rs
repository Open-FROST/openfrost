mod common;

use common::{coin, pay, rate};
use ofw_select::{automatic, Method, Policy};

#[test]
fn the_cost_of_a_wider_count_cannot_absorb_the_remaining_effective_value() {
    let mut coins = vec![coin(0, 11_189), coin(1, 10_622)];
    coins.extend((2..500).map(|i| coin(i, 330)));
    let paid = automatic(&coins, &[pay(10_000)], rate(5_600), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.method, Method::BranchAndBound);
    assert_eq!(paid.coins, coins[1..2]);
    assert_eq!(paid.fee, 622);
    assert_eq!(paid.search_steps, 2);
}

#[test]
fn room_for_only_three_inputs_rules_out_a_wider_count() {
    let recipients = [pay(330); 2_321];
    let mut coins = vec![coin(0, 965_879), coin(1, 965_676)];
    coins.extend((2..452).map(|i| coin(i, 117)));
    let paid = automatic(&coins, &recipients, rate(2_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.method, Method::BranchAndBound);
    assert_eq!(paid.coins, coins[1..2]);
    assert_eq!(paid.fee, 199_746);
    assert_eq!(paid.search_steps, 2);
}

#[test]
fn a_two_input_match_fits_even_when_largest_first_change_would_not_fit() {
    let recipients = [pay(10_000); 2_322];
    let mut coins = vec![
        coin(0, 23_620_069),
        coin(1, 11_809_948),
        coin(2, 11_809_948),
    ];
    coins.extend((3..50_003).map(|i| coin(i, 233)));
    let paid = automatic(&coins, &recipients, rate(4_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.method, Method::BranchAndBound);
    assert_eq!(paid.coins, coins[1..3]);
    assert_eq!(paid.extra_fee, 0);
    assert_eq!(paid.search_steps, 3);
}

#[test]
fn the_next_count_width_after_input_253_never_fits() {
    // The remaining coins together cannot replace even one of the first 253.
    let mut coins: Vec<_> = (0..253).map(|i| coin(i, 10_000_000)).collect();
    coins.extend((253..65_536).map(|i| coin(i, 59)));
    let recipients = [pay(2_529_985_397)];
    let paid = automatic(&coins, &recipients, rate(1_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.coins, coins[..253]);
    assert_eq!(paid.extra_fee, 0);
    assert_eq!(paid.search_steps, 253);
}

#[test]
fn a_funded_branch_can_dip_below_the_target_then_match_exactly() {
    // Input 252 leaves 8 sat extra. Input 253 leaves a 1 sat gap, which input 254 fills.
    let mut coins: Vec<_> = (0..252).map(|i| coin(i, 2_000)).collect();
    coins.extend([coin(252, 581), coin(253, 581)]);
    let paid = automatic(&coins, &[pay(358_552)], rate(10_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(paid.method, Method::BranchAndBound);
    assert_eq!(paid.coins, coins);
    assert_eq!(paid.fee, 146_610);
    assert_eq!(paid.extra_fee, 0);
}
