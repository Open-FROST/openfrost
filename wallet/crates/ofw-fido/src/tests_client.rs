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
    confirmed: bool,
}

impl PinPrompt for Prompts {
    fn pin(&mut self) -> Result<FidoPin, KeyError> {
        self.pins += 1;
        Ok(FidoPin::from_bytes(PIN).unwrap())
    }
    fn confirm_last_try(&mut self) -> bool {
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
    assert!(agreements.windows(2).all(|pair| pair[0] != pair[1]));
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

mod store;
