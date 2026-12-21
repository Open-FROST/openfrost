//! This fuzz target feeds arbitrary bytes to every answer parser of `ofw-fido`: `getInfo`,
//! `getPINRetries`, `getKeyAgreement`, the token answer, the assertion and the new credential.
//! The first byte chooses the parser. Each runs after fixed, valid answers to the commands before
//! it, so the fuzz bytes reach the CBOR decoder, COSE keys and authenticator data. It checks that
//! no parser panics, and that an accepted `getInfo` keeps design 24's profile.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_fido::{
    Creation, Draw, Entropy, Exchange, FidoPin, Info, Permission, PinRetries, RpId, Salt1, UvPath,
};
use ofw_keyslot::{EntropyError, FidoUv, Salt, SecurityKeyParams, SlotId, StoreId};

/// A `getInfo` answer from a key with a PIN set: `FIDO_2_1`, `credProtect`, `hmac-secret`,
/// options `rk`, `clientPin` and `pinUvAuthToken`, and PIN protocol 2.
const PIN_KEY_INFO: &str = concat!(
    "00a5",
    "0181684649444f5f325f31",
    "02826b6372656450726f746563746b686d61632d736563726574",
    "035000000000000000000000000000000000",
    "04a362726bf569636c69656e7450696ef5",
    "6e70696e557641757468546f6b656ef5",
    "068102",
);

/// The same key with no PIN set, so creation runs without a token.
const BARE_KEY_INFO: &str = concat!(
    "00a5",
    "0181684649444f5f325f31",
    "02826b6372656450726f746563746b686d61632d736563726574",
    "035000000000000000000000000000000000",
    "04a169636c69656e7450696ef4",
    "068102",
);

/// P-256's generator, as x and y.
const GX: &str = "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296";
const GY: &str = "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";

/// Hands out a fixed odd pattern, which is always a valid P-256 scalar.
struct Counter(u8);

impl Entropy for Counter {
    fn fill(&mut self, _draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        for byte in out {
            self.0 = self.0.wrapping_add(2);
            *byte = self.0 | 1;
        }
        Ok(())
    }
}

fn hex(text: &str) -> Vec<u8> {
    ofw_codec::hex::decode(text).expect("fixed hex")
}

fn info(text: &str) -> Info {
    Info::parse(&hex(text)).expect("a fixed getInfo answer parses")
}

/// A `getKeyAgreement` answer that carries P-256's generator.
fn key_agreement() -> Vec<u8> {
    hex(&format!("00a101a501020338182001215820{GX}225820{GY}"))
}

fn exchange(rng: &mut Counter) -> Exchange {
    Exchange::begin(&info(PIN_KEY_INFO), &key_agreement(), rng).expect("a fixed key agreement")
}

fn entry() -> SecurityKeyParams {
    let credential_pk = hex(&format!("04{GX}{GY}")).try_into().expect("65 bytes");
    SecurityKeyParams {
        uv: FidoUv::Off,
        transports: 1,
        aaguid: [0; 16],
        credential_pk,
        credential_id: vec![7; 32],
    }
}

fn check_info(body: &[u8]) {
    let Ok(info) = Info::parse(body) else {
        return;
    };
    assert_eq!(body.first(), Some(&0));
    assert!(body.len() <= ofw_fido::MAX_RESPONSE_LEN);
    let pin = info.pin_path_usable();
    let builtin = info.builtin_path_usable();
    assert_eq!(info.offers_uv_on(), pin || builtin);
    assert_eq!(info.offers_uv_off(), !info.always_uv());
    assert!(!info.force_pin_change() || !pin);
    if pin {
        assert_eq!(info.creation_path(), Ok(Some(UvPath::Pin)));
    } else if builtin {
        assert_eq!(info.creation_path(), Ok(Some(UvPath::BuiltIn)));
    } else if info.always_uv() {
        assert!(info.creation_path().is_err());
    } else {
        assert!(info.creation_path().ok().flatten().is_none());
    }
}

fn token_answer(body: &[u8], rng: &mut Counter) {
    let pin = FidoPin::from_bytes(b"1234").expect("a valid PIN");
    let (exchange, _) = exchange(rng)
        .pin_token_request(&pin, Permission::GetAssertion, RpId::Signer, rng)
        .expect("a fixed token request");
    let _ = exchange.accept_token(body);
}

fn assertion_answer(body: &[u8], rng: &mut Counter) {
    let salt1 = Salt1::derive(
        StoreId::new([1; 16]),
        SlotId::new([2; 16]),
        Salt::new([3; 32]),
    );
    let (_, pending) = exchange(rng)
        .assertion(&entry(), RpId::Signer, &salt1, rng)
        .expect("a fixed assertion request");
    let _ = pending.finish(body);
}

fn credential_answer(body: &[u8], rng: &mut Counter) {
    let bare = info(BARE_KEY_INFO);
    let (_, pending) = Creation::tokenless(&bare, RpId::Wallet, SlotId::new([4; 16]), rng)
        .expect("a fixed credential request");
    let _ = pending.finish(body, 3);
}

const PARSERS: u8 = 6;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, body)) = data.split_first() else {
        return;
    };
    let mut rng = Counter(mode);
    match mode % PARSERS {
        0 => check_info(body),
        1 => {
            let _ = PinRetries::parse(body);
        }
        2 => {
            let _ = Exchange::begin(&info(PIN_KEY_INFO), body, &mut rng);
        }
        3 => token_answer(body, &mut rng),
        4 => assertion_answer(body, &mut rng),
        _ => credential_answer(body, &mut rng),
    }
});
