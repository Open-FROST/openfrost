use super::*;

// A short page and a larger probe can both hit an undisclosed relay cap.
fn repeat(s: &mut Script<'_>, second: u64, cap: usize) {
    let events: Vec<_> = (0..cap)
        .map(|i| signed(4, second, &i.to_string()))
        .collect();
    for _ in 0..3 {
        if matches!(s.read.request(0), Some(Client::Count(..))) {
            break;
        }
        for event in &events {
            s.event(0, event);
        }
        s.end(0);
    }
    let Some(Client::Count(_, f)) = s.read.request(0) else {
        panic!("advanced past second {second} without checking the count")
    };
    assert_eq!((f.since, f.until), (Some(second), Some(second)));
}

#[test]
fn a_singleton_with_an_unseen_tie_cannot_finish() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    repeat(&mut s, 10, 1);
    s.count(0, 2, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
}

#[test]
fn an_earlier_singleton_cannot_prove_the_next_second_complete() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    for _ in 0..3 {
        s.event(0, &signed(4, 10, "first"));
        s.reply(0, &format!(r#"["EOSE","{}",["more"]]"#, s.id(0)));
        s.request(0);
    }
    s.count(0, 1, false);
    s.request(0);
    repeat(&mut s, 9, 1);
    s.count(0, 2, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
}

#[test]
fn a_shrinking_timed_cap_cannot_hide_fifty_matches() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    repeat(&mut s, 20, 500);
    s.count(0, 500, false);
    s.request(0);
    repeat(&mut s, 10, 100);
    s.count(0, 150, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
    s.read.tick(DEADLINE);
    assert!(!s.finish().complete());
}
