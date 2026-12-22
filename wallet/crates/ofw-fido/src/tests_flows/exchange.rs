use super::{Run, PIN, RP};
use crate::cbor::decode;
use crate::testing::{hex, ok, InfoSpec};
use crate::{Exchange, FidoError, FidoPin, Info, Permission, PinError, RpId, Status, UvPath};

#[test]
fn the_token_request_carries_protocol_two_the_platform_key_and_one_permission() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let pin = FidoPin::from_bytes(PIN).unwrap();
    let (_, request) = exchange
        .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
        .unwrap();
    let value = decode(&request.as_bytes()[1..]).unwrap();
    let map = value.as_map().unwrap();
    assert_eq!(request.command(), 0x06);
    assert_eq!(map.int(1).and_then(|v| v.as_uint()), Some(2));
    assert_eq!(map.int(2).and_then(|v| v.as_uint()), Some(9));
    assert_eq!(
        map.int(6).and_then(|v| v.as_bytes()).map(<[u8]>::len),
        Some(32)
    );
    assert_eq!(map.int(9).and_then(|v| v.as_uint()), Some(2));
    assert_eq!(
        map.int(10).and_then(|v| v.as_text()),
        Some("openfrost:signer")
    );
    let key = map.int(3).unwrap().as_map().unwrap();
    assert_eq!(key.int(3).and_then(|v| v.as_int()), Some(-25));
}

#[test]
fn a_wrong_pin_ends_the_exchange_with_the_keys_status() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let wrong = FidoPin::from_bytes(b"0000").unwrap();
    let (exchange, request) = exchange
        .pin_token_request(&wrong, Permission::GetAssertion, RP, &mut run.rng)
        .unwrap();
    let answer = run.send(&request);
    assert_eq!(
        exchange.accept_token(&answer).unwrap_err(),
        FidoError::Status(Status::PinInvalid)
    );
    assert_eq!(run.key.retries, 7);
}

/// A PIN of three digits, which only `FidoPin::validate` refuses.
fn short_pin() -> FidoPin {
    let mut pin = FidoPin::new();
    for digit in *b"482" {
        pin.push(digit).unwrap();
    }
    pin
}

/// Starts an exchange and asks for a `ga` token by the PIN path.
fn asked(run: &mut Run, info: &Info) -> Exchange {
    let pin = FidoPin::from_bytes(PIN).unwrap();
    let exchange = run.exchange(info).unwrap();
    let (exchange, _) = exchange
        .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
        .unwrap();
    exchange
}

#[test]
fn an_exchange_asks_for_one_token_at_most() {
    let mut run = Run::new(InfoSpec::pin_key().option("uv", Some(true)));
    let info = run.info();
    let pin = FidoPin::from_bytes(PIN).unwrap();
    let exchange = asked(&mut run, &info);
    assert_eq!(
        exchange
            .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
            .unwrap_err(),
        FidoError::ExchangeUsed
    );
    let exchange = asked(&mut run, &info);
    assert_eq!(
        exchange
            .uv_token_request(Permission::GetAssertion, RP)
            .unwrap_err(),
        FidoError::ExchangeUsed
    );
    let held = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    assert_eq!(
        held.uv_token_request(Permission::GetAssertion, RP)
            .unwrap_err(),
        FidoError::ExchangeUsed
    );
}

#[test]
fn refuses_a_token_answer_that_no_request_asked_for() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let answer = ok(hex("a1 02 5830").into_iter().chain([0u8; 48]).collect());
    assert_eq!(
        exchange.accept_token(&answer).unwrap_err(),
        FidoError::TokenMissing
    );
}

#[test]
fn refuses_a_token_of_any_length_but_48_encrypted_bytes() {
    for len in [32usize, 47, 64] {
        let mut run = Run::new(InfoSpec::pin_key());
        let info = run.info();
        let exchange = asked(&mut run, &info);
        let mut body = vec![0xa1, 0x02, 0x58, len as u8];
        body.resize(4 + len, 0);
        assert_eq!(
            exchange.accept_token(&ok(body)).unwrap_err(),
            FidoError::Malformed("pinUvAuthToken"),
            "{len}"
        );
    }
}

#[test]
fn refuses_a_path_the_key_cannot_serve() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    assert_eq!(
        exchange
            .uv_token_request(Permission::GetAssertion, RP)
            .unwrap_err(),
        FidoError::NoUvPath
    );
    let mut run =
        Run::new(InfoSpec::pin_key().option("noMcGaPermissionsWithClientPin", Some(true)));
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let pin = FidoPin::from_bytes(PIN).unwrap();
    assert_eq!(
        exchange
            .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
            .unwrap_err(),
        FidoError::NoUvPath
    );
}

