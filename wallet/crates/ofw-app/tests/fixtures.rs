#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ofw_app::{fixtures, SyncState, WalletSnapshot};
use ofw_ui::MAX_BTC_SATS;

fn total(wallet: &WalletSnapshot) -> u64 {
    wallet.balance.confirmed + wallet.balance.unconfirmed
}

#[test]
fn normal_history_and_unspent_coins_agree_with_the_balance() {
    let w = fixtures::normal();
    assert_eq!(w, fixtures::normal());
    assert_eq!(w.threshold, (2, 3));
    assert_eq!(w.signers.len(), 3);
    assert_eq!(w.sync.state, SyncState::Current);
    assert_eq!(w.transactions.len(), 12);
    assert_eq!(w.coins.len(), 8);
    let pending = w.transactions.iter().filter(|tx| tx.confirmations == 0);
    assert_eq!(pending.count(), 1);
    assert_eq!(w.coins.iter().filter(|c| c.label.is_none()).count(), 1);
    assert_eq!(w.coins.iter().filter(|c| c.frozen).count(), 1);
    assert_eq!(w.coins.iter().map(|c| c.amount).sum::<u64>(), total(&w));
    let net = w.transactions.iter().map(|tx| tx.net).sum::<i64>();
    assert_eq!(net, total(&w) as i64);
    let pending = w.coins.iter().filter(|c| c.confirmations == 0);
    assert_eq!(
        pending.map(|c| c.amount).sum::<u64>(),
        w.balance.unconfirmed
    );
}

#[test]
fn new_wallet_has_no_rows_and_is_catching_up() {
    let w = fixtures::empty();
    assert_eq!(w, fixtures::empty());
    assert!(w.coins.is_empty() && w.transactions.is_empty());
    assert_eq!(total(&w), 0);
    assert!(matches!(w.sync.state, SyncState::Syncing { .. }));
}

#[test]
fn hostile_rows_exercise_both_signs_long_text_and_virtualization() {
    let w = fixtures::hostile();
    assert_eq!(w, fixtures::hostile());
    assert_eq!(w.sync.state, SyncState::Offline);
    assert_eq!(total(&w), MAX_BTC_SATS);
    for sign in [-1, 1] {
        assert!(w
            .transactions
            .iter()
            .any(|t| t.net == sign * MAX_BTC_SATS as i64));
    }
    assert!(w.coins.len() >= 500 && w.transactions.len() >= 500);
    let outpoints: BTreeSet<_> = w.coins.iter().map(|c| &c.outpoint).collect();
    assert_eq!(outpoints.len(), w.coins.len());
    for text in [w.coins[0].label.as_ref(), w.transactions[0].label.as_ref()] {
        let label = text.unwrap();
        assert!(label.len() > 10_000);
        assert!(label.contains('\u{202e}') && label.contains('\n'));
    }
}

#[test]
fn snapshot_debug_never_contains_private_fields() {
    let w = fixtures::normal();
    let record = w.issuance.addresses().next().unwrap();
    for debug in [
        format!("{w:?}"),
        format!("{:?}", w.signers[0]),
        format!("{:?}", w.sync),
        format!("{:?}", w.transactions[0]),
        format!("{:?}", w.coins[0]),
        format!("{:?}", w.issuance),
        format!("{record:?}"),
        format!("{:?}", w.balance),
    ] {
        assert!(debug.ends_with("{ .. }"), "record was not redacted");
    }
}
