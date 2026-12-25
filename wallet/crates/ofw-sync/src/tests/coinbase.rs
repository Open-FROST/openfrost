use super::{
    fixtures::*,
    forks::{branch, BRANCH, COMMON},
};
use bitcoin::{consensus::serialize, OutPoint, ScriptBuf};
use ofw_core_rpc::TxCategory;
use ofw_wallet::{
    verify_raw_tx, Balance, StoredTx, SyncUpdate, VerifiedTx, WalletState, COINBASE_MATURITY,
};

const REWARD: u8 = COMMON + 1;
const TIP: u8 = REWARD + COINBASE_MATURITY as u8 + 2;
const FORKS: [u8; 3] = [TIP + 1, TIP, TIP - 1];

fn spend(parent: &VerifiedTx, amount: u64, script: ScriptBuf) -> VerifiedTx {
    payment(&[OutPoint::new(parent.txid(), 0)], amount, script, 0)
}

fn prior(reward: &VerifiedTx, prior_child: &VerifiedTx, middle: Option<VerifiedTx>) -> Run {
    let mut records = vec![
        StoredTx::core_confirmed(reward.clone(), REWARD.into(), hash(REWARD)),
        StoredTx::pending(prior_child.clone(), true, false),
    ];
    if let Some(parent) = middle {
        records.push(StoredTx::pending(parent, false, false));
    }
    let mut w = wallet();
    w.apply_sync_update(SyncUpdate::core((TIP.into(), hash(TIP)), records))
        .unwrap();
    assert!(!w.transactions().contains_key(&reward.txid()));
    let mut r = Run::new(w, client(TIP));
    r.sync.backend.add(prior_child, None);
    r.sync.backend.unspent(prior_child);
    r.sync().unwrap();
    assert!(r.live.balance().untrusted_pending_sats > 0);
    r
}

fn check_fork(mut r: Run, height: u8, reward: &VerifiedTx, child: &VerifiedTx) {
    let mut c = branch(height);
    c.add(child, None);
    c.unspent(child);
    r.sync.backend = c;
    for _ in 0..2 {
        r.sync().unwrap();
        assert_eq!(r.live.balance(), Balance::default());
        assert!(r.live.transactions()[&child.txid()].conflicted);
        assert_eq!(
            r.live.txs()[&reward.txid()],
            StoredTx::conflicted(reward.clone())
        );
        roundtrip(&r.live);
        r.live = WalletState::from_snapshot_bytes(&r.store.0, NET).unwrap();
    }
    assert_eq!(
        r.live.txs()[&child.txid()],
        StoredTx::conflicted(child.clone())
    );

    let next = height + 1;
    let mut c = branch(next);
    c.add(child, Some((next.into(), hash(BRANCH + next))));
    c.unspent(child);
    r.sync.backend = c;
    r.sync().unwrap();
    assert!(!r.live.transactions()[&child.txid()].conflicted);
    assert_eq!(r.live.balance().spendable_sats, 80);
    roundtrip(&r.live);
}

fn reward() -> VerifiedTx {
    payment(&[OutPoint::null()], 100, ScriptBuf::new(), 0)
}

fn split_reward() -> VerifiedTx {
    let mut tx = reward().transaction().clone();
    tx.output.push(tx.output[0].clone());
    verify_raw_tx(&serialize(&tx), None).unwrap()
}

#[test]
fn c4_stored_child_of_disconnected_foreign_coinbase() {
    let reward = reward();
    let child = spend(&reward, 80, own());
    for height in FORKS {
        check_fork(prior(&reward, &child, None), height, &reward, &child);
    }
}

#[test]
fn c4_fresh_child_of_disconnected_foreign_coinbase() {
    let reward = reward();
    let old = spend(&reward, 90, own());
    let child = spend(&reward, 80, own());
    for height in FORKS {
        check_fork(prior(&reward, &old, None), height, &reward, &child);
    }
}

#[test]
fn c4_foreign_coinbase_conflict_reaches_a_listed_grandchild() {
    let reward = reward();
    let middle = spend(&reward, 90, ScriptBuf::new());
    let child = spend(&middle, 80, own());
    let r = prior(&reward, &child, Some(middle));
    check_fork(r, TIP, &reward, &child);
}

#[test]
fn c4_confirmed_sibling_keeps_a_foreign_coinbase_child_pending() {
    let reward = split_reward();
    let [confirmed, pending] =
        [0, 1].map(|vout| payment(&[OutPoint::new(reward.txid(), vout)], 40, own(), 0));
    let mut r = prior(&reward, &confirmed, None);
    let mut c = branch(TIP + 1);
    c.add(&confirmed, Some((TIP.into(), hash(BRANCH + TIP))));
    c.add(&pending, None);
    c.unspent(&confirmed);
    c.unspent(&pending);
    r.sync.backend = c;
    for _ in 0..2 {
        r.sync().unwrap();
        assert_eq!(r.live.balance().confirmed_sats, 40);
        assert_eq!(r.live.balance().untrusted_pending_sats, 40);
        roundtrip(&r.live);
    }
}

#[test]
fn c4_fresh_descendants_of_an_orphaned_wallet_coinbase() {
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let child = spend(&reward, 90, own());
    let grandchild = spend(&child, 80, own());
    let mut c = client(TIP);
    c.add(&reward, None);
    c.entries[0].category = TxCategory::Orphan;
    c.add(&child, None);
    c.add(&grandchild, None);
    let mut r = Run::new(wallet(), c);
    for _ in 0..2 {
        r.sync().unwrap();
        assert_eq!(r.live.balance(), Balance::default());
        for tx in [&reward, &child, &grandchild] {
            assert_eq!(r.live.txs()[&tx.txid()], StoredTx::conflicted(tx.clone()));
        }
        roundtrip(&r.live);
    }
}

#[test]
fn c4_child_of_a_lost_coinbase_cannot_outrank_its_rival() {
    let reward = reward();
    let shared = prev(1);
    let child = payment(&[OutPoint::new(reward.txid(), 0), shared], 80, own(), 0);
    let rival = payment(&[shared], 70, own(), 0);
    let mut r = prior(&reward, &child, None);
    let mut c = branch(TIP);
    let winner = c.add(&rival, None);
    let id = c.add(&child, None);
    c.raw.get_mut(&id).unwrap().trusted = Some(true);
    c.raw.get_mut(&winner).unwrap().wallet_conflicts.push(id);
    r.sync.backend = c;
    for _ in 0..2 {
        r.sync().unwrap();
        assert!(r.live.transactions()[&child.txid()].conflicted);
        assert_eq!(r.live.balance().untrusted_pending_sats, 70);
        roundtrip(&r.live);
    }
}
