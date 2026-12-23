use crate::{
    channel::Channel,
    event::Event,
    history::{Batch, Fault, Read, Replay, Status},
    relay::{Client, Relay},
    relay_tests::{channel, signed},
    session::{Session, Timeout},
    Error,
};
use std::time::Duration;

mod busy;
mod caps;
mod pages;
mod replay;

const START: Duration = Duration::from_secs(10);
const DEADLINE: Duration = Duration::from_secs(20);

struct Script<'a> {
    read: Read<'a>,
    sessions: [Session; 2],
}

impl<'a> Script<'a> {
    fn new(c: &'a Channel) -> Self {
        Self {
            read: Read::new(c, [0, 1], 1, START),
            sessions: Default::default(),
        }
    }

    fn connect(&mut self, r: usize) -> String {
        self.read.connected(r, START).unwrap();
        self.request(r)
    }

    fn request(&mut self, r: usize) -> String {
        let request = self.read.request(r).unwrap();
        self.sessions[r]
            .send(request, DEADLINE)
            .unwrap()
            .as_str()
            .to_owned()
    }

    fn id(&self, r: usize) -> String {
        match self.read.request(r).unwrap() {
            Client::Req(id, _) | Client::Count(id, _) => id.into(),
            _ => panic!(),
        }
    }

    fn reply(&mut self, r: usize, frame: &str) {
        let msg = self.sessions[r].receive(frame.as_bytes()).unwrap();
        if let Relay::Eose(id, _) = &msg {
            self.sessions[r].send(Client::Close(id), DEADLINE).unwrap();
        }
        self.read
            .receive(r, msg, |e| e.draft().content.as_str() != "reject")
            .unwrap();
    }

    fn event(&mut self, r: usize, e: &Event) {
        self.reply(
            r,
            &format!(r#"["EVENT","{}",{}]"#, self.id(r), e.json().as_str()),
        );
    }

    fn end(&mut self, r: usize) -> String {
        self.reply(r, &format!(r#"["EOSE","{}"]"#, self.id(r)));
        if self.read.request(r).is_some() {
            self.request(r)
        } else {
            String::new()
        }
    }

    fn count(&mut self, r: usize, n: u64, approx: bool) {
        self.reply(
            r,
            &format!(
                r#"["COUNT","{}",{{"count":{n},"approximate":{approx}}}]"#,
                self.id(r)
            ),
        );
    }

    fn finish(self) -> Batch {
        self.read.finish().unwrap()
    }
}

#[test]
fn one_full_and_all_other_relays_unreachable_is_complete_at_two_seconds() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    s.end(0);
    assert_eq!(s.read.status(0), Some(Status::Full));
    s.read.tick(START + Duration::from_millis(1999));
    assert_eq!(s.read.status(1), Some(Status::Connecting));
    s.read.tick(START + Duration::from_secs(2));
    assert_eq!(s.read.status(1), Some(Status::Unreachable));
    assert!(s.finish().complete());
}

#[test]
fn connecting_late_without_a_tick_and_no_relays_both_lack_a_full_read() {
    let c = channel();
    let mut read = Read::new(&c, [0], 1, START);
    assert!(read.connected(0, DEADLINE).is_err());
    assert_eq!(read.status(0), Some(Status::Unreachable));
    assert!(!read.finish().unwrap().complete());
    assert!(!Read::new(&c, [], 1, START).finish().unwrap().complete());
    assert!(Read::new(&c, [1], 1, START).finish().is_err());
}

#[test]
fn only_the_three_access_refusals_count_as_unreachable() {
    for (why, complete) in [
        ("restricted: no", true),
        ("blocked:", true),
        ("auth-required: login", true),
        ("error: failed", false),
        ("blocked-user:", false),
    ] {
        let c = channel();
        let mut s = Script::new(&c);
        s.connect(0);
        s.connect(1);
        s.end(1);
        s.reply(0, &format!(r#"["CLOSED","{}","{why}"]"#, s.id(0)));
        assert_eq!(s.finish().complete(), complete);
    }
}

#[test]
fn a_failed_relay_spoils_an_otherwise_full_read() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    s.end(0);
    s.read.failed(1).unwrap();
    assert!(!s.finish().complete());
}

#[test]
fn no_eose_times_out_even_after_receiving_events() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    s.event(0, &signed(4, 4, ""));
    s.connect(1);
    s.end(1);
    let Some(Timeout::Subscription(id, _)) = s.sessions[0].tick(DEADLINE).pop() else {
        panic!()
    };
    s.read.timeout(0, &id).unwrap();
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Timeout)));
    let batch = s.finish();
    assert!(!batch.complete());
    assert_eq!(batch.events().count(), 1);
}

