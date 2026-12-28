use super::{fixtures::*, mock::Import};
use crate::SyncError;
use ofw_wallet::{Checkpoint, StoredTx, WalletState};

const BIRTHDAY: u8 = 8;
const LOW: u8 = 5;
const HIGH: u8 = 9;

/// The node is still below the birthday. One payment waits in its mempool.
fn early(prune_height: Option<u64>) -> Run {
    let w = WalletState::new(
        wallet().derivation().clone(),
        BIRTHDAY.into(),
        Checkpoint::genesis(NET),
    )
    .unwrap();
    let mut c = client(LOW);
    c.info.pruned = prune_height.is_some();
    c.info.prune_height = prune_height;
    c.add(&received(1), None);
    c.unspent(&received(1));
    Run::new(w, c)
}

fn reach_birthday(r: &mut Run) {
    let mut c = client(HIGH);
    c.info.pruned = r.sync.backend.info.pruned;
    c.info.prune_height = r.sync.backend.info.prune_height;
    c.descriptors = r.sync.backend.descriptors.clone();
    c.add(&received(1), Some((HIGH.into(), hash(HIGH))));
    c.rescan_payment = Some((BIRTHDAY.into(), received(2)));
    r.sync.backend = c;
}

#[test]
fn c2_birthday_above_the_tip_waits_for_its_rescan() {
    for prune_height in [None, Some(3), Some(LOW.into())] {
        let mut r = early(prune_height);
        for _ in 0..2 {
            assert!(r.sync().unwrap().warnings.is_empty());
            assert_eq!(r.live.tip(), (LOW.into(), hash(LOW)));
            assert_eq!(r.live.balance().untrusted_pending_sats, 100);
            assert!(r.sync.session.pending_rescan_from.is_some());
            roundtrip(&r.live);
        }
        assert_eq!(r.sync.backend.ranges.len(), 1);

        reach_birthday(&mut r);
        for _ in 0..2 {
            assert!(r.sync().unwrap().warnings.is_empty());
            assert_eq!(r.live.balance().confirmed_sats, 200);
            assert_eq!(r.sync.session.pending_rescan_from, None);
            roundtrip(&r.live);
        }
        assert_eq!(r.sync.backend.starts, [u64::from(BIRTHDAY)]);
    }
}

#[test]
fn c2_known_history_survives_a_birthday_above_the_tip() {
    let mut r = early(None);
    r.sync.backend = client(LOW);
    r.sync.backend.add(&received(3), Some((2, hash(2))));
    for _ in 0..2 {
        r.sync().unwrap();
        let expected = StoredTx::core_confirmed(received(3), 2, hash(2));
        assert_eq!(r.live.txs()[&received(3).txid()], expected);
        assert_eq!(r.live.balance().confirmed_sats, 100);
    }
}

#[test]
fn c2_tip_at_the_birthday_completes_the_rescan() {
    let mut r = early(None);
    r.sync.backend = client(BIRTHDAY);
    r.sync().unwrap();
    assert_eq!(r.sync.session.pending_rescan_from, None);
    r.sync().unwrap();
    assert!(r.sync.backend.starts.is_empty());
}

#[test]
fn c2_failed_import_below_the_birthday_retries() {
    let mut r = early(None);
    r.sync.backend.imports.push_back(Import::RescanFailed);
    assert!(matches!(r.sync(), Err(SyncError::RescanPending(_))));
    r.sync().unwrap();
    assert!(r.sync.session.pending_rescan_from.is_some());
    reach_birthday(&mut r);
    r.sync().unwrap();
    assert_eq!(r.sync.backend.starts, [u64::from(BIRTHDAY)]);
    assert_eq!(r.live.balance().confirmed_sats, 200);
}
