use super::Run;
use crate::testing::{hex, ok, InfoSpec};
use crate::{Draw, Exchange, FidoError};

#[test]
fn refuses_key_agreement_points_off_the_curve_or_mislabelled() {
    let mut run = Run::new(InfoSpec::pin_key());
    let bad = [vec![0x04], vec![0x01; 64]].concat();
    run.key.faults.agreement_point = Some(bad);
    let info = run.info();
    assert_eq!(run.exchange(&info).unwrap_err(), FidoError::BadKeyAgreement);
    assert!(run.rng.log().is_empty(), "no draw before the point passes");
    // {1: {1: 2, 3: -7, -1: 1, -2: x, -3: y}}: alg -7 isn't the key-agreement label.
    let point = crate::testing::public_key(&p256::SecretKey::from_slice(&[5; 32]).unwrap());
    let sec1 = crate::cose::sec1(&point);
    let mut enc = crate::cbor::Encoder::bare();
    enc.map(1)
        .int(1)
        .map(5)
        .int(1)
        .int(2)
        .int(3)
        .int(-7)
        .int(-1)
        .int(1);
    enc.int(-2).bytes(&sec1[1..33]).int(-3).bytes(&sec1[33..]);
    assert_eq!(
        Exchange::begin(&info, &ok(enc.finish()), &mut run.rng).unwrap_err(),
        FidoError::BadKeyAgreement
    );
    assert_eq!(
        Exchange::begin(&info, &ok(hex("a0")), &mut run.rng).unwrap_err(),
        FidoError::Malformed("keyAgreement")
    );
}

#[test]
fn each_exchange_draws_its_own_platform_key() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    let first = run.exchange(&info).unwrap();
    let second = run.exchange(&info).unwrap();
    let draws: Vec<_> = run
        .rng
        .drawn()
        .iter()
        .filter(|(draw, _)| *draw == Draw::FidoKeyAgreement)
        .map(|(_, bytes)| bytes.clone())
        .collect();
    assert_eq!(draws.len(), 2);
    assert_ne!(draws[0], draws[1]);
    assert_ne!(first.shared().bytes(), second.shared().bytes());
}

#[test]
fn an_entropy_failure_starts_no_exchange() {
    let mut run = Run::new(InfoSpec::pin_key());
    let info = run.info();
    run.rng.fail_next();
    assert_eq!(run.exchange(&info).unwrap_err(), FidoError::Entropy);
}
