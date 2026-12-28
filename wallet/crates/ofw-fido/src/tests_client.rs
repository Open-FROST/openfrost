use crate::{
    testing::{hex, InfoSpec, ScriptedEntropy},
    testkey::FakeKey,
    tests_flows::PIN,
    *,
};
use ofw_keyslot::{
    FactorId, FidoUv, KeyError, Platform, Salt, SecurityKey, SecurityKeyParams, SlotId, StoreId,
    TRANSPORT_USB,
};

fn factor(platform: Platform) -> FactorId {
    FactorId {
        platform,
        store: StoreId::new([0x11; 16]),
        slot: SlotId::new([0x22; 16]),
        salt: Salt::new([0x33; 32]),
    }
}

#[derive(Default)]
struct Prompts {
    pins: usize,
    confirms: usize,
    confirmed: bool,
}

impl PinPrompt for Prompts {
    fn pin(&mut self) -> Result<FidoPin, KeyError> {
        self.pins += 1;
        Ok(FidoPin::from_bytes(PIN).unwrap())
    }
    fn confirm_last_try(&mut self) -> bool {
        self.confirms += 1;
        self.confirmed
    }
}

impl Authenticator for FakeKey {
    fn select(&mut self, _: FactorId, _: Option<&SecurityKeyParams>) -> Result<u8, KeyError> {
        Ok(TRANSPORT_USB)
    }
    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError> {
        let reply = self.handle(request.as_bytes());
        out[..reply.len()].copy_from_slice(&reply);
        Ok(reply.len())
    }
}

#[test]
fn client_repeats_the_vector_with_fresh_agreements() {
    let id = factor(Platform::Desktop);
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    let params = client.create(id, true).unwrap();
    assert_eq!(params.uv, FidoUv::Pin);
    assert_eq!(params.transports, TRANSPORT_USB);
    let expected = hex("ac0773d4e0e1a99625d4ac688c25d61188f508a7a103563bf8d770693045b487");
    for _ in 0..2 {
        let mut out = client.assertion(id, &params).unwrap();
        assert!(out.as_mut_bytes() == expected);
    }
    let salt = hex("0edd7d87b2a9373d9064104ede5b0a8811499ffeffbb5935b06728e321b06775");
    assert_eq!(key.seen.salts, [salt.clone(), salt]);
    assert_eq!(prompts.pins, 3);
    let agreements: Vec<_> = rng
        .drawn()
        .iter()
        .filter(|(d, _)| *d == Draw::FidoKeyAgreement)
        .collect();
    assert_eq!(agreements.len(), 3);
    assert_own_exchanges(&key.seen.platforms);
}

/// The creation sends one platform point with its token request. Each assertion sends its own point
/// twice, for the token and for `hmac-secret`.
fn assert_own_exchanges(sent: &[Vec<u8>]) {
    let [create, first_token, first_salt, second_token, second_salt] = sent else {
        panic!("{} platform points", sent.len());
    };
    assert_eq!(first_token, first_salt);
    assert_eq!(second_token, second_salt);
    let distinct = std::collections::BTreeSet::from([create, first_token, second_token]);
    assert_eq!(distinct.len(), 3);
}

#[test]
fn refuses_last_try_without_consent() {
    let id = factor(Platform::Phone);
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    key.retries = 1;
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    assert_eq!(client.create(id, true), Err(KeyError::Cancelled));
    assert!(rng.log().is_empty());
    assert!(key.seen.pin_hashes.is_empty());
}

#[test]
fn builtin_and_tokenless_paths_do_not_request_a_pin() {
    let id = factor(Platform::Phone);
    for uv in [true, false] {
        let spec = InfoSpec::pin_key()
            .option("clientPin", Some(false))
            .option("uv", Some(uv));
        let mut key = FakeKey::new(spec, None);
        let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
        let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
        let params = client.create(id, uv).unwrap();
        assert_eq!(params.uv, if uv { FidoUv::BuiltIn } else { FidoUv::Off });
        client.assertion(id, &params).unwrap();
        assert_eq!(prompts.pins, 0);
    }
}

#[test]
fn bad_signature_never_returns_a_factor_output() {
    let id = factor(Platform::Phone);
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    key.faults.bad_signature = true;
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    let params = client.create(id, false).unwrap();
    assert_eq!(params.uv, FidoUv::Off);
    assert!(client.assertion(id, &params).is_err());
    assert_eq!(client.last_error(), Some(FidoError::BadSignature));
    assert_eq!(prompts.pins, 1);
}

#[test]
fn an_answer_without_its_credential_never_returns_a_factor_output() {
    let id = factor(Platform::Phone);
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    key.faults.omit_credential = true;
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    let params = client.create(id, true).unwrap();
    assert!(client.assertion(id, &params).is_err());
    let missing = FidoError::Malformed("credential");
    assert_eq!(client.last_error(), Some(missing));
}

struct LockedUv(FakeKey);

impl Authenticator for LockedUv {
    fn select(&mut self, id: FactorId, params: Option<&SecurityKeyParams>) -> Result<u8, KeyError> {
        self.0.select(id, params)
    }

    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError> {
        let len = self.0.transmit(request, out)?;
        if out[..len] == [crate::ctap::ERR_UV_INVALID] {
            out[0] = crate::ctap::ERR_UV_BLOCKED;
        }
        Ok(len)
    }
}

fn builtin_credential(
    id: FactorId,
    prompts: &mut Prompts,
    rng: &mut ScriptedEntropy,
) -> (LockedUv, SecurityKeyParams) {
    let spec = InfoSpec::pin_key()
        .option("uv", Some(true))
        .option("clientPin", Some(false));
    let mut key = LockedUv(FakeKey::new(spec, Some(PIN)));
    let mut client = KeyslotClient::new(&mut key, prompts, rng);
    let params = client.create(id, true).unwrap();
    assert_eq!(params.uv, FidoUv::BuiltIn);
    key.0.builtin_uv = false;
    (key, params)
}

#[test]
fn uv_lockout_starts_a_fresh_pin_exchange() {
    let id = factor(Platform::Phone);
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let (mut key, params) = builtin_credential(id, &mut prompts, &mut rng);
    // The key gained a PIN after enrollment.
    key.0.info = InfoSpec::pin_key().option("uv", Some(true));
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    client.assertion(id, &params).unwrap();
    assert_eq!(prompts.pins, 1);
    let agreements = rng
        .log()
        .iter()
        .filter(|(d, _)| *d == Draw::FidoKeyAgreement)
        .count();
    assert_eq!(agreements, 3);
}

#[test]
fn uv_lockout_without_pin_and_failed_uv_with_pin_end_the_exchange() {
    let id = factor(Platform::Phone);
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let (mut key, params) = builtin_credential(id, &mut prompts, &mut rng);
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    assert!(client.assertion(id, &params).is_err());
    assert_eq!(
        client.last_error(),
        Some(FidoError::Status(Status::UvBlocked))
    );
    key.0.info = InfoSpec::pin_key().option("uv", Some(true));
    let mut client = KeyslotClient::new(&mut key.0, &mut prompts, &mut rng);
    assert!(client.assertion(id, &params).is_err());
    assert_eq!(client.last_error(), Some(FidoError::FailedUv { tries: 3 }));
    assert_eq!(prompts.pins, 0);
}

mod pin_wipe;
mod prompts;
mod relying_party;
mod store;
mod tries;
