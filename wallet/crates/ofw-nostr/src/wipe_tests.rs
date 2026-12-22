use crate::{channel::*, event::*, message::*, vectors::raw, wire::Wire};
use ofw_secret::watch;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn temporary_keys_erase_the_original_slots_during_unwind() {
    use crate::buffer::{TemporaryPair, TemporaryScalar};
    use secp256k1::{Keypair, Secp256k1, SecretKey};

    let mut scalar = SecretKey::from_slice(&[42; 32]).unwrap();
    let mut pair = Keypair::from_secret_key(&Secp256k1::signing_only(), &scalar);
    let mut erased_scalar = scalar;
    let mut erased_pair = pair;
    erased_scalar.non_secure_erase();
    erased_pair.non_secure_erase();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let pair = TemporaryPair(&mut pair);
        let scalar = TemporaryScalar(&mut scalar);
        assert_eq!(pair.0.secret_key(), *scalar.0);
        panic!("interrupted key operation")
    }));
    assert!(result.is_err());
    assert_eq!(pair.secret_bytes(), erased_pair.secret_bytes());
    assert_eq!(scalar, erased_scalar);
}

fn assert_wiped(expected: &[u8]) {
    let records = watch::take();
    assert!(
        records.iter().any(|r| r.before() == expected),
        "buffer not watched"
    );
    for record in records {
        let after = record.after();
        assert_eq!(after.len, 0);
        assert!(after.bytes.iter().all(|b| *b == 0));
    }
}

#[test]
fn recovery_point_wipes_on_success_and_truncated_post() {
    let mut bytes = raw("SharePost");
    let end = bytes.len() - size_of::<bool>();
    let point = bytes[end - size_of::<Point>()..end].to_vec();
    watch::take();
    drop(SharePost::decode(&bytes).unwrap());
    assert_wiped(&point);
    bytes.pop();
    assert!(SharePost::decode(&bytes).is_err());
    assert_wiped(&point);
}

#[test]
fn master_app_key_wipes_in_inputs_outputs_and_invalid_paths() {
    let (data, _) = ChannelInitData::decode(&raw("ChannelInitData")).unwrap();
    let mut key = data.root_shared_key[0].to_vec();
    key.extend([9; 32]);
    let mut owner = vec![1];
    owner.extend(&key);
    owner.extend([0, 1, 1, 2]);
    let mut input = vec![32];
    input.extend([0; 32]);
    input.extend([0, 1]);
    input.extend(&owner);
    input.push(0);
    let output = [&[1][..], &owner].concat();
    watch::take();
    drop(Input::decode(&input).unwrap());
    assert_wiped(&key);
    drop(Output::decode(&output).unwrap());
    assert_wiped(&key);
    owner.pop();
    assert!(SpkOwner::decode(&owner).is_err());
    assert_wiped(&key);
}

#[test]
fn binary_success_and_decode_error_wipe() {
    let mut data = raw("SigningMessage::Request");
    watch::take();
    let s = SigningMessage::decode(&data).unwrap().0.content().unwrap();
    assert_wiped(&data);
    drop(SigningMessage::from_content(&s).unwrap());
    assert_wiped(&data);
    data.pop();
    let malformed = ofw_codec::base64::encode(&data);
    assert!(SigningMessage::from_content(&malformed).is_err());
    assert_wiped(&data);
}

#[test]
fn root_coefficients_wipe_even_if_a_later_field_fails() {
    let mut data = raw("ChannelInitData");
    let root = ChannelInitData::decode(&data)
        .unwrap()
        .0
        .root_shared_key
        .to_vec();
    watch::take();
    drop(ChannelInitData::decode(&data).unwrap());
    assert_wiped(root.as_flattened());
    data.pop();
    assert!(ChannelInitData::decode(&data).is_err());
    assert_wiped(root.as_flattened());
}

fn event() -> Event {
    let key = Identity::from_bytes(&[1; 32]).unwrap();
    let request = SigningMessage::decode(&raw("SigningMessage::Request"))
        .unwrap()
        .0;
    let draft = Draft {
        created_at: 11,
        kind: 9001,
        tags: vec![],
        content: request.content().unwrap(),
    };
    key.sign(draft, &mut |_| Ok(())).unwrap()
}

#[test]
fn inner_content_wipes_on_parse_success_and_failure() {
    let event = event();
    let json = event.json();
    let expected = event.draft().content.as_bytes();
    watch::take();
    drop(Event::parse(json.as_bytes()).unwrap());
    assert_wiped(expected);
    let bad = json.replace("\"sig\":", "\"sig\":!");
    assert!(Event::parse(bad.as_bytes()).is_err());
    assert_wiped(expected);
}

#[test]
fn seal_wipes_inner_json_during_unwind() {
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Signing(None));
    let event = event();
    let json = event.json();
    watch::take();
    let failure = catch_unwind(AssertUnwindSafe(|| {
        c.seal(&event, 1, &mut |_| panic!("rng"))
    }));
    assert!(failure.is_err());
    assert_wiped(json.as_bytes());
}

#[test]
fn link_ownership_covers_success_and_failure() {
    let link = Link {
        binding: Binding::Signing([1; 32]),
        secret: ChannelSecret::from_bytes(&[2; 16]),
    };
    let mut text = link.encode().unwrap();
    watch::take();
    watch::watch(&mut text);
    assert!(Link::parse_secret(text).is_ok());
    assert_wiped(link.encode().unwrap().as_bytes());
    let mut bad = ofw_secret::Secret::from_bytes(&[255]);
    watch::watch(&mut bad);
    assert!(Link::parse_secret(bad).is_err());
    assert_wiped(&[255]);
}

#[test]
fn malformed_base64_fails_before_writing_a_destination() {
    watch::take();
    for bad in ["Ag=", "AB==", "A===", "AQ-=", "AQ==\\n"] {
        assert!(u8::from_content(bad).is_err());
    }
    assert!(watch::take().is_empty());
    assert!(bool::from_content("/w==").is_err());
    assert_wiped(&[255]);
}

#[test]
fn debug_hides_message_and_event_buffers() {
    let message = SigningMessage::decode(&raw("SigningMessage::Request"))
        .unwrap()
        .0;
    assert_eq!(format!("{:?}", message.encode().unwrap()), "Encoded(..)");
    assert_eq!(format!("{:?}", message.content().unwrap()), "Text(..)");
    assert_eq!(format!("{:?}", event().json()), "Text(..)");
}

#[test]
fn publish_frame_wipes_without_an_intermediate_json_copy() {
    let event = crate::relay_tests::signed(42, 5, "private chat");
    let body = event.json();
    let expected = format!(r#"["EVENT",{}]"#, body.as_str());
    watch::take();
    let frame = crate::relay::Client::Event(&event).encode().unwrap();
    assert_eq!(frame.as_str(), expected);
    assert!(!watch::take().iter().any(|r| r.before() == body.as_bytes()));
    drop(frame);
    assert_wiped(expected.as_bytes());
}
