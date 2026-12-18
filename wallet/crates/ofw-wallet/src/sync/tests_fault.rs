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
        |calls, crash| seen.push((calls.len(), crash)),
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
    mut check: impl FnMut(S, bool),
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
            check(state, crash);
        }
    }
    PLAN.take();
}
