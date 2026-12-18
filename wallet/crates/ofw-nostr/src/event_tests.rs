use crate::{event::*, Error};
use ofw_codec::hex;
use sha2::{Digest, Sha256};

fn signer() -> Identity {
    let mut sk = [0; 32];
    sk[31] = 1;
    Identity::from_bytes(&sk).unwrap()
}

fn draft() -> Draft {
    Draft {
        created_at: 123,
        kind: 42,
        tags: vec![vec!["t".into(), "/Γ".into()]],
        content: "a\n\"\\\x08\x01🌊".into(),
    }
}

#[test]
fn canonical_id_and_randomized_signatures() {
    let signer = signer();
    let a = signer.sign(draft(), &mut |_| Ok(())).unwrap();
    let b = signer
        .sign(draft(), &mut |dst| {
            dst.fill(1);
            Ok(())
        })
        .unwrap();
    let canonical = concat!(
        r#"[0,"79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798","#,
        r#"123,42,[["t","/Γ"]],"a\n\"\\\b\u0001🌊"]"#
    );
    assert_eq!(a.id().as_slice(), Sha256::digest(canonical).as_slice());
    assert_eq!(a.id(), b.id());
    assert_ne!(a.json(), b.json());
    for event in [a, b] {
        let parsed = Event::parse(event.json().as_bytes()).unwrap();
        assert_eq!(parsed.json(), event.json());
        assert_eq!(parsed.draft().content, draft().content);
        assert_eq!(parsed.author(), signer.public_key());
        assert_eq!(format!("{parsed:?}"), "Event(..)");
    }
}

#[test]
fn reject_changes_to_body_id_or_signature() {
    let event = signer().sign(draft(), &mut |_| Ok(())).unwrap();
    let raw = event.json();
    let id = hex::encode(&event.id());
    for bad in [
        raw.replace(&id, &"0".repeat(64)),
        raw.replace(&id, &id.to_uppercase()),
        raw.replace("123,", "124,"),
        raw.replace("Γ", "G"),
        raw.replace("🌊", "x"),
        raw.replace("123,", "123.0,"),
        raw.replace("123,", "-1,"),
        raw.replace("42,", "65578,"),
        raw.replace("\"t\"", "1"),
        raw.replace('{', "{\"kind\":42,"),
        raw.replace('{', "{\"extra\":0,"),
        raw.replace("\"sig\":\"", "\"sig\":\"00"),
        format!("{} null", raw.as_str()),
    ] {
        assert_ne!(raw, bad);
        assert!(Event::parse(bad.as_bytes()).is_err());
    }
    let start = raw.find("\"sig\":\"").unwrap() + 7;
    let mut bad = raw.as_str().to_owned();
    bad.replace_range(start..start + 128, &"0".repeat(128));
    assert!(Event::parse(bad.as_bytes()).is_err());
}

#[test]
fn keys_and_aux_fail_closed() {
    let mut fail = |_: &mut [u8]| Err(std::io::ErrorKind::Other.into());
    assert_eq!(format!("{:#?}", signer()), "Identity(..)");
    assert!(matches!(Identity::generate(&mut fail), Err(Error::Entropy)));
    assert!(matches!(
        signer().sign(draft(), &mut fail),
        Err(Error::Entropy)
    ));
    assert!(Identity::from_bytes(&[0; 32]).is_err());
    let mut large = draft();
    large.content = "x".repeat(crate::nip44::MAX_CONTENT + 1).into();
    assert!(matches!(signer().sign(large, &mut fail), Err(Error::Limit)));
}
