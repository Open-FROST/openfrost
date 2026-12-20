mod common;

use common::{coin, pay, rate};
use ofw_select::{send_max, Error, Method, Policy, Script, MAX_MONEY};

#[test]
fn send_max_uses_every_positive_unfrozen_input_and_returns_no_change() {
    let mut frozen = coin(1, 50_000);
    frozen.frozen = true;
    let mut pending = coin(2, 2_000);
    pending.confirmed = false;
    let pool = [coin(3, 1_000), frozen, coin(4, 58), pending, coin(5, 57)];
    let got = send_max(&pool, Script::P2TR, rate(1_000), Policy::IncludeUnconfirmed).unwrap();
    assert_eq!(got.coins, [pending, pool[0]]);
    assert_eq!(got.method, Method::SendMax);
    assert_eq!(got.search_steps, 0);
    assert_eq!(got.sent, 2_831);
    assert_eq!(got.weight, 674);
    assert_eq!(got.fee, 169);
    assert_eq!(got.change(), None);
    assert_eq!(got.extra_fee, 0);
    let only = send_max(&pool, Script::P2TR, rate(1_000), Policy::ConfirmedOnly).unwrap();
    assert_eq!(only.coins, [pool[0]]);
    assert_eq!(only.sent, 889);
}

#[test]
fn send_max_refuses_one_sat_below_each_dust_boundary() {
    for (script, fee, dust) in [(pay(330).script, 111, 330), (Script::Legacy(25), 102, 546)] {
        let sweep = |value| {
            send_max(
                &[coin(0, value)],
                script,
                rate(1_000),
                Policy::ConfirmedOnly,
            )
        };
        assert_eq!(sweep(dust + fee).unwrap().sent, dust);
        assert_eq!(
            sweep(dust + fee - 1),
            Err(Error::Insufficient { shortfall: 1 })
        );
        assert_eq!(sweep(fee), Err(Error::Insufficient { shortfall: dust }));
    }
}

#[test]
fn send_max_refuses_empty_frozen_duplicate_and_excessive_pools() {
    let mut frozen = coin(0, 10_000);
    frozen.frozen = true;
    let sweep = |coins: &[_]| send_max(coins, Script::P2TR, rate(1_000), Policy::ConfirmedOnly);
    assert_eq!(sweep(&[]), Err(Error::Insufficient { shortfall: 441 }));
    assert_eq!(sweep(&[frozen]), sweep(&[]));
    let whole = coin(1, MAX_MONEY);
    assert_eq!(sweep(&[whole]).unwrap().sent, MAX_MONEY - 111);
    assert_eq!(
        sweep(&[whole, whole]),
        Err(Error::Duplicate(whole.outpoint))
    );
    assert_eq!(sweep(&[whole, coin(2, 500)]), Err(Error::AmountOutOfRange));
}
