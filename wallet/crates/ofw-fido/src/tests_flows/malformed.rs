//! Answers with a field missing or of the wrong type, each refused with the field's name.

use ofw_keyslot::{SecurityKeyParams, SlotId, TRANSPORT_USB};

use super::{salt1, Run, RP};
use crate::cbor::Encoder;
use crate::testing::{ok, InfoSpec};
use crate::{Assertion, Creation, FidoError, Permission, UvPath, UvSetting};

fn pending_assertion() -> (Run, SecurityKeyParams, Assertion) {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::Off).unwrap();
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let (_, pending) = exchange
        .assertion(&entry, RP, &salt1(), &mut run.rng)
        .unwrap();
    (run, entry, pending)
}

fn pending_creation() -> Creation {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    let slot = SlotId::new([1; 16]);
    exchange
        .credential(UvSetting::On, RP, slot, &mut run.rng)
        .unwrap()
        .1
}

fn assertion_answer(
    entry: &SecurityKeyParams,
    credential: bool,
    auth: Option<&[u8]>,
    sig: bool,
) -> Vec<u8> {
    let mut enc = Encoder::bare();
    enc.map(usize::from(credential) + usize::from(auth.is_some()) + usize::from(sig));
    if credential {
        enc.int(1)
            .map(2)
            .text("id")
            .bytes(&entry.credential_id)
            .text("type")
            .text("public-key");
    }
    if let Some(auth) = auth {
        enc.int(2).bytes(auth);
    }
    if sig {
        enc.int(3).bytes(&[0x30, 0x00]);
    }
    ok(enc.finish())
}

#[test]
fn an_assertion_needs_a_descriptor_with_an_id_authdata_and_a_signature() {
    let auth = [0u8; 37];
    let (_, entry, pending) = pending_assertion();
    let answer = assertion_answer(&entry, false, Some(&auth), true);
    assert_eq!(
        pending.finish(&answer).unwrap_err(),
        FidoError::Malformed("credential")
    );
    let (_, entry, pending) = pending_assertion();
    let answer = assertion_answer(&entry, true, None, true);
    assert_eq!(
        pending.finish(&answer).unwrap_err(),
        FidoError::Malformed("authData")
    );
    let (_, entry, pending) = pending_assertion();
    let answer = assertion_answer(&entry, true, Some(&auth), false);
    assert_eq!(
        pending.finish(&answer).unwrap_err(),
        FidoError::Malformed("signature")
    );
    let (_, _, pending) = pending_assertion();
    let mut enc = Encoder::bare();
    enc.map(3).int(1).map(1).text("type").text("public-key");
    enc.int(2).bytes(&auth).int(3).bytes(&[0]);
    assert_eq!(
        pending.finish(&ok(enc.finish())).unwrap_err(),
        FidoError::Malformed("credential")
    );
}

#[test]
fn a_credential_answer_needs_a_text_fmt() {
    let mut enc = Encoder::bare();
    enc.map(2).int(2).bytes(&[0; 37]).int(3).map(0);
    assert_eq!(
        pending_creation()
            .finish(&ok(enc.finish()), TRANSPORT_USB)
            .unwrap_err(),
        FidoError::Malformed("fmt")
    );
    let mut enc = Encoder::bare();
    enc.map(3)
        .int(1)
        .uint(1)
        .int(2)
        .bytes(&[0; 37])
        .int(3)
        .map(0);
    assert_eq!(
        pending_creation()
            .finish(&ok(enc.finish()), TRANSPORT_USB)
            .unwrap_err(),
        FidoError::Malformed("fmt")
    );
}

#[test]
fn a_credential_answer_needs_attstmt_and_authdata() {
    let mut enc = Encoder::bare();
    enc.map(3)
        .int(1)
        .text("none")
        .int(2)
        .bytes(&[0; 37])
        .int(3)
        .array(0);
    assert_eq!(
        pending_creation()
            .finish(&ok(enc.finish()), TRANSPORT_USB)
            .unwrap_err(),
        FidoError::Malformed("attStmt")
    );
    let mut enc = Encoder::bare();
    enc.map(2).int(1).text("none").int(3).map(0);
    assert_eq!(
        pending_creation()
            .finish(&ok(enc.finish()), TRANSPORT_USB)
            .unwrap_err(),
        FidoError::Malformed("authData")
    );
}
