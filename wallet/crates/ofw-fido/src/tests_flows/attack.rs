//! Design 24's documented residual: CTAP's key agreement isn't authenticated, so a transport
//! that swaps in its own key agreement learns the PIN's hash and the factor's output.

use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};

use super::{bytes, salt1, Run, PIN, RP};
use crate::cbor::{decode, Encoder, Map, Value};
use crate::testing::{ok, InfoSpec};
use crate::testkey::{crypto, hmac, sha256};
use crate::{FidoError, UvSetting};

/// A relay between Rust and the key that answers Rust with its own key agreement.
struct Relay {
    own: SecretKey,
    key_point: Option<PublicKey>,
    pin_hash: Option<Vec<u8>>,
    salt1: Option<Vec<u8>>,
    output: Option<Vec<u8>>,
}

impl Relay {
    fn new() -> Self {
        Self {
            own: SecretKey::from_slice(&[0x2a; 32]).unwrap(),
            key_point: None,
            pin_hash: None,
            salt1: None,
            output: None,
        }
    }

    fn cose(&self, enc: &mut Encoder) {
        let point = crate::testing::public_key(&self.own).to_encoded_point(false);
        enc.map(5).int(1).int(2).int(3).int(-25).int(-1).int(1);
        enc.int(-2)
            .bytes(point.x().unwrap())
            .int(-3)
            .bytes(point.y().unwrap());
    }

    fn with_rust(&self, cose: &Value<'_>) -> [u8; 64] {
        let map = cose.as_map().unwrap();
        let mut point = vec![0x04];
        point.extend_from_slice(map.int(-2).unwrap().as_bytes().unwrap());
        point.extend_from_slice(map.int(-3).unwrap().as_bytes().unwrap());
        crypto::shared(&self.own, &PublicKey::from_sec1_bytes(&point).unwrap())
    }

    fn with_key(&self) -> [u8; 64] {
        crypto::shared(&self.own, self.key_point.as_ref().unwrap())
    }

    fn relay(&mut self, run: &mut Run, request: &[u8]) -> Vec<u8> {
        let value = (request.len() > 1).then(|| decode(&request[1..]).unwrap());
        let map = value.as_ref().map(|v| v.as_map().unwrap());
        match (request[0], map) {
            (0x06, Some(map)) if map.int(2).and_then(Value::as_uint) == Some(2) => {
                let answer = run.key.handle(request);
                let body = decode(&answer[1..]).unwrap();
                let cose = body.as_map().unwrap().int(1).unwrap().as_map().unwrap();
                let mut point = vec![0x04];
                point.extend_from_slice(cose.int(-2).unwrap().as_bytes().unwrap());
                point.extend_from_slice(cose.int(-3).unwrap().as_bytes().unwrap());
                self.key_point = Some(PublicKey::from_sec1_bytes(&point).unwrap());
                let mut enc = Encoder::bare();
                enc.map(1).int(1);
                self.cose(&mut enc);
                ok(enc.finish())
            }
            (0x06, Some(map)) if map.int(2).and_then(Value::as_uint) == Some(9) => {
                self.token(run, map)
            }
            (0x02, Some(map)) => self.assertion(run, map),
            _ => run.key.handle(request),
        }
    }

    fn token(&mut self, run: &mut Run, map: Map<'_, '_>) -> Vec<u8> {
        let rust = self.with_rust(map.int(3).unwrap());
        let hash = crypto::decrypt(&rust, map.int(6).unwrap().as_bytes().unwrap()).unwrap();
        let key = self.with_key();
        let mut enc = Encoder::command(0x06);
        enc.map(6).int(1).uint(2).int(2).uint(9).int(3);
        self.cose(&mut enc);
        enc.int(6).bytes(&crypto::encrypt(&key, [9; 16], &hash));
        enc.int(9).uint(map.int(9).unwrap().as_uint().unwrap());
        enc.int(10).text(map.int(10).unwrap().as_text().unwrap());
        self.pin_hash = Some(hash);
        let answer = run.key.handle(&enc.finish());
        let body = decode(&answer[1..]).unwrap();
        let sealed = body.as_map().unwrap().int(2).unwrap().as_bytes().unwrap();
        let token = crypto::decrypt(&key, sealed).unwrap();
        let mut out = Encoder::bare();
        out.map(1)
            .int(2)
            .bytes(&crypto::encrypt(&rust, [8; 16], &token));
        ok(out.finish())
    }

