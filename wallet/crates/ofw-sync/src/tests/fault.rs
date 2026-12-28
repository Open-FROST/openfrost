#[test]
fn sweep_trips_before_errors_and_after_nested_calls() {
    let mut seen = Vec::new();
    sweep(
        Vec::new,
        |calls| {
            point("commit", (), || {
                point("save", (), || {
                    calls.push("saved");
                    Ok(())
                })?;
                calls.push("published");
                Ok(())
            })
        },
        |calls, crash, name| seen.push((calls, crash, name)),
    );
    assert_eq!(
        seen,
        [
            (vec![], false, "commit"),
            (vec!["saved", "published"], true, "commit"),
            (vec![], false, "save"),
            (vec!["saved"], true, "save"),
        ]
    );
}

use std::cell::RefCell;
use std::panic::{catch_unwind, panic_any, resume_unwind, AssertUnwindSafe};

#[derive(Default)]
struct Plan {
    labels: Vec<&'static str>,
    ends: Vec<usize>,
    fault: Option<(usize, bool)>,
}

thread_local! {
    static PLAN: RefCell<Plan> = RefCell::default();
}

struct Crash;

pub(crate) fn point<T, E>(
    label: &'static str,
    error: E,
    f: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let (i, fault) = PLAN.with_borrow_mut(|plan| {
        let i = plan.labels.len();
        plan.labels.push(label);
        plan.ends.push(0);
        (i, plan.fault.filter(|(at, _)| *at == i + 1))
    });
    if fault == Some((i + 1, false)) {
        return Err(error);
    }
    // A call may have changed Core even if its reply reports a partial import.
    let result = f();
    PLAN.with_borrow_mut(|plan| plan.ends[i] = plan.labels.len());
    if fault.is_some() {
        panic_any(Crash);
    }
    result
}

pub(super) fn sweep<S, E: std::fmt::Debug>(
    setup: impl Fn() -> S,
    run: impl Fn(&mut S) -> Result<(), E>,
    mut check: impl FnMut(S, bool, &'static str),
) {
    let mut clean = setup();
    PLAN.take();
    run(&mut clean).unwrap();
    let trace = PLAN.take();
    assert!(!trace.labels.is_empty());
    for (i, &label) in trace.labels.iter().enumerate() {
        for crash in [false, true] {
            let mut state = setup();
            PLAN.set(Plan {
                fault: Some((i + 1, crash)),
                ..Plan::default()
            });
            let result = catch_unwind(AssertUnwindSafe(|| run(&mut state)));
            let end = if crash { trace.ends[i] } else { i + 1 };
            assert_eq!(PLAN.take().labels, trace.labels[..end]);
            match result {
                Err(e) if e.is::<Crash>() => assert!(crash),
                Err(e) => resume_unwind(e),
                Ok(r) => assert!(!crash && r.is_err()),
            }
            check(state, crash, label);
        }
    }
    PLAN.take();
}
