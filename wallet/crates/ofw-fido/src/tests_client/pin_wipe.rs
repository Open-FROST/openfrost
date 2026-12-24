//! The PIN is gone from memory once the key has answered the token request.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_secret::DropHook;

use super::*;
use crate::ctap::CMD_CLIENT_PIN;

/// The drop hook of every PIN that the user typed.
type Typed = Rc<RefCell<Vec<DropHook>>>;

struct Recorded(Typed);

impl PinPrompt for Recorded {
    fn pin(&mut self) -> Result<FidoPin, KeyError> {
        let mut pin = FidoPin::from_bytes(PIN).unwrap();
        self.0.borrow_mut().push(pin.record_on_drop());
        Ok(pin)
    }

    fn confirm_last_try(&mut self) -> bool {
        true
    }
}

/// Checks on every request after a token request that each typed PIN is wiped.
struct Watch<D> {
    device: D,
    typed: Typed,
    token_asked: bool,
    checks: usize,
}

impl<D> Watch<D> {
    fn new(device: D, typed: &Typed) -> Self {
        Self {
            device,
            typed: typed.clone(),
            token_asked: false,
            checks: 0,
        }
    }
}

fn assert_wiped(typed: &Typed) {
    for hook in typed.borrow().iter() {
        let snapshot = hook.lock().unwrap();
        let snapshot = snapshot.as_ref().expect("the PIN dropped");
        assert!(snapshot.bytes.iter().all(|byte| *byte == 0));
    }
}

impl<D: Authenticator> Authenticator for Watch<D> {
    fn select(&mut self, id: FactorId, entry: Option<&SecurityKeyParams>) -> Result<u8, KeyError> {
        self.device.select(id, entry)
    }

    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError> {
        if std::mem::take(&mut self.token_asked) {
            assert_wiped(&self.typed);
            self.checks += 1;
        }
        let params = crate::cbor::decode(&request.as_bytes()[1..]);
        let subcommand = params
            .ok()
            .and_then(|value| value.as_map()?.int(2)?.as_uint());
        self.token_asked = request.command() == CMD_CLIENT_PIN && subcommand == Some(0x09);
        self.device.transmit(request, out)
    }
}

fn run(key: FakeKey, uv: FidoUv) -> (Result<(), KeyError>, usize) {
    let id = factor(Platform::Phone);
    let typed = Typed::default();
    let (mut prompts, mut rng) = (Recorded(typed.clone()), ScriptedEntropy::new());
    let mut device = Watch::new(LockedUv(key), &typed);
    let mut client = KeyslotClient::new(&mut device, &mut prompts, &mut rng);
    let result = client.create(id, true).and_then(|params| {
        let entry = SecurityKeyParams { uv, ..params };
        client.assertion(id, &entry).map(|_| ())
    });
    assert_wiped(&typed);
    (result, device.checks)
}

#[test]
fn each_path_wipes_the_pin_before_its_next_request() {
    let key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    assert_eq!(run(key, FidoUv::Pin), (Ok(()), 2));
    let mut locked = FakeKey::new(InfoSpec::pin_key().option("uv", Some(true)), Some(PIN));
    locked.builtin_uv = false;
    assert_eq!(run(locked, FidoUv::BuiltIn), (Ok(()), 2));
}

#[test]
fn a_refused_pin_is_wiped_before_the_counter_is_read() {
    let key = FakeKey::new(InfoSpec::pin_key(), Some(b"another-pin"));
    assert_eq!(run(key, FidoUv::Pin), (Err(KeyError::Unavailable), 1));
}