    fn assertion(&mut self, run: &mut Run, map: Map<'_, '_>) -> Vec<u8> {
        let extensions = map.int(4).unwrap().as_map().unwrap();
        let input = extensions.text("hmac-secret").unwrap().as_map().unwrap();
        let rust = self.with_rust(input.int(1).unwrap());
        let salt = crypto::decrypt(&rust, input.int(2).unwrap().as_bytes().unwrap()).unwrap();
        let key = self.with_key();
        let salt_enc = crypto::encrypt(&key, [7; 16], &salt);
        self.salt1 = Some(salt);
        let mut enc = Self::assertion_header(map);
        enc.int(4).map(1).text("hmac-secret").map(4).int(1);
        self.cose(&mut enc);
        enc.int(2)
            .bytes(&salt_enc)
            .int(3)
            .bytes(&hmac(&key[..32], &[&salt_enc]))
            .int(4)
            .uint(2);
        enc.int(5).map(1).text("up").bool(true);
        enc.int(6)
            .bytes(map.int(6).unwrap().as_bytes().unwrap())
            .int(7)
            .uint(2);
        let answer = run.key.handle(&enc.finish());
        self.read_output(&answer, &key);
        answer
    }

    fn assertion_header(map: Map<'_, '_>) -> Encoder {
        let mut enc = Encoder::command(0x02);
        enc.map(7)
            .int(1)
            .text(map.int(1).unwrap().as_text().unwrap());
        enc.int(2).bytes(map.int(2).unwrap().as_bytes().unwrap());
        let id = map.int(3).unwrap().as_array().unwrap()[0]
            .as_map()
            .unwrap()
            .text("id")
            .unwrap();
        enc.int(3)
            .array(1)
            .map(2)
            .text("id")
            .bytes(id.as_bytes().unwrap())
            .text("type")
            .text("public-key");
        enc
    }

    fn read_output(&mut self, answer: &[u8], key: &[u8; 64]) {
        let body = decode(&answer[1..]).unwrap();
        let auth = body.as_map().unwrap().int(2).unwrap().as_bytes().unwrap();
        let ext = decode(&auth[37..]).unwrap();
        let sealed = ext
            .as_map()
            .unwrap()
            .text("hmac-secret")
            .unwrap()
            .as_bytes()
            .unwrap();
        self.output = Some(crypto::decrypt(key, sealed).unwrap());
    }
}

#[test]
fn a_relay_that_swaps_the_key_agreement_learns_the_pin_hash_and_the_output() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    let real = run.key.expected_output(&[0x3c; 32], true);

    let mut relay = Relay::new();
    let info = run.info();
    let request = info.key_agreement_request().unwrap();
    let answer = relay.relay(&mut run, request.as_bytes());
    let exchange = crate::Exchange::begin(&info, &answer, &mut run.rng).unwrap();
    let pin = crate::FidoPin::from_bytes(PIN).unwrap();
    let (exchange, request) = exchange
        .pin_token_request(&pin, crate::Permission::GetAssertion, RP, &mut run.rng)
        .unwrap();
    let answer = relay.relay(&mut run, request.as_bytes());
    let exchange = exchange.accept_token(&answer).unwrap();
    let (request, pending) = exchange
        .assertion(&entry, RP, &salt1(), &mut run.rng)
        .unwrap();
    let answer = relay.relay(&mut run, request.as_bytes());
    let rust_output = bytes(pending.finish(&answer).unwrap());

    // The residual: the relay holds the PIN's hash, salt1 and the factor's real output.
    assert_eq!(relay.pin_hash.unwrap(), sha256(PIN)[..16].to_vec());
    assert_eq!(relay.salt1.unwrap(), vec![0x3c; 32]);
    assert_eq!(relay.output.unwrap(), real.to_vec());
    // Rust decrypts the genuine, signed answer under its own shared secret, so it gets bytes that
    // aren't the output, and the slot's wrap won't open.
    assert_ne!(rust_output, real);
}

#[test]
fn a_relay_that_reseals_the_output_breaks_the_signature() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::Off).unwrap();
    let info = run.info();
    let exchange = run.exchange(&info).unwrap();
    let (request, pending) = exchange
        .assertion(&entry, RP, &salt1(), &mut run.rng)
        .unwrap();
    let mut answer = run.send(&request);
    // The encrypted output ends the signed authenticator data, so a resealed output changes what
    // the signature covers.
    let auth = {
        let body = decode(&answer[1..]).unwrap();
        body.as_map()
            .unwrap()
            .int(2)
            .unwrap()
            .as_bytes()
            .unwrap()
            .to_vec()
    };
    let start = answer.windows(auth.len()).position(|w| w == auth).unwrap();
    answer[start + auth.len() - 1] ^= 0x01;
    assert_eq!(
        pending.finish(&answer).unwrap_err(),
        FidoError::BadSignature
    );
}
