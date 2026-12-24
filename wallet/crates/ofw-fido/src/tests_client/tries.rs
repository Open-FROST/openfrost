//! A refused PIN or fingerprint reports the tries left, and costs the user one try only.

use super::*;

const WRONG: Status = Status::PinInvalid;

/// Loses the tag right after the key refused the PIN.
struct Lifted(FakeKey);

impl Authenticator for Lifted {
    fn select(&mut self, id: FactorId, entry: Option<&SecurityKeyParams>) -> Result<u8, KeyError> {
        self.0.select(id, entry)
    }

    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError> {
        if !self.0.seen.pin_hashes.is_empty() {
            return Err(KeyError::Unavailable);
        }
        self.0.transmit(request, out)
    }
}

fn key_with_another_pin(retries: u64) -> FakeKey {
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(b"another-pin"));
    key.retries = retries;
    key
}

fn left(retries: u64) -> Option<FidoError> {
    Some(FidoError::WrongPin(PinRetries {
        retries,
        power_cycle: None,
    }))
}

#[test]
fn a_wrong_pin_reports_the_tries_left_and_is_sent_once() {
    let id = factor(Platform::Phone);
    let mut key = key_with_another_pin(2);
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    assert_eq!(client.create(id, true), Err(KeyError::Unavailable));
    assert_eq!(client.last_error(), left(1));
    // One try is left now, so the next operation asks first.
    assert_eq!(client.create(id, true), Err(KeyError::Cancelled));
    assert_eq!((key.seen.pin_hashes.len(), key.retries), (1, 1));
    assert_eq!((prompts.pins, prompts.confirms), (1, 1));
}

#[test]
fn a_wrong_pin_keeps_the_keys_status_when_the_counter_is_out_of_reach() {
    let id = factor(Platform::Phone);
    let mut key = Lifted(key_with_another_pin(2));
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    client.create(id, true).unwrap_err();
    assert_eq!(client.last_error(), Some(FidoError::Status(WRONG)));
}

#[test]
fn a_failed_builtin_verification_reports_the_tries_left() {
    let id = factor(Platform::Phone);
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let (LockedUv(mut key), params) = builtin_credential(id, &mut prompts, &mut rng);
    key.uv_retries = 2;
    let mut client = KeyslotClient::new(&mut key, &mut prompts, &mut rng);
    client.assertion(id, &params).unwrap_err();
    let failed = FidoError::FailedUv { tries: 1 };
    assert_eq!(client.last_error(), Some(failed));
    assert_eq!((key.uv_retries, prompts.pins), (1, 0));
}
