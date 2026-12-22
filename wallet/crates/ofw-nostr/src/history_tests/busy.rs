use super::*;

#[test]
fn busy_second_reaches_older_history_in_four_pages() {
    let c = channel();
    let mut s = Script::new(&c);
    busy_pages(&mut s);
    assert!(s
        .read
        .request(0)
        .unwrap()
        .encode()
        .unwrap()
        .contains(r#""until":4,"limit":500"#));
    for _ in 0..2 {
        s.event(0, &signed(4, 4, "older"));
        s.end(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Req(..))));
    s.end(0);
    s.read.tick(DEADLINE);
    let batch = s.finish();
    assert!(batch.complete());
    assert_eq!(batch.events().count(), 1201);
}

#[test]
fn busy_second_with_one_fresh_id_per_reply_cannot_extend_probes_forever() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    let first = signed(4, 5, "");
    for (page, limit) in [500, 500, 1000, 2000, 4000, 8000, 10001]
        .into_iter()
        .enumerate()
    {
        let Some(Client::Req(_, f)) = s.read.request(0) else {
            panic!()
        };
        assert_eq!(f.limit, Some(limit));
        s.event(0, &first);
        if page >= 2 {
            s.event(0, &signed(4, 5, &page.to_string()));
        }
        s.end(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Count(..))));
    s.count(0, 99, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
}

fn busy_pages(s: &mut Script<'_>) {
    let ties: Vec<_> = (0..1200).map(|i| signed(4, 5, &i.to_string())).collect();
    s.connect(0);
    for limit in [500, 500, 1000, 2000] {
        let Some(Client::Req(_, filter)) = s.read.request(0) else {
            panic!()
        };
        assert_eq!(filter.limit, Some(limit));
        for e in ties.iter().take(limit as usize) {
            s.event(0, e);
        }
        if limit == 2000 {
            s.event(0, &signed(4, 4, "older"));
        }
        s.end(0);
    }
}

fn timed_history(s: &mut Script<'_>, n: u64) {
    for time in (n.min(2)..=n).rev() {
        s.event(0, &signed(4, time, ""));
    }
    s.end(0);
    if n > 1 {
        // Demonstrate capacity on a timed page too.
        s.event(0, &signed(4, 2, ""));
        s.event(0, &signed(4, 1, ""));
        s.end(0);
    }
    for _ in 0..2 {
        s.event(0, &signed(4, 1, ""));
        s.end(0);
    }
}

#[test]
fn nip01_only_relay_can_finish_one_or_many_events_without_count() {
    let c = channel();
    for n in [1, 10] {
        let mut s = Script::new(&c);
        s.connect(0);
        timed_history(&mut s, n);
        if n == 1 {
            let Some(Client::Req(_, f)) = s.read.request(0) else {
                panic!()
            };
            assert_eq!((f.until, f.limit), (Some(1), Some(2)));
            s.event(0, &signed(4, 1, ""));
            s.end(0);
        }
        let Some(Client::Req(_, f)) = s.read.request(0) else {
            panic!("unexpected COUNT")
        };
        assert_eq!(f.until, Some(0));
        s.end(0);
        s.read.tick(DEADLINE);
        assert!(s.finish().complete());
    }
}

#[test]
fn nip01_probe_stuck_at_a_full_page_still_needs_count() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    let events: Vec<_> = (0..500).map(|i| signed(4, 8, &i.to_string())).collect();
    for _ in 0..3 {
        for e in &events {
            s.event(0, e);
        }
        s.end(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Count(..))));
}

#[test]
fn hidden_cap_above_last_filled_limit_needs_exact_count() {
    let c = channel();
    let mut s = Script::new(&c);
    let all: Vec<_> = (0..900).map(|i| signed(4, 10, &i.to_string())).collect();
    s.connect(0);
    for limit in [500, 500, 1000, 2000] {
        let Some(Client::Req(_, f)) = s.read.request(0) else {
            panic!()
        };
        assert_eq!(f.limit, Some(limit));
        for e in all.iter().take(limit.min(700) as usize) {
            s.event(0, e);
        }
        s.end(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Count(..))));
    s.count(0, 900, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
    s.read.tick(DEADLINE);
    assert!(!s.finish().complete());
}

#[test]
fn hidden_cap_followed_by_older_event_invalidates_a_short_probe() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    s.event(0, &signed(4, 11, "newer"));
    s.end(0);
    s.event(0, &signed(4, 11, "newer"));
    let first = signed(4, 10, "first");
    for _ in 0..3 {
        s.event(0, &first);
        s.end(0);
    }
    let Some(Client::Req(_, f)) = s.read.request(0) else {
        panic!()
    };
    assert_eq!(f.until, Some(9));
    s.event(0, &signed(4, 9, "older"));
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
    s.read.tick(DEADLINE);
    assert!(!s.finish().complete());
}

#[test]
fn hidden_cap_below_first_request_needs_count_without_a_larger_reply() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    let a = signed(4, 9, "a");
    let b = signed(4, 9, "b");
    for _ in 0..3 {
        s.event(0, &a);
        s.event(0, &b);
        s.end(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Count(..))));
}

fn capped_until(s: &mut Script<'_>, cap: usize) {
    const PLAIN: usize = 500;
    const SECOND: u64 = 10;
    let ties: Vec<_> = (0..cap)
        .map(|i| signed(4, SECOND, &i.to_string()))
        .collect();
    s.connect(0);
    for t in (1..=PLAIN - cap).rev() {
        s.event(0, &signed(4, SECOND + t as u64, ""));
    }
    for _ in 0..3 {
        for e in &ties {
            s.event(0, e);
        }
        s.end(0);
    }
    if let Some(Client::Req(_, f)) = s.read.request(0) {
        assert_eq!((f.until, f.limit), (Some(SECOND), Some(2)));
        s.event(0, &ties[0]);
        s.end(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Count(..))));
    s.count(0, cap as u64 + 1, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
    s.read.tick(DEADLINE);
}

#[test]
fn smaller_timed_cap_needs_count_even_after_a_full_plain_page() {
    let c = channel();
    let mut s = Script::new(&c);
    capped_until(&mut s, 100);
    assert!(!s.finish().complete());
}

#[test]
fn smaller_timed_cap_of_one_cannot_pass_the_two_event_probe() {
    let c = channel();
    let mut s = Script::new(&c);
    capped_until(&mut s, 1);
    assert!(!s.finish().complete());
}
