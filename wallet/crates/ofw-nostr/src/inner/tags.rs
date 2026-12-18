use super::{Body, Error, Id, Inner, KeygenLobbyMessage, Result, SigningMessage};
use crate::event::{lower_hex, Tags};
use ofw_codec::hex;
use std::ops::RangeInclusive;

const MAX_REGISTER_REFS: usize = 64;

fn required(body: &Body) -> RangeInclusive<usize> {
    match body {
        Body::Chat(_) => 0..=1,
        Body::Keygen(KeygenLobbyMessage::StartKeygen { .. }) => 1..=MAX_REGISTER_REFS,
        Body::Signing(SigningMessage::Request { .. }) => 0..=0,
        Body::Keygen(KeygenLobbyMessage::AckKeygen) | Body::Protocol(_) | Body::Signing(_) => 1..=1,
        _ => 0..=0,
    }
}

pub(super) fn read(body: &Body, tags: &Tags) -> Result<Vec<Id>> {
    let range = required(body);
    let mut refs = Vec::new();
    let mut tags = tags
        .iter()
        .filter(|t| t.first().is_some_and(|s| s == "e"))
        .map(|t| lower_hex(t.get(1).ok_or(Error::Event)?));
    match *range.end() {
        0 => (),
        1 => refs.extend(tags.next().and_then(Result::ok)),
        _ => {
            for tag in tags {
                if refs.len() == MAX_REGISTER_REFS {
                    return Err(Error::Limit);
                }
                refs.push(tag?);
            }
        }
    }
    if !range.contains(&refs.len()) {
        return Err(Error::Event);
    }
    Ok(refs)
}

pub(super) fn write(inner: &Inner) -> Result<Tags> {
    if !required(&inner.body).contains(&inner.references.len()) {
        return Err(Error::Event);
    }
    Ok(inner
        .references
        .iter()
        .map(|id| vec!["e".into(), hex::encode(id)])
        .collect())
}
