mod common;
use common::{coin, pay, rate};
use ofw_select::{automatic, Coin, Error, FeeRate, Method, Policy, Selection, MAX_BNB_STEPS};

fn select(coins: &[Coin], amount: u64) -> Selection {
    automatic(coins, &[pay(amount)], rate(1_000), Policy::ConfirmedOnly).unwrap()
}

#[test]
fn branch_and_bound_finds_a_changeless_non_prefix() {
    let coins = [coin(0, 12_500), coin(1, 8_000), coin(2, 2_169)];
    let got = select(&coins, 10_000);
    assert_eq!(got.method, Method::BranchAndBound);
    assert_eq!(got.coins, coins[1..]);
    assert_eq!(got.fee, 169);
    assert_eq!(got.change(), None);
}

#[test]
fn changing_input_order_never_breaks_outpoint_ties() {
    let a = coin(1, 1_111);
    let b = coin(9, 1_111);
    let chosen = select(&[a, b], 1_000);
    assert_eq!(chosen.coins, [a]);
    assert_eq!(chosen, select(&[b, a], 1_000));
}

#[test]
fn automatic_skips_frozen_and_nonpositive_effective_coins_and_honors_policy() {
    let mut frozen = coin(0, 1_111);
    frozen.frozen = true;
    let mut pending = coin(1, 1_111);
    pending.confirmed = false;
    let pool = [frozen, pending, coin(2, 58), coin(3, 57), coin(4, 600)];
    let recipients = [pay(1_000)];
    let result = automatic(&pool, &recipients, rate(1_000), Policy::ConfirmedOnly);
    assert_eq!(result, Err(Error::Insufficient { shortfall: 511 }));
    let paid = automatic(&pool, &recipients, rate(1_000), Policy::IncludeUnconfirmed).unwrap();
    assert_eq!(paid.coins, [pending]);
    assert_eq!(
        select(&[frozen, coin(5, 1_200)], 1_000).coins,
        [coin(5, 1_200)]
    );
}

#[test]
fn use_largest_first_with_change_when_the_cost_window_is_missed() {
    let coins = [coin(0, 450), coin(2, 4_000), coin(1, 8_000)];
    let got = select(&coins, 10_000);
    assert_eq!(got.method, Method::LargestFirst);
    assert_eq!(got.coins, [coins[2], coins[1]]);
    assert_eq!(got.change(), Some(1_788));
    assert_eq!(got.fee, 212);
    // At 1 sat/vB the change output costs 43 and a future key-path input costs 58.
    assert_eq!(
        select(&[coin(0, 1_212)], 1_000).method,
        Method::BranchAndBound
    );
    assert_eq!(
        automatic(
            &[coin(0, 1_213)],
            &[pay(1_000)],
            rate(1_000),
            Policy::ConfirmedOnly
        ),
        Err(Error::ExcessFee {
            extra_fee: 102,
            change_cost: 101
        })
    );
}

#[test]
fn transaction_rounding_preserves_a_match_lost_by_summing_input_fees() {
    // At 1.5 sat/vB the whole transaction pays 254, two inputs alone cost 174.
    let pool = [coin(0, 627), coin(1, 627)];
    let got = automatic(&pool, &[pay(1_000)], rate(1_500), Policy::ConfirmedOnly).unwrap();
    assert_eq!(got.method, Method::BranchAndBound);
    assert_eq!(got.fee, 254);
}

fn brute(values: &[u64], send: u64, rate: FeeRate) -> Option<(u64, usize)> {
    let input = rate.fee_for_weight(230).unwrap();
    let ceiling = input + rate.fee_for_weight(172).unwrap();
    let mut best = None;
    for mask in 1usize..1 << values.len() {
        let picked: Vec<_> = values
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (mask & (1 << i) != 0).then_some(v))
            .collect();
        if picked.iter().any(|&v| v <= input) {
            continue;
        }
        let weight = 214 + 230 * picked.len() as u64;
        let fee = rate.fee_for_weight(weight).unwrap();
        let with_change = rate.fee_for_weight(weight + 172).unwrap();
        let Some(excess) = picked.iter().sum::<u64>().checked_sub(send + fee) else {
            continue;
        };
        let score = (excess, picked.len());
        if excess <= ceiling
            && excess < with_change - fee + 330
            && best.is_none_or(|current| score < current)
        {
            best = Some(score);
        }
    }
    best
}

