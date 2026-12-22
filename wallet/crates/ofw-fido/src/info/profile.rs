//! The versions, extensions and PIN protocols required by design 24.

use crate::cbor::{Map, Value};
use crate::ctap;
use crate::error::FidoError;
use crate::proto::PROTOCOL_TWO;

const VERSION_FIDO_2_1: &str = "FIDO_2_1";
const EXT_HMAC_SECRET: &str = "hmac-secret";
const EXT_CRED_PROTECT: &str = "credProtect";

const KEY_VERSIONS: i64 = 0x01;
const KEY_EXTENSIONS: i64 = 0x02;
const KEY_PROTOCOLS: i64 = 0x06;

fn texts<'a>(value: &Value<'a>, name: &'static str) -> Result<Vec<&'a str>, FidoError> {
    ctap::array(value, name)?
        .iter()
        .map(|item| item.as_text().ok_or(FidoError::Malformed(name)))
        .collect()
}

pub(super) fn check(map: Map<'_, '_>) -> Result<(), FidoError> {
    if !texts(ctap::field(map, KEY_VERSIONS, "versions")?, "versions")?.contains(&VERSION_FIDO_2_1)
    {
        return Err(FidoError::NotFido21);
    }
    check_protocols(map)?;
    check_extensions(map)
}

fn check_protocols(map: Map<'_, '_>) -> Result<(), FidoError> {
    let Some(value) = map.int(KEY_PROTOCOLS) else {
        return Err(FidoError::NoProtocolTwo);
    };
    let protocols = ctap::array(value, "pinUvAuthProtocols")?
        .iter()
        .map(|item| ctap::uint(item, "pinUvAuthProtocols"))
        .collect::<Result<Vec<_>, _>>()?;
    if !protocols.contains(&PROTOCOL_TWO) {
        return Err(FidoError::NoProtocolTwo);
    }
    Ok(())
}

fn check_extensions(map: Map<'_, '_>) -> Result<(), FidoError> {
    let listed = match map.int(KEY_EXTENSIONS) {
        None => Vec::new(),
        Some(value) => texts(value, "extensions")?,
    };
    if !listed.contains(&EXT_HMAC_SECRET) {
        return Err(FidoError::NoHmacSecret);
    }
    if !listed.contains(&EXT_CRED_PROTECT) {
        return Err(FidoError::NoCredProtect);
    }
    Ok(())
}