#[test]
fn wrong_subscription_cannot_finish_or_time_out_a_page() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    let wrong = Relay::parse(br#"["EOSE","x"]"#).unwrap();
    assert_eq!(s.read.receive(0, wrong, |_| true), Err(Error::Unexpected));
    assert_eq!(s.read.timeout(0, "x"), Err(Error::Unexpected));
    assert_eq!(s.read.status(0), Some(Status::Reading));
    s.end(0);
    assert_eq!(s.read.status(0), Some(Status::Full));
}

mod lookup;

#[test]
fn eose_hints_cannot_substitute_for_a_boundary_check() {
    for (hints, status) in [
        (r#"["future","finish"]"#, Status::Reading),
        (r#"["more"]"#, Status::Reading),
        (r#"["future"]"#, Status::Reading),
        (r#"[]"#, Status::Reading),
        (r#"["finish","auth"]"#, Status::Failed(Fault::Unchecked)),
        (r#"["more","finish"]"#, Status::Failed(Fault::Unchecked)),
    ] {
        let c = channel();
        let mut s = Script::new(&c);
        s.connect(0);
        s.event(0, &signed(4, 1, ""));
        s.reply(0, &format!(r#"["EOSE","{}",{hints}]"#, s.id(0)));
        assert_eq!(s.read.status(0), Some(status));
    }
}

#[test]
fn eose_hints_cannot_make_an_empty_more_page_complete() {
    let c = channel();
    let mut s = Script::new(&c);
    s.connect(0);
    s.reply(0, &format!(r#"["EOSE","{}",["more"]]"#, s.id(0)));
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
}

#[test]
fn eose_hints_are_a_bounded_array_of_strings() {
    for invalid in [r#"["EOSE","a",[1]]"#, r#"["EOSE","a",["finish"],[]]"#] {
        assert!(Relay::parse(invalid.as_bytes()).is_err());
    }
    for n in [16, 17] {
        let frame = format!(r#"["EOSE","a",[{}]]"#, vec![r#""x""#; n].join(","));
        assert_eq!(Relay::parse(frame.as_bytes()).is_ok(), n == 16);
    }
}

#[test]
fn eose_hints_cannot_finish_a_capped_second_even_on_a_larger_probe() {
    let c = channel();
    let mut s = Script::new(&c);
    let ties: Vec<_> = (0..500).map(|i| signed(4, 10, &i.to_string())).collect();
    s.connect(0);
    for limit in [500, 500, 1000] {
        let Some(Client::Req(_, filter)) = s.read.request(0) else {
            panic!()
        };
        assert_eq!(filter.limit, Some(limit));
        for e in &ties {
            s.event(0, e);
        }
        s.reply(0, &format!(r#"["EOSE","{}",["finish"]]"#, s.id(0)));
        assert_eq!(s.read.status(0), Some(Status::Reading));
        s.request(0);
    }
    assert!(matches!(s.read.request(0), Some(Client::Count(..))));
    s.count(0, 501, false);
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Unchecked)));
    s.read.tick(DEADLINE);
    assert!(!s.finish().complete());
}
