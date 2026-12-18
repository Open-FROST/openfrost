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
    stop: Option<(usize, bool)>,
}

thread_local! {
    static PLAN: RefCell<Plan> = RefCell::default();
}

struct Crash;

fn point<T, E>(label: &'static str, error: E, call: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let stop = PLAN.with_borrow_mut(|plan| {
        plan.calls.push(label);
        plan.stop.filter(|(k, _)| *k == plan.calls.len())
    });
    if let Some((_, false)) = stop {
        return Err(error);
    }
    let value = call()?;
    if stop.is_some() {
        panic_any(Crash);
    }
    Ok(value)
}

fn sweep<S, E: std::fmt::Debug>(
    setup: impl Fn() -> S,
    run: impl Fn(&mut S) -> Result<(), E>,
    mut check: impl FnMut(S, bool, &str),
) {
    let mut clean = setup();
    PLAN.take();
    run(&mut clean).unwrap();
    let trace = PLAN.take().calls;
    assert!(!trace.is_empty());
    for k in 1..=trace.len() {
        for crash in [false, true] {
            let mut state = setup();
            PLAN.set(Plan {
                calls: Vec::new(),
                stop: Some((k, crash)),
            });
            let result = catch_unwind(AssertUnwindSafe(|| run(&mut state)));
            let calls = PLAN.take().calls;
            assert_eq!(calls, trace[..k]);
            match result {
                Err(payload) if payload.is::<Crash>() => assert!(crash),
                Err(payload) => std::panic::resume_unwind(payload),
                Ok(result) => assert!(!crash && result.is_err()),
            }
            check(state, crash, trace[k - 1]);
        }
    }
    PLAN.take();
}

use super::fixtures::*;
use crate::{SyncUpdate, WalletState, WalletStore};

#[derive(Default)]
struct FaultWalletStore(Option<Vec<u8>>);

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
        let mut candidate = self.live.clone();
        point("apply_sync_update", (), || {
            candidate.apply_sync_update(update).map_err(|_| ())
        })?;
        let next = point("state.commit", (), || Ok(roundtrip(&candidate)))?;
        let cache = point("cache.commit", (), || Ok(next.header_chain().tip().0))?;
        self.store.save(&next)?;
        (self.live, self.cached_height) = (next, cache);
        Ok(())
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
    sweep(Adapter::new, Adapter::sync, |mut adapter, crash, label| {
        assert_eq!(roundtrip(&adapter.live).to_snapshot_bytes(), before);
        assert_eq!(adapter.cached_height, 0);
        let saved = adapter.store.load().unwrap().unwrap();
        let committed = crash && label == "store.save";
        assert_eq!(&saved, if committed { &after } else { &before });
        let restored = WalletState::from_snapshot_bytes(&saved, NET).unwrap();
        roundtrip(&restored);
        if crash {
            adapter = Adapter {
                live: restored,
                cached_height: 0,
                store: adapter.store,
            };
        }
        adapter.sync().unwrap();
        assert_eq!(adapter.live.to_snapshot_bytes(), after);
        assert_eq!(adapter.cached_height, 1);
        assert_eq!(adapter.store.load().unwrap().unwrap(), after);
    });
}
