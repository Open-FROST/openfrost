use super::*;

#[test]
fn each_relay_has_its_own_inclusive_cursor_and_starts_at_500() {
    let c = channel();
    let mut s = Script::new(&c);
    for r in 0..2 {
        let first = s.connect(r);
        assert!(first.contains(r#""limit":500"#));
        assert!(!first.contains("until"));
        s.event(r, &signed(4, 20, ""));
    }
    s.event(0, &signed(4, 10, ""));
    assert!(s.end(0).contains(r#""until":10"#));
    assert!(s.end(1).contains(r#""until":20"#));
}

#[test]
fn decryption_filters_and_deduplicates_across_relays_oldest_first_high_id_first() {
    let c = channel();
    let mut s = Script::new(&c);
    let a = signed(4, 10, "a");
    let b = signed(4, 10, "b");
    let early = signed(4, 1, "early");
    for r in 0..2 {
        s.connect(r);
        for e in [&a, &b, &a, &early, &signed(4, 0, "reject")] {
            s.event(r, e);
        }
        s.read.failed(r).unwrap();
    }
    let batch = s.finish();
    let ids: Vec<_> = batch
        .events()
        .map(|json| Event::parse(json.as_bytes()).unwrap().id())
        .collect();
    assert_eq!(ids, [early.id(), a.id().max(b.id()), a.id().min(b.id())]);
}

#[test]
fn wrong_kind_or_channel_fails_even_when_the_hook_would_reject() {
    let other = crate::channel::ChannelSecret::from_bytes(&[4; 16])
        .channel(crate::channel::Scope::Protocol);
    for (c, kind) in [(channel(), 1), (other, 4)] {
        let mut s = Script::new(&c);
        s.connect(0);
        s.event(0, &signed(kind, 1, "reject"));
        assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Filter)));
    }
}

#[test]
fn newer_than_the_page_fails_before_deduplication() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    let e = signed(4, 3, "x");
    s.event(0, &e);
    s.event(0, &signed(4, 2, ""));
    s.end(0);
    s.event(0, &e);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Newer)));
}

