use crate::{
    channel::{Channel, ChannelSecret, Scope},
    event::{Draft, Event, Identity},
    relay::{Client, Filter, Reason, Relay, MAX_FRAME},
    Error,
};
use ofw_codec::hex;

pub fn channel() -> Channel {
    ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol)
}

pub fn signed(kind: u16, created_at: u64, content: &str) -> Event {
    let draft = Draft {
        kind,
        created_at,
        tags: vec![vec!["h".into(), hex::encode(&channel().id())]],
        content: content.into(),
    };
    Identity::from_bytes(&[1; 32])
        .unwrap()
        .sign(draft, &mut |buf| {
            buf.fill(7);
            Ok(())
        })
        .unwrap()
}

#[test]
fn client_requests_reuse_the_channel_filter_and_quote_ids() {
    let c = channel();
    let filter = Filter::new(&c);
    assert_eq!(
        Client::Req("a", filter).encode().unwrap(),
        format!(r#"["REQ","a",{}]"#, c.filter())
    );
    assert_eq!(Client::Close("a\"").encode().unwrap(), r#"["CLOSE","a\""]"#);
    let page = Filter {
        since: Some(2),
        until: Some(3),
        limit: Some(500),
        ..filter
    };
    let prefix = c.filter();
    let base = prefix.strip_suffix('}').unwrap();
    assert_eq!(
        Client::Req("p", page).encode().unwrap(),
        format!(r#"["REQ","p",{base},"since":2,"until":3,"limit":500}}]"#)
    );
    assert_eq!(
        Client::Count("c", filter).encode().unwrap(),
        format!(r#"["COUNT","c",{}]"#, c.filter())
    );
}

#[test]
fn event_frames_use_verified_events_in_both_directions() {
    let e = signed(4, 5, "],\"hi\"");
    assert_eq!(
        Client::Event(&e).encode().unwrap(),
        format!(r#"["EVENT",{}]"#, e.json().as_str())
    );
    let frame = format!(r#" [ "EV\u0045NT" , "a,\"]" , {} ] "#, e.json().as_str());
    let Relay::Event(id, got) = Relay::parse(frame.as_bytes()).unwrap() else {
        panic!()
    };
    assert_eq!(id, "a,\"]");
    assert_eq!(got.id(), e.id());
    assert!(Relay::parse(frame.replace("hi", "ho").as_bytes()).is_err());
}

#[test]
fn accepts_all_control_messages_and_preserves_reasons() {
    let id = [8; 32];
    let ok = format!(r#"["OK","{}",true,""]"#, hex::encode(&id));
    assert!(matches!(Relay::parse(ok.as_bytes()), Ok(Relay::Ok(got,true,_) ) if got == id));
    assert!(matches!(Relay::parse(br#"["EOSE","s"]"#), Ok(Relay::Eose(s, _)) if s=="s"));
    assert!(matches!(Relay::parse(br#"["NOTICE","n"]"#), Ok(Relay::Notice(s)) if s=="n"));
    assert!(matches!(Relay::parse(br#"["AUTH","c"]"#), Ok(Relay::Auth(s)) if s=="c"));
    assert!(matches!(
        Relay::parse(br#"["COUNT","a",{"count":0}]"#),
        Ok(Relay::Count(_, 0, false))
    ));
    assert!(matches!(
        Relay::parse(br#"["COUNT","a",{"count":99,"approximate":true}]"#),
        Ok(Relay::Count(_, 99, true))
    ));
    let closed = br#"["CLOSED","a","rate-limited: wait","25"]"#;
    let Relay::Closed(_, reason) = Relay::parse(closed).unwrap() else {
        panic!()
    };
    assert_eq!(reason.kind(), Reason::Other);
    assert_eq!(reason.message, "rate-limited: wait");
    assert_eq!(reason.params.as_deref(), Some("25"));
}

#[test]
fn refuses_unknown_malformed_or_concatenated_frames() {
    for bad in [
        r#"["UNKNOWN","x"]"#,
        r#"["EVENT","x",{}]"#,
        r#"["EOSE","x",1]"#,
        r#"["CLOSED","x"]"#,
        r#"["COUNT","x",{"count":-1}]"#,
        r#"["COUNT","x",{"count":0,"approximate":1}]"#,
        r#"["COUNT","x",{"count":0,"count":1}]"#,
        r#"["AUTH",false]"#,
        r#"["NOTICE","n"][]"#,
        r#"["OK","ab",true,""]"#,
        r#"["OK",true]"#,
        r#"["EOSE",""]"#,
        r#"["EVENT","a\",1]"#,
        r#"["COUNT","s",{"count":18446744073709551616}]"#,
    ] {
        assert!(Relay::parse(bad.as_bytes()).is_err(), "{bad}");
    }
    assert!(Relay::parse(&[0xff]).is_err());
}

#[test]
fn rejects_oversized_frames_and_bounds_subscription_ids_and_control_text() {
    assert_eq!(
        Relay::parse(&vec![0; MAX_FRAME + 1]).unwrap_err(),
        Error::Limit
    );
    for id in ["", &"a".repeat(65)] {
        assert!(Client::Close(id).encode().is_err());
        assert!(Relay::parse(format!(r#"["EOSE","{id}"]"#).as_bytes()).is_err());
    }
    assert!(Client::Close(&"🌻".repeat(64)).encode().is_ok());
    let notice = format!(r#"["NOTICE","{}"]"#, "a".repeat(8192));
    assert_eq!(Relay::parse(notice.as_bytes()).unwrap_err(), Error::Limit);
}

#[test]
fn rejection_prefix_is_required_and_success_may_be_empty() {
    let id = hex::encode(&[9; 32]);
    for reason in [
        "",
        "blocked",
        " blocked: denied",
        "auth required: login",
        ": no",
    ] {
        let ok = format!(r#"["OK","{id}",false,"{reason}"]"#);
        let closed = format!(r#"["CLOSED","a","{reason}"]"#);
        assert!(Relay::parse(ok.as_bytes()).is_err(), "{ok}");
        assert!(Relay::parse(closed.as_bytes()).is_err(), "{closed}");
    }
    let ok = format!(r#"["OK","{id}",true,""]"#);
    assert!(Relay::parse(ok.as_bytes()).is_ok());
    let custom = format!(r#"["OK","{id}",false,"new-code: busy"]"#);
    let Relay::Ok(_, false, why) = Relay::parse(custom.as_bytes()).unwrap() else {
        panic!()
    };
    assert_eq!(why.kind(), Reason::Other);
}

#[test]
fn malformed_rejection_cannot_retire_a_pending_publish() {
    let e = signed(4, 1, "");
    let mut session = crate::session::Session::default();
    session
        .send(Client::Event(&e), std::time::Duration::MAX)
        .unwrap();
    let ok = format!(r#"["OK","{}",false,"no"]"#, hex::encode(&e.id()));
    assert!(session.receive(ok.as_bytes()).is_err());
    assert!(session.pending(&e.id()));
}
