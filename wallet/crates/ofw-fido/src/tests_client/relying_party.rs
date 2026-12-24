//! Each platform's requests carry its exact RP id, and the client checks the hash of that id.

use super::*;
use crate::cbor::{decode, Map, Value};
use crate::ctap::{CMD_CLIENT_PIN, CMD_GET_ASSERTION, CMD_MAKE_CREDENTIAL};

// `printf 'openfrost:signer' | shasum -a 256`, and the same for `openfrost:wallet`.
const SIGNER_HASH: &str = "6d971bee0a09a415034695a46e5123ec73569c48156d25e38cdce53d1d405af6";
const WALLET_HASH: &str = "be95dc511ff2e7bb88d96bc0884cff120bb39572c7f6aa1256379740145bbacc";

/// Records every request that names an RP id, with that id.
struct Recorder {
    key: FakeKey,
    named: Vec<(u8, String)>,
}

fn rp_id(command: u8, map: Map<'_, '_>) -> Option<String> {
    let id = match command {
        CMD_CLIENT_PIN => map.int(0x0a)?,
        CMD_MAKE_CREDENTIAL => map.int(2)?.as_map()?.text("id")?,
        CMD_GET_ASSERTION => map.int(1)?,
        _ => return None,
    };
    id.as_text().map(str::to_string)
}

impl Authenticator for Recorder {
    fn select(&mut self, id: FactorId, entry: Option<&SecurityKeyParams>) -> Result<u8, KeyError> {
        self.key.select(id, entry)
    }

    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError> {
        let (command, params) = (request.command(), &request.as_bytes()[1..]);
        let body = decode(params).ok();
        let map = body.as_ref().and_then(Value::as_map);
        let id = map.and_then(|map| rp_id(command, map));
        self.named.extend(id.map(|id| (command, id)));
        self.key.transmit(request, out)
    }
}

/// Enrolls and unlocks on `platform`, with a key that answers for the RP id hash `hash`.
fn round_trip(platform: Platform, hash: &str) -> (Recorder, Option<FidoError>) {
    let id = factor(platform);
    let mut key = FakeKey::new(InfoSpec::pin_key(), Some(PIN));
    key.faults.rp_hash = Some(hex(hash).try_into().unwrap());
    let named = Vec::new();
    let mut device = Recorder { key, named };
    let (mut prompts, mut rng) = (Prompts::default(), ScriptedEntropy::new());
    let mut client = KeyslotClient::new(&mut device, &mut prompts, &mut rng);
    let result = client.create(id, true);
    let _ = result.and_then(|params| client.assertion(id, &params));
    let error = client.last_error();
    (device, error)
}

fn check(platform: Platform, rp: &str, hash: &str, other_hash: &str) {
    let (device, error) = round_trip(platform, hash);
    assert_eq!(error, None);
    let commands = [
        CMD_CLIENT_PIN,
        CMD_MAKE_CREDENTIAL,
        CMD_CLIENT_PIN,
        CMD_GET_ASSERTION,
    ];
    assert_eq!(device.named, commands.map(|command| (command, rp.into())));
    let (_, error) = round_trip(platform, other_hash);
    assert_eq!(error, Some(FidoError::RpIdMismatch));
}

#[test]
fn the_phone_and_the_wallet_each_use_their_relying_party() {
    check(
        Platform::Phone,
        "openfrost:signer",
        SIGNER_HASH,
        WALLET_HASH,
    );
    check(
        Platform::Desktop,
        "openfrost:wallet",
        WALLET_HASH,
        SIGNER_HASH,
    );
}

#[cfg(feature = "mac-signer")]
#[test]
fn the_mac_signer_uses_the_signer_relying_party() {
    check(
        Platform::MacSigner,
        "openfrost:signer",
        SIGNER_HASH,
        WALLET_HASH,
    );
}
