//! Exercise all three strict parsers and lower-case link emission.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_nostr::channel::{Flow, Link};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let accepted = [Flow::Keygen, Flow::Recovery, Flow::Signing]
        .into_iter()
        .filter(|flow| Link::parse_for(text, *flow).is_ok())
        .count();
    let Ok(link) = Link::parse(text) else {
        assert_eq!(accepted, 0);
        return;
    };
    assert_eq!(accepted, 1);
    let encoded = link.encode().expect("the link fits its fixed buffer");
    assert!(encoded.as_bytes().eq_ignore_ascii_case(data));
    assert!(!encoded.as_bytes().iter().any(u8::is_ascii_uppercase));
    let canonical = std::str::from_utf8(encoded.as_bytes()).unwrap();
    let again = Link::parse(canonical).unwrap();
    assert_eq!(again.binding, link.binding);
    assert_eq!(again.channel().id(), link.channel().id());
    assert_eq!(format!("{link:?}"), "Link(..)");
});
