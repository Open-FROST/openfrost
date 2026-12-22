use crate::{
    relay::{Client, Filter, Reason, Relay},
    relay_tests::{channel, signed},
    session::{Session, Timeout},
    Error,
};
use ofw_codec::hex;
use std::time::Duration;

const DUE: Duration = Duration::from_secs(10);

#[test]
fn eose_is_per_subscription_and_live_events_continue_until_close() {
    let mut s = Session::default();
    let c = channel();
    for id in ["a", "b"] {
        s.send(Client::Req(id, Filter::new(&c)), DUE).unwrap();
        assert_eq!(s.eose(id), Some(false));
    }
    s.receive(br#"["EOSE","b"]"#).unwrap();
    assert_eq!(s.eose("b"), Some(true));
    assert_eq!(s.eose("a"), Some(false));
    let frame = format!(r#"["EVENT","b",{}]"#, signed(4, 1, "x").json().as_str());
    assert!(matches!(
        s.receive(frame.as_bytes()),
        Ok(Relay::Event(_, _))
    ));
    assert_eq!(s.send(Client::Close("b"), DUE).unwrap(), r#"["CLOSE","b"]"#);
    assert_eq!(s.eose("b"), None);
    assert_eq!(s.receive(frame.as_bytes()).unwrap_err(), Error::Unexpected);
}

#[test]
fn wrong_id_and_wrong_response_do_not_finish_requests() {
    let mut s = Session::default();
    let c = channel();
    let req = Client::Req("a", Filter::new(&c));
    s.send(req, DUE).unwrap();
    for bad in [
        r#"["EOSE","b"]"#,
        r#"["CLOSED","b","error: x"]"#,
        r#"["COUNT","a",{"count":1}]"#,
    ] {
        assert_eq!(s.receive(bad.as_bytes()).unwrap_err(), Error::Unexpected);
    }
    assert_eq!(s.eose("a"), Some(false));
    assert!(s.send(Client::Count("a", Filter::new(&c)), DUE).is_err());
    s.receive(br#"["EOSE","a"]"#).unwrap();
    s.send(req, DUE).unwrap();
    assert_eq!(s.eose("a"), Some(false));
}

#[test]
fn closed_retires_only_its_query_and_classifies_exact_prefixes() {
    let mut s = Session::default();
    for (text, kind) in [
        ("auth-required: login", Reason::AuthRequired),
        ("restricted:", Reason::Restricted),
        ("blocked: denied", Reason::Blocked),
        ("other: blocked: denied", Reason::Other),
        ("restricted-user:", Reason::Other),
    ] {
        s.send(Client::Req("a", Filter::new(&channel())), DUE)
            .unwrap();
        let frame = format!(r#"["CLOSED","a","{text}"]"#);
        let Relay::Closed(_, why) = s.receive(frame.as_bytes()).unwrap() else {
            panic!()
        };
        assert_eq!(why.kind(), kind);
        assert_eq!(s.eose("a"), None);
    }
}

#[test]
fn count_retires_on_result_or_refusal_and_auth_and_notice_pass_through() {
    let mut s = Session::default();
    let c = channel();
    let count = Client::Count("a", Filter::new(&c));
    s.send(count, DUE).unwrap();
    s.receive(br#"["AUTH","hello"]"#).unwrap();
    s.receive(br#"["NOTICE","busy"]"#).unwrap();
    assert!(s.receive(br#"["EOSE","a"]"#).is_err());
    let reply = br#"["COUNT","a",{"count":2}]"#;
    s.receive(reply).unwrap();
    assert!(s.receive(reply).is_err());
    s.send(count, DUE).unwrap();
    s.receive(br#"["CLOSED","a","blocked: no"]"#).unwrap();
    assert!(s.tick(DUE).is_empty());
}

#[test]
fn only_one_matching_ok_retires_a_publish() {
    let mut s = Session::default();
    let e = signed(4, 1, "");
    s.send(Client::Event(&e), DUE).unwrap();
    assert!(s.send(Client::Event(&e), DUE).is_err());
    let ok = |id: [u8; 32]| format!(r#"["OK","{}",false,"blocked: no"]"#, hex::encode(&id));
    assert!(s.receive(ok([0; 32]).as_bytes()).is_err());
    assert!(s.pending(&e.id()));
    s.receive(ok(e.id()).as_bytes()).unwrap();
    assert!(!s.pending(&e.id()));
    assert!(s.receive(ok(e.id()).as_bytes()).is_err());
}

#[test]
fn caller_deadlines_expire_once_and_only_unfinished_requests_need_close() {
    let mut s = Session::default();
    let c = channel();
    let f = Filter::new(&c);
    let e = signed(4, 1, "");
    for msg in [
        Client::Req("a", f),
        Client::Req("b", f),
        Client::Count("c", f),
        Client::Event(&e),
    ] {
        s.send(msg, DUE).unwrap();
    }
    s.receive(br#"["EOSE","b"]"#).unwrap();
    assert!(s.tick(DUE - Duration::from_nanos(1)).is_empty());
    let timeouts = s.tick(DUE);
    assert_eq!(timeouts.len(), 3);
    assert!(timeouts.iter().any(|x| matches!(x,Timeout::Subscription(id,close) if id=="a" && close.as_str()==r#"["CLOSE","a"]"#)));
    assert!(timeouts
        .iter()
        .any(|x| matches!(x,Timeout::Publish(id) if *id==e.id())));
    assert!(timeouts
        .iter()
        .any(|x| matches!(x,Timeout::Count(id) if id=="c")));
    assert_eq!(s.eose("b"), Some(true));
    assert!(s.tick(DUE).is_empty());
}

#[test]
fn prepared_requests_own_the_frame_and_respect_the_session_bound() {
    use crate::session::Prepared;
    let mut session = Session::default();
    let request = Prepared::new(Client::Req("page", Filter::new(&channel()))).unwrap();
    let frame = session.send_prepared(request, DUE, 1).unwrap();
    assert!(frame.starts_with(r#"["REQ","page","#));
    let count = Prepared::new(Client::Count("other", Filter::new(&channel()))).unwrap();
    assert_eq!(
        session.send_prepared(count, DUE, 1).unwrap_err(),
        Error::Limit
    );
    let close = Prepared::new(Client::Close("page")).unwrap();
    session.send_prepared(close, DUE, 1).unwrap();
    assert!(session.tick(DUE).is_empty());
}

#[test]
fn conflicts_take_precedence_over_capacity() {
    use crate::session::Prepared;
    let mut s = Session::default();
    let c = channel();
    let f = Filter::new(&c);
    let e = signed(4, 1, "");
    s.send(Client::Count("x", f), DUE).unwrap();
    s.send(Client::Event(&e), DUE).unwrap();
    s.send(Client::Req("live", f), DUE).unwrap();
    for invalid in [
        Client::Req("x", f),
        Client::Count("x", f),
        Client::Count("live", f),
        Client::Close("x"),
        Client::Close("gone"),
        Client::Event(&e),
    ] {
        let req = Prepared::new(invalid).unwrap();
        let error = s.send_prepared(req, DUE, 3).unwrap_err();
        assert_eq!(error, Error::Unexpected);
    }
    let req = Prepared::new(Client::Req("live", f)).unwrap();
    s.send_prepared(req, DUE, 3).unwrap();
    assert!(!s.redundant_close(&Prepared::new(Client::Close("x")).unwrap()));
    assert_eq!(s.tick(DUE).len(), 3);
}

#[test]
fn unsent_timeouts_do_not_register_requests_or_retire_an_open_subscription() {
    use crate::session::Prepared;
    let mut s = Session::default();
    let c = channel();
    let f = Filter::new(&c);
    let e = signed(4, 1, "");
    s.send(Client::Req("old", f), DUE).unwrap();
    let stale = |msg| s.unsent_timeout(&Prepared::new(msg).unwrap()).unwrap();
    assert!(matches!(stale(Client::Count("x", f)), Some(Timeout::Count(id)) if id=="x"));
    assert!(matches!(stale(Client::Event(&e)), Some(Timeout::Publish(id)) if id==e.id()));
    assert!(matches!(stale(Client::Req("old", f)), Some(Timeout::Subscription(id,_)) if id=="old"));
    assert!(stale(Client::Close("old")).is_none());
    assert_eq!(s.eose("old"), Some(false));
    assert!(!s.pending(&e.id()));
    assert_eq!(s.tick(DUE).len(), 1);
}
