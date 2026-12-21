//! COSE_Key for P-256: the key-agreement keys of PIN protocol 2 and the ES256 credential key.

use p256::ecdsa::VerifyingKey;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::PublicKey;

use crate::cbor::{Encoder, Value};
use crate::error::FidoError;

/// Bytes of one P-256 coordinate.
pub(crate) const COORD_LEN: usize = 32;

/// Bytes of an uncompressed SEC1 P-256 point, starting with 0x04.
pub(crate) const POINT_LEN: usize = 65;

const SEC1_UNCOMPRESSED: u8 = 0x04;

const LABEL_KTY: i64 = 1;
const LABEL_ALG: i64 = 3;
const LABEL_CRV: i64 = -1;
const LABEL_X: i64 = -2;
const LABEL_Y: i64 = -3;
const KTY_EC2: i64 = 2;
const CRV_P256: i64 = 1;

/// `ECDH-ES+HKDF-256`, the label CTAP 2.1 gives every key-agreement key, though the protocol uses
/// its own KDF.
pub(crate) const ALG_KEY_AGREEMENT: i64 = -25;

/// `ES256`, ECDSA with SHA-256 on P-256.
pub(crate) const ALG_ES256: i64 = -7;

/// Reads a COSE_Key that must be EC2 on P-256 with algorithm `alg` and 32-byte coordinates.
///
/// `p256` checks that the point lies on the curve. An uncompressed point can't spell the identity.
pub(crate) fn parse_p256(value: &Value<'_>, alg: i64) -> Option<PublicKey> {
    let map = value.as_map()?;
    let label = |key| map.int(key).and_then(Value::as_int);
    if label(LABEL_KTY)? != KTY_EC2 || label(LABEL_ALG)? != alg || label(LABEL_CRV)? != CRV_P256 {
        return None;
    }
    let x = map.int(LABEL_X)?.as_bytes()?;
    let y = map.int(LABEL_Y)?.as_bytes()?;
    if x.len() != COORD_LEN || y.len() != COORD_LEN {
        return None;
    }
    let mut point = [0u8; POINT_LEN];
    point[0] = SEC1_UNCOMPRESSED;
    point[1..1 + COORD_LEN].copy_from_slice(x);
    point[1 + COORD_LEN..].copy_from_slice(y);
    PublicKey::from_sec1_bytes(&point).ok()
}

/// Reads a stored credential key, an uncompressed P-256 point.
pub(crate) fn credential_key(sec1: &[u8; POINT_LEN]) -> Result<VerifyingKey, FidoError> {
    VerifyingKey::from_sec1_bytes(sec1).map_err(|_| FidoError::BadCredentialKey)
}

/// Returns a public key's uncompressed SEC1 bytes.
pub(crate) fn sec1(key: &PublicKey) -> [u8; POINT_LEN] {
    let encoded = key.to_encoded_point(false);
    encoded
        .as_bytes()
        .try_into()
        .expect("an uncompressed P-256 point has 65 bytes")
}

/// Writes an uncompressed SEC1 point as a COSE_Key with algorithm `alg`, keys in canonical order.
pub(crate) fn encode(enc: &mut Encoder, point: &[u8; POINT_LEN], alg: i64) {
    enc.map(5);
    enc.int(LABEL_KTY).int(KTY_EC2);
    enc.int(LABEL_ALG).int(alg);
    enc.int(LABEL_CRV).int(CRV_P256);
    enc.int(LABEL_X).bytes(&point[1..1 + COORD_LEN]);
    enc.int(LABEL_Y).bytes(&point[1 + COORD_LEN..]);
}