#[test]
fn branch_and_bound_matches_every_subset_on_small_examples() {
    let values = [4_300, 2_403, 1_500, 999, 500, 435, 58, 1];
    let pool: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| coin(i as u32, v))
        .collect();
    for sat in [1, 999, 1_500, 2_341, 5_000, 10_000] {
        let rate = rate(sat);
        for send in (330..11_000).step_by(113) {
            let expected = brute(&values, send, rate);
            let got = automatic(&pool, &[pay(send)], rate, Policy::ConfirmedOnly);
            if expected.is_none() {
                let actual = got.map(|s| (s.method, s.coins.len(), s.change().unwrap()));
                assert_eq!(
                    actual,
                    fallback(&values, send, rate),
                    "rate {sat} amount {send}"
                );
                continue;
            }
            let actual = got
                .ok()
                .filter(|s| s.method == Method::BranchAndBound)
                .map(|s| (s.extra_fee, s.coins.len()));
            assert_eq!(actual, expected, "rate {sat} amount {send}");
        }
    }
}

#[test]
fn hostile_coin_set_reaches_the_iteration_bound_then_falls_back() {
    let pool: Vec<_> = (0..40_000).map(|i| coin(i, 10_000)).collect();
    // Keep the funded prefix within the standard transaction limit.
    let got = select(&pool, 10_000_000);
    assert_eq!(got.search_steps, MAX_BNB_STEPS);
    assert_eq!(got.method, Method::LargestFirst);
    assert!(got.change().is_some());
}

#[test]
fn adding_input_253_can_improve_an_already_funded_match() {
    // At 10 sat/vB the wider input count costs 20 sat. A 581 sat input
    // adds one sat of standalone effective value yet can reduce excess.
    let mut pool: Vec<_> = (0..252).map(|i| coin(i, 2_000)).collect();
    pool.push(coin(252, 581));
    let fee = rate(10_000)
        .fee_for_weight(42 + 8 + 253 * 230 + 172)
        .unwrap();
    let send = 252 * 2_000 + 581 - fee;
    let got = automatic(&pool, &[pay(send)], rate(10_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(got.coins.len(), 253);
    assert_eq!(got.fee, fee);
    assert_eq!(got.method, Method::BranchAndBound);
}

#[test]
fn prune_underfunded_inclusions_before_the_search_budget_runs_out() {
    let mut pool = vec![coin(0, 50_102), coin(1, 50_000)];
    pool.extend((2..20).map(|i| coin(i, 330)));
    let got = select(&pool, 52_614);
    assert_eq!(got.method, Method::BranchAndBound);
    assert_eq!(got.extra_fee, 0);
    assert_eq!(got.coins.len(), 11);
    assert_eq!(got.coins[0].value, 50_000);
    assert_eq!(got.fee, 686);
}

#[test]
fn largest_first_keeps_adding_coins_for_spendable_change() {
    for (first, second, change) in [
        (1_483, 1_000, 1_271),
        (1_400, 700, 888),
        (1_464, 1_000, 1_252),
    ] {
        let pool = [coin(0, first), coin(1, second)];
        let got = select(&pool, 1_000);
        assert_eq!(got.method, Method::LargestFirst);
        assert_eq!(got.coins, pool);
        assert_eq!(got.fee, 212);
        assert_eq!(got.change(), Some(change));
        assert_eq!(got.extra_fee, 0);
    }
    let pool = [coin(0, 1_400), coin(1, 100), coin(2, 100)];
    let got = select(&pool, 1_000);
    assert_eq!(got.coins.len(), 3);
    assert_eq!(got.change(), Some(331));
}

#[test]
fn automatic_never_burns_more_than_the_cost_of_change() {
    let paid = select(&[coin(0, 1_212)], 1_000);
    assert_eq!(paid.extra_fee, 101);
    for value in [1_213, 1_483] {
        let result = automatic(
            &[coin(0, value)],
            &[pay(1_000)],
            rate(1_000),
            Policy::ConfirmedOnly,
        );
        assert_eq!(
            result,
            Err(Error::ExcessFee {
                extra_fee: value - 1_111,
                change_cost: 101
            })
        );
    }
}

// The small fixture has descending values. No subset passed the changeless test.
fn fallback(values: &[u64], send: u64, rate: FeeRate) -> Result<(Method, usize, u64), Error> {
    let input = rate.fee_for_weight(230).unwrap();
    let change_cost = input + rate.fee_for_weight(172).unwrap();
    let mut first = None;
    let mut shortfall = 0;
    for count in 1..=values.iter().filter(|&&v| v > input).count() {
        let total: u64 = values[..count].iter().sum();
        let weight = 214 + 230 * count as u64;
        let fee = rate.fee_for_weight(weight).unwrap();
        let cost = send + rate.fee_for_weight(weight + 172).unwrap();
        if total >= cost + 330 {
            return Ok((Method::LargestFirst, count, total - cost));
        }
        if total >= send + fee {
            first.get_or_insert(total - send - fee);
        } else {
            shortfall = send + fee - total;
        }
    }
    match first {
        Some(extra_fee) => Err(Error::ExcessFee {
            extra_fee,
            change_cost,
        }),
        None => Err(Error::Insufficient { shortfall }),
    }
}
