//! Faults are local to a test thread. A crash unwinds past the adapter and drops its session.

#[test]
fn sweep_visits_each_error_before_and_each_crash_after_the_call() {
    const STEPS: [&str; 3] = ["rpc.read", "state.commit", "store.save"];
    let mut seen = Vec::new();
    sweep(
        Vec::new,
        |calls| -> Result<(), ()> {
            for label in STEPS {
                point(label, (), || {
                    calls.push(label);
                    Ok(())
                })?;
            }
            Ok(())
        },
        |calls, crash, _| seen.push((calls.len(), crash)),
    );
    assert_eq!(
        seen,
        [
            (0, false),
            (1, true),
            (1, false),
            (2, true),
            (2, false),
            (3, true)
        ]
    );
}

use std::cell::RefCell;
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};

#[derive(Default)]
struct Plan {
    calls: Vec<&'static str>,
    // The end of a call includes nested operations such as the durable save.
    ends: Vec<usize>,
    stop: Option<(usize, bool)>,
}

thread_local! {
    static PLAN: RefCell<Plan> = RefCell::default();
}

struct Crash;

pub(super) fn point<T, E>(
    label: &'static str,
    error: E,
    call: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let (index, stop) = PLAN.with_borrow_mut(|plan| {
        let index = plan.calls.len();
        plan.calls.push(label);
        plan.ends.push(0);
        (index, plan.stop.filter(|(k, _)| *k == index + 1))
    });
    if let Some((_, false)) = stop {
        return Err(error);
    }
    let value = call()?;
    PLAN.with_borrow_mut(|plan| plan.ends[index] = plan.calls.len());
    if stop.is_some() {
        panic_any(Crash);
    }
    Ok(value)
}

pub(super) fn sweep<S, E: std::fmt::Debug>(
    setup: impl Fn() -> S,
    run: impl Fn(&mut S) -> Result<(), E>,
    mut check: impl FnMut(S, bool, &str),
) {
    let mut clean = setup();
    PLAN.take();
    run(&mut clean).unwrap();
    let trace = PLAN.take();
    assert!(!trace.calls.is_empty());
    for k in 1..=trace.calls.len() {
        for crash in [false, true] {
            let mut state = setup();
            PLAN.set(Plan {
                stop: Some((k, crash)),
                ..Plan::default()
            });
            let result = catch_unwind(AssertUnwindSafe(|| run(&mut state)));
            let end = if crash { trace.ends[k - 1] } else { k };
            assert_eq!(PLAN.take().calls, trace.calls[..end]);
            match result {
                Err(payload) if payload.is::<Crash>() => assert!(crash),
                Err(payload) => std::panic::resume_unwind(payload),
                Ok(result) => assert!(!crash && result.is_err()),
            }
            check(state, crash, trace.calls[k - 1]);
        }
    }
    PLAN.take();
}

use super::fixtures::*;
use crate::{SyncUpdate, WalletState, WalletStore};

#[derive(Default)]
pub(super) struct FaultWalletStore(pub(super) Option<Vec<u8>>);

impl WalletStore for FaultWalletStore {
    type Error = ();

    fn load(&mut self) -> Result<Option<Vec<u8>>, ()> {
        Ok(self.0.clone())
    }

    fn save(&mut self, wallet: &WalletState) -> Result<(), ()> {
        point("store.save", (), || {
            self.0 = Some(wallet.to_snapshot_bytes());
            Ok(())
        })
    }
}

struct Adapter {
    live: WalletState,
    cached_height: u64,
    store: FaultWalletStore,
}

impl Adapter {
    fn new() -> Self {
        let live = wallet();
        let store = FaultWalletStore(Some(live.to_snapshot_bytes()));
        Self {
            live,
            cached_height: 0,
            store,
        }
    }

    fn sync(&mut self) -> Result<(), ()> {
        let headers = point("rpc.headers", (), || Ok(chain(1, 1)))?;
        let tx = point("rpc.transaction", (), || Ok(received(1)))?;
        let entry = proved(tx, &headers, 1);
        let update = SyncUpdate::headers(headers, 1, vec![entry]);
        let (next, _) = point("apply_sync_update", (), || {
            self.live.prepare_update(update).map_err(|_| ())
        })?;
        let cache = next.header_chain().tip().0;
        point("state+cache.commit", (), || {
            self.store.save(&next)?;
            (self.live, self.cached_height) = (next, cache);
            Ok(())
        })
    }

    fn retry(mut self, crash: bool, committed: &[u8], after: &[u8]) {
        let saved = self.store.load().unwrap().unwrap();
        assert_eq!(saved, committed);
        let restored = WalletState::from_snapshot_bytes(&saved, NET).unwrap();
        roundtrip(&restored);
        if crash {
            self = Adapter {
                live: restored,
                cached_height: 0,
                store: self.store,
            };
        }
        self.sync().unwrap();
        assert_eq!(self.live.to_snapshot_bytes(), after);
        assert_eq!(self.cached_height, 1);
        assert_eq!(self.store.load().unwrap().unwrap(), after);
    }
}

#[test]
fn i5_sweep_keeps_wallet_cache_and_store_atomic_and_retries_once() {
    let mut clean = Adapter::new();
    let before = clean.live.to_snapshot_bytes();
    clean.sync().unwrap();
    let after = clean.live.to_snapshot_bytes();
    assert_eq!(clean.live.header_chain().tip().0, 1);
    assert_ne!(before, after);
    let mut saw_publication = false;
    sweep(Adapter::new, Adapter::sync, |adapter, crash, label| {
        let published = crash && label == "state+cache.commit";
        saw_publication |= published;
        let live = roundtrip(&adapter.live).to_snapshot_bytes();
        assert_eq!(&live, if published { &after } else { &before });
        assert_eq!(adapter.cached_height, u64::from(published));
        let committed = published || (crash && label == "store.save");
        adapter.retry(crash, if committed { &after } else { &before }, &after);
    });
    assert!(saw_publication);
}

#[test]
fn i5_trace_includes_publication_and_nested_save() {
    PLAN.take();
    Adapter::new().sync().unwrap();
    assert_eq!(
        PLAN.take().calls,
        [
            "rpc.headers",
            "rpc.transaction",
            "apply_sync_update",
            "state+cache.commit",
            "store.save"
        ]
    );
}

#[test]
fn i5_failure_after_staging_headers_and_a_transaction_leaves_the_live_wallet_alone() {
    let mut live = wallet();
    let before = live.to_snapshot_bytes();
    let headers = chain(1, 1);
    let entry = proved(received(1), &headers, 1);
    let update = SyncUpdate::headers(headers, 1, vec![entry.clone(), entry]);
    assert_eq!(
        live.apply_sync_update(update),
        Err(crate::WalletError::InvalidTransaction)
    );
    assert_eq!(roundtrip(&live).to_snapshot_bytes(), before);
}
