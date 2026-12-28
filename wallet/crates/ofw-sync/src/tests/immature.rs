use super::{
    fixtures::*,
    forks::{branch, BRANCH, COMMON},
    mock::FaultCoreClient,
};
use bitcoin::OutPoint;
use ofw_core_rpc::TxCategory;
use ofw_wallet::{StoredTx, VerifiedTx, COINBASE_MATURITY};

const REWARD: u8 = COMMON;
/// The first tip at which the next block can spend the reward.
const MATURE: u8 = REWARD + COINBASE_MATURITY as u8 - 1;

fn spend(parent: &VerifiedTx, amount: u64) -> VerifiedTx {
    payment(&[OutPoint::new(parent.txid(), 0)], amount, own(), 0)
}

fn node(height: u8, reward: &VerifiedTx, pending: &[&VerifiedTx]) -> FaultCoreClient {
    let mut c = branch(height);
    c.add(reward, Some((REWARD.into(), hash(REWARD))));
    c.entries[0].category = TxCategory::Immature;
    for tx in pending {
        c.add(tx, None);
    }
    c
}

fn before_the_fork(reward: &VerifiedTx, stored: &[&VerifiedTx]) -> Run {
    let mut c = client(MATURE);
    c.add(reward, Some((REWARD.into(), hash(REWARD))));
    for tx in stored {
        c.add(tx, None);
    }
    let mut r = Run::new(wallet(), c);
    r.sync().unwrap();
    r
}

#[test]
fn c4_fresh_spend_of_a_reward_that_a_lower_fork_made_immature() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = spend(&reward, 90);
    let grandchild = spend(&child, 80);
    let mut r = before_the_fork(&reward, &[]);
    r.sync.backend = node(MATURE - 1, &reward, &[&child, &grandchild]);
    r.sync().unwrap();
    assert_eq!(
        r.live.tip(),
        ((MATURE - 1).into(), hash(BRANCH + MATURE - 1))
    );
    for tx in [&child, &grandchild] {
        assert_eq!(r.live.txs()[&tx.txid()], StoredTx::conflicted(tx.clone()));
    }
    // The engine can place a stored spend, so later reports need no conflict.
    for _ in 0..2 {
        r.sync().unwrap();
        assert_eq!(r.live.balance().spendable_sats, 0);
        roundtrip(&r.live);
    }

    let next = MATURE + 1;
    let block = Some((next.into(), hash(BRANCH + next)));
    let mut c = node(next, &reward, &[&grandchild]);
    c.add(&child, block);
    r.sync.backend = c;
    r.sync().unwrap();
    assert!(!r.live.transactions()[&child.txid()].conflicted);
    assert_eq!(r.live.balance().untrusted_pending_sats, 80);
    roundtrip(&r.live);
}

#[test]
fn c4_stored_spend_waits_for_maturity_without_a_conflict() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = spend(&reward, 90);
    let mut r = before_the_fork(&reward, &[&child]);
    assert_eq!(r.live.balance().untrusted_pending_sats, 90);
    r.sync.backend = node(MATURE - 1, &reward, &[&child]);
    r.sync().unwrap();
    assert_eq!(
        r.live.txs()[&child.txid()],
        StoredTx::pending(child.clone(), false, false)
    );
    assert_eq!(r.live.balance().untrusted_pending_sats, 0);
    roundtrip(&r.live);
}

#[test]
fn c4_fresh_spend_of_a_mature_reward_stays_pending() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = spend(&reward, 90);
    let mut r = before_the_fork(&reward, &[]);
    r.sync.backend = node(MATURE + 1, &reward, &[&child]);
    r.sync().unwrap();
    assert_eq!(r.live.balance().untrusted_pending_sats, 90);
    roundtrip(&r.live);
}

#[test]
fn c4_refuses_a_confirmed_spend_of_an_immature_reward() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = spend(&reward, 90);
    let mut r = before_the_fork(&reward, &[]);
    let before = r.store.0.clone();
    let tip = MATURE - 1;
    r.sync.backend = node(tip, &reward, &[]);
    r.sync
        .backend
        .add(&child, Some((tip.into(), hash(BRANCH + tip))));
    assert!(r.sync().is_err());
    r.unchanged(&before);
}
