//! The client reads the retry counter before each prompt, and checks the key again after it.

use super::*;

/// A user who puts another key in place while a prompt waits.
struct Swapped {
    keys: [FakeKey; 2],
    selects: usize,
}

impl Swapped {
    fn new(first: FakeKey) -> Self {
        let no_pin = InfoSpec::pin_key().option("clientPin", Some(false));
        Self {
            keys: [first, FakeKey::new(no_pin, None)],
            selects: 0,
        }
    }
}

impl Authenticator for Swapped {
    fn select(&mut self, _: FactorId, _: Option<&SecurityKeyParams>) -> Result<u8, KeyError> {
        self.selects += 1;
        Ok(TRANSPORT_USB)
    }

    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError> {
        self.keys[usize::from(self.selects > 1)].transmit(request, out)
    }
}

fn pin_key() -> FakeKey {
    FakeKey::new(InfoSpec::pin_key(), Some(PIN))
}

/// Enrolls the fake key's one credential with the UV state that a test wants.
fn enrolled(id: FactorId, uv: FidoUv) -> SecurityKeyParams {
    let (mut key, mut prompts, mut rng) = (pin_key(), Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    let params = client.create(id, true).unwrap();
    SecurityKeyParams { uv, ..params }
}

#[test]
fn a_blocked_pin_never_prompts() {
    let id = factor(Platform::Phone);
    let builtin = enrolled(id, FidoUv::BuiltIn);
    for (retries, power_cycle, want) in [
        (0, None, Status::PinBlocked),
        (3, Some(true), Status::PinAuthBlocked),
    ] {
        let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
        let mut key = LockedUv(pin_key());
        (key.0.retries, key.0.power_cycle) = (retries, power_cycle);
        let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
        client.create(id, true).unwrap_err();
        assert_eq!(client.last_error(), Some(FidoError::Status(want)));
        client.assertion(id, &builtin).unwrap_err();
        assert_eq!(client.last_error(), Some(FidoError::Status(want)));
        // The key still lists built-in UV, but its lockout leaves only the PIN.
        key.0.info = InfoSpec::pin_key().option("uv", Some(true));
        key.0.builtin_uv = false;
        let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
        client.assertion(id, &builtin).unwrap_err();
        assert_eq!(client.last_error(), Some(FidoError::Status(want)));
        assert_eq!((prompts.pins, prompts.confirms), (0, 0));
    }
}

#[test]
fn a_key_swapped_during_the_pin_prompt_never_gets_the_pin() {
    let id = factor(Platform::Phone);
    let builtin = enrolled(id, FidoUv::BuiltIn);
    for enroll in [true, false] {
        let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
        let mut device = Swapped::new(pin_key());
        let mut client = KeyslotClient::new(&mut device, &mut prompts, &mut rng);
        let result = match enroll {
            true => client.create(id, true).map(|_| ()),
            false => client.assertion(id, &builtin).map(|_| ()),
        };
        assert_eq!(result, Err(KeyError::Unavailable));
        assert_eq!(client.last_error(), Some(FidoError::NoUvPath));
        assert_eq!((prompts.pins, device.selects), (1, 2));
        assert!(rng.log().is_empty());
    }
}

#[test]
fn a_key_swapped_during_the_last_try_prompt_never_gets_the_pin() {
    let id = factor(Platform::Phone);
    let entry = enrolled(id, FidoUv::Pin);
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    prompts.confirmed = true;
    let mut device = Swapped::new(pin_key());
    device.keys[0].retries = 1;
    let mut client = KeyslotClient::new(&mut device, &mut prompts, &mut rng);
    client.assertion(id, &entry).unwrap_err();
    assert_eq!(client.last_error(), Some(FidoError::NoUvPath));
    assert_eq!((prompts.confirms, device.selects), (1, 2));
    assert!(rng.log().is_empty());
}

#[test]
fn one_consent_allows_the_last_try() {
    let id = factor(Platform::Phone);
    let (mut key, mut prompts, mut rng) = (pin_key(), Prompts::default(), ScriptedEntropy::new());
    key.retries = 1;
    prompts.confirmed = true;
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    client.create(id, true).unwrap();
    assert_eq!((prompts.pins, prompts.confirms), (1, 1));
    assert_eq!(key.retries, 8);
}