fn stalled(s: &mut Script<'_>, time: u64) -> String {
    let e = signed(4, time, "reject");
    s.connect(0);
    for _ in 0..2 {
        s.event(0, &e);
        s.end(0);
    }
    let long = s.read.request(0).unwrap().encode().unwrap();
    assert!(long.contains(r#""limit":1000"#));
    // The probe repeats an id, so only COUNT can resolve this second.
    s.event(0, &e);
    s.event(0, &e);
    s.end(0)
}

#[test]
fn exact_count_checks_distinct_envelopes_including_undecryptable_ones() {
    let c = channel();
    let mut s = Script::new(&c);
    let count = stalled(&mut s, 9);
    assert!(count.starts_with(r#"["COUNT","#));
    assert!(count.contains(r#""since":9,"until":9"#));
    assert!(!count.contains("limit"));
    s.count(0, 1, false);
    assert!(s.request(0).contains(r#""until":8"#));
    s.end(0);
    s.read.tick(DEADLINE);
    let batch = s.finish();
    assert!(batch.complete());
    assert_eq!(batch.events().count(), 0);
}

#[test]
fn epoch_second_never_wraps_and_all_relays_can_read_in_full() {
    let c = channel();
    let mut s = Script::new(&c);
    stalled(&mut s, 0);
    s.count(0, 1, false);
    s.connect(1);
    s.end(1);
    assert!(s.finish().complete());
}

#[test]
fn approximate_mismatched_or_refused_count_cannot_prove_a_second() {
    for (n, approx) in [(1, true), (0, false), (2, false)] {
        let c = channel();
        let mut s = Script::new(&c);
        stalled(&mut s, 10);
        s.count(0, n, approx);
        assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
    }
    let c = channel();
    let mut s = Script::new(&c);
    stalled(&mut s, 10);
    s.reply(
        0,
        &format!(r#"["CLOSED","{}","unsupported: COUNT"]"#, s.id(0)),
    );
    assert!(matches!(s.read.status(0), Some(Status::Failed(_))));
}

#[test]
fn longer_page_reaches_an_older_second_without_skipping_new_ties() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    for _ in 0..2 {
        s.event(0, &signed(4, 5, ""));
        s.end(0);
    }
    s.event(0, &signed(4, 5, ""));
    s.event(0, &signed(4, 5, "more"));
    s.event(0, &signed(4, 4, "older"));
    assert!(s.end(0).contains(r#""until":4,"limit":500"#));
    s.read.failed(0).unwrap();
    s.read.tick(DEADLINE);
    assert_eq!(s.finish().events().count(), 3);
}

#[test]
fn endless_pages_stop_before_request_201() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    for t in (1..=200).rev() {
        s.event(0, &signed(4, t, ""));
        s.end(0);
    }
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Pages)));
    s.read.tick(DEADLINE);
    assert!(!s.finish().complete());
}

#[test]
fn a_page_cannot_flood_the_reader_with_duplicate_events() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    let e = signed(4, 10, "reject");
    for _ in 0..=500 {
        s.event(0, &e);
    }
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Limit)));
}

#[test]
fn the_ten_thousand_event_limit_is_shared_across_relays() {
    let c = channel();
    let mut s = Script::new(&c);
    for r in 0..2 {
        s.connect(r);
        for page in 0..10 {
            for i in 0..500 {
                let time = 10001 - (r as u64 * 5000 + page * 500 + i);
                s.event(r, &signed(4, time, ""));
            }
            s.end(r);
        }
    }
    assert_eq!(s.read.status(1), Some(Status::Reading));
    s.event(1, &signed(4, 1, ""));
    assert_eq!(s.read.status(1), Some(Status::Failed(Fault::Limit)));
    s.end(0);
    if s.read.request(0).is_some() {
        s.read.failed(0).unwrap();
    }
    let batch = s.finish();
    assert_eq!(batch.events().count(), 10000);
    assert!(!batch.complete());
}

#[test]
fn retained_json_stays_within_32_mib_across_relays() {
    let c = channel();
    let mut s = Script::new(&c);
    let body = "a".repeat(crate::nip44::MAX_CONTENT);
    let bytes = signed(4, 1, &body).json().len();
    let max = 32 * 1024 * 1024 / bytes;
    s.connect(0);
    s.connect(1);
    for i in 0..=max {
        s.event(i % 2, &signed(4, (max - i) as u64, &body));
    }
    assert_eq!(s.read.status(max % 2), Some(Status::Failed(Fault::Limit)));
    s.read.failed(1 - max % 2).unwrap();
    let batch = s.finish();
    assert_eq!(batch.events().count(), max);
    assert!(!batch.complete());
}

#[test]
fn page_order_rejects_ascending_history_even_with_a_full_peer() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(1);
    s.end(1);
    s.connect(0);
    s.event(0, &signed(4, 1, "old"));
    s.event(0, &signed(4, 1000, "reject"));
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Newer)));
    assert!(!s.finish().complete());
}

#[test]
fn page_order_checks_the_previous_event_even_below_until() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    s.event(0, &signed(4, 10, ""));
    s.end(0);
    s.event(0, &signed(4, 5, ""));
    s.event(0, &signed(4, 6, ""));
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Newer)));
}

#[test]
fn late_access_refusals_never_hide_a_partial_read_or_an_unchecked_count() {
    for prefix in ["auth-required:", "restricted:", "blocked:"] {
        for stage in ["partial", "next", "count"] {
            let c = channel();
            let mut s = Script::new(&c);
            s.connect(1);
            s.end(1);
            let expected = if stage == "count" {
                stalled(&mut s, 10);
                Fault::Unchecked
            } else {
                s.connect(0);
                s.event(0, &signed(4, 10, "reject"));
                if stage == "next" {
                    s.end(0);
                }
                Fault::Relay
            };
            s.reply(0, &format!(r#"["CLOSED","{}","{prefix} denied"]"#, s.id(0)));
            assert_eq!(s.read.status(0), Some(Status::Failed(expected)));
            assert!(!s.finish().complete());
        }
    }
}