#[test]
fn a_failed_token_request_ends_the_exchange() {
    let mut small = InfoSpec::pin_key().option("uv", Some(true));
    small.max_msg_size = Some(100);
    let cases = [
        (InfoSpec::pin_key(), UvPath::Pin, FidoError::Entropy),
        (
            InfoSpec::pin_key(),
            UvPath::Pin,
            FidoError::Pin(PinError::TooShort),
        ),
        (small.clone(), UvPath::Pin, FidoError::RequestTooLarge),
        (small, UvPath::BuiltIn, FidoError::RequestTooLarge),
    ];
    for (spec, path, want) in cases {
        check_failed_token(spec, path, want);
    }
}

fn check_failed_token(spec: InfoSpec, path: UvPath, want: FidoError) {
    let mut run = Run::new(spec);
    let info = run.info();
    let mut exchange = run.exchange(&info).unwrap();
    let hook = exchange.record_shared_on_drop();
    if want == FidoError::Entropy {
        run.rng.fail_next();
    }
    let pin = match want {
        FidoError::Pin(_) => short_pin(),
        _ => FidoPin::from_bytes(PIN).unwrap(),
    };
    let error = match path {
        UvPath::Pin => exchange
            .pin_token_request(&pin, Permission::GetAssertion, RP, &mut run.rng)
            .unwrap_err(),
        UvPath::BuiltIn => exchange
            .uv_token_request(Permission::GetAssertion, RP)
            .unwrap_err(),
    };
    assert_eq!(error, want, "{path:?}");
    let snapshot = hook.lock().unwrap().take().expect("the exchange ended");
    assert_eq!(snapshot.bytes, vec![0; 64], "{path:?}");
}

#[test]
fn the_assertion_wipes_the_token_once_it_is_used() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(crate::UvSetting::On).unwrap();
    let info = run.info();
    let mut exchange = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    assert_eq!(format!("{exchange:?}"), "Exchange(..)");
    let token = exchange.token().unwrap();
    assert_eq!(token.bytes(), &run.key.token);
    let hook = token.record_on_drop();
    let salt1 = super::salt1();
    let (_, pending) = exchange
        .assertion(&entry, RP, &salt1, &mut run.rng)
        .unwrap();
    let snapshot = hook.lock().unwrap().take().expect("the token dropped");
    assert_eq!(snapshot.bytes, vec![0; 32]);
    assert_eq!(format!("{pending:?}"), "Assertion(..)");
}

#[test]
fn refuses_a_token_asked_for_another_rp_id() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(crate::UvSetting::On).unwrap();
    let info = run.info();
    let ga = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    let draws = run.rng.log().len();
    assert_eq!(
        ga.assertion(&entry, RpId::Wallet, &super::salt1(), &mut run.rng)
            .unwrap_err(),
        FidoError::WrongToken
    );
    assert_eq!(run.rng.log().len(), draws, "no draw for the assertion");
    let mc = run
        .token(&info, UvPath::Pin, Permission::MakeCredential)
        .unwrap();
    let draws = run.rng.log().len();
    let slot = ofw_keyslot::SlotId::new([0x51; 16]);
    assert_eq!(
        mc.credential(crate::UvSetting::On, RpId::Wallet, slot, &mut run.rng)
            .unwrap_err(),
        FidoError::WrongToken
    );
    assert_eq!(run.rng.log().len(), draws, "no draw for the credential");
}

#[test]
fn a_refused_command_wipes_the_token() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(crate::UvSetting::On).unwrap();
    let info = run.info();
    let mut exchange = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    let hook = exchange.token().unwrap().record_on_drop();
    assert_eq!(
        exchange
            .assertion(&entry, RpId::Wallet, &super::salt1(), &mut run.rng)
            .unwrap_err(),
        FidoError::WrongToken
    );
    let snapshot = hook.lock().unwrap().take().expect("the token dropped");
    assert_eq!(snapshot.bytes, vec![0; 32]);
}

#[test]
fn a_held_token_takes_no_second_answer() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let exchange = run
        .token(&info, UvPath::Pin, Permission::GetAssertion)
        .unwrap();
    let answer = run.log.last().unwrap().1.clone();
    assert_eq!(
        exchange.accept_token(&answer).unwrap_err(),
        FidoError::ExchangeUsed
    );
}
