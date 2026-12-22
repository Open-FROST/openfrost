use crate::{fixtures::*, message::*, wire::Wire};
use ofw_codec::hex;
use ofw_json::Value;

fn check<T: Wire + PartialEq>(case: &Value, expected: T) {
    let raw = hex::decode(string(case, "hex")).unwrap();
    let (actual, used) = T::decode(&raw).unwrap();
    let name = string(case, "name");
    assert_eq!(used, raw.len(), "{name}");
    assert!(actual == expected, "{name}");
    assert_eq!(expected.encode().unwrap(), raw, "{name}");
    if let Some(content) = case.get("content") {
        assert_eq!(expected.content().unwrap(), text(content), "{name}");
        assert!(
            T::from_content(text(content)).unwrap() == expected,
            "{name}"
        );
    }
    for end in 0..raw.len() {
        assert!(T::decode(&raw[..end]).is_err(), "{name} {end}");
    }
}

fn array<const N: usize>(v: &Value) -> [u8; N] {
    hex::decode(text(v)).unwrap().try_into().unwrap()
}

fn list<T>(v: &Value, name: &str, f: impl Fn(&Value) -> T) -> Vec<T> {
    values(field(v, name)).iter().map(f).collect()
}

fn index(v: &Value) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes[28..].copy_from_slice(&(count(v) as u32).to_be_bytes());
    bytes
}

fn purpose(v: &Value) -> KeyPurpose {
    let p = field(v, "purpose");
    match p.get("Bitcoin").map(text) {
        Some("Signet") => KeyPurpose::Bitcoin(Network::Signet),
        Some("Bitcoin") => KeyPurpose::Bitcoin(Network::Bitcoin),
        None if text(p) == "Nostr" => KeyPurpose::Nostr,
        None if text(p) == "Test" => KeyPurpose::Test,
        _ => unreachable!(),
    }
}

fn participant(v: &Value) -> ParticipantShares {
    ParticipantShares {
        pubkey: bytes(v, "pubkey"),
        share_indices: list(v, "share_indices", index),
    }
}

fn creation(case: &Value, v: &Value) {
    let key_name = string(v, "key_name").into();
    let purpose = purpose(v);
    match string(case, "type") {
        "LobbyChannelMetadata" => check(case, LobbyChannelMetadata { key_name, purpose }),
        "RecoveryChannelMetadata" => check(
            case,
            RecoveryChannelMetadata {
                key_name,
                purpose,
                threshold_hint: match field(v, "threshold_hint") {
                    Value::Null => None,
                    n => Some(count(n) as u16),
                },
            },
        ),
        "ChannelInitData" => check(
            case,
            ChannelInitData {
                key_name,
                purpose,
                root_shared_key: RootPolynomial::new(&list(v, "root_shared_key", array)),
                participants: list(v, "participants", participant),
            },
        ),
        _ => unreachable!(),
    }
}

fn device_kind(kind: &str) -> DeviceKind {
    match kind {
        "Frostsnap" => DeviceKind::Frostsnap,
        "AppKey" => DeviceKind::AppKey,
        _ => unreachable!(),
    }
}

fn device(v: &Value) -> DeviceRegistration {
    DeviceRegistration {
        device_id: bytes(v, "device_id"),
        name: string(v, "name").into(),
        kind: device_kind(string(v, "kind")),
    }
}

fn invite(v: &Value) -> SubchannelInvite {
    SubchannelInvite {
        recipient: bytes(v, "recipient"),
        ciphertext: hex::decode(string(v, "ciphertext")).unwrap(),
    }
}

fn lobby(v: &Value) -> KeygenLobbyMessage {
    use KeygenLobbyMessage::*;
    if let Some(value) = v.get("Register") {
        return Register {
            devices: list(value, "devices", device),
            signers: vec![],
        };
    }
    if let Some(value) = v.get("StartKeygen") {
        return StartKeygen {
            invites: list(value, "invites", invite),
            threshold: count(field(value, "threshold")) as u16,
        };
    }
    match text(v) {
        "Presence" => Presence,
        "Leave" => Leave,
        "CancelLobby" => CancelLobby,
        "AckKeygen" => AckKeygen,
        _ => unreachable!(),
    }
}

fn protocol(v: &Value) -> KeygenProtocolMessage {
    use RemoteKeygenPayload::*;
    let p = field(v, "payload");
    let payload = if let Some(x) = p.get("Input") {
        Input {
            com: list(x, "com", array),
            pop: bytes(x, "pop"),
            encrypted_shares: list(x, "encrypted_shares", array),
            encryption_nonce: bytes(x, "encryption_nonce"),
        }
    } else if let Some(x) = p.get("Certification") {
        Certification {
            gamma: bytes(x, "gamma"),
            challenge: bytes(x, "challenge"),
            response: bytes(x, "response"),
        }
    } else {
        Ack {
            session_hash: bytes(p, "Ack"),
        }
    };
    KeygenProtocolMessage {
        from: bytes(v, "from"),
        payload,
    }
}

fn share(v: &Value) -> SharePost {
    let image = field(v, "share_image");
    SharePost {
        device_id: bytes(v, "device_id"),
        device_name: string(v, "device_name").into(),
        device_kind: device_kind(string(v, "device_kind")),
        share_image: ShareImage {
            index: index(field(image, "index")),
            image: SharePoint::from_bytes(&bytes(image, "image")).unwrap(),
        },
        needs_consolidation: *field(v, "needs_consolidation") == Value::Bool(true),
    }
}

fn recovery(v: &Value) -> RecoveryLobbyMessage {
    use RecoveryLobbyMessage::*;
    if let Some(x) = v.get("Share") {
        return Share {
            post: share(x),
            signer: None,
        };
    }
    if let Some(x) = v.get("Finish") {
        return Finish {
            share_refs: list(x, "share_refs", array),
        };
    }
    match text(v) {
        "Presence" => Presence,
        "Leave" => Leave,
        "CancelLobby" => CancelLobby,
        _ => unreachable!(),
    }
}

fn binonces(v: &Value) -> ParticipantBinonces {
    ParticipantBinonces {
        share_index: index(field(v, "share_index")),
        binonces: list(v, "binonces", array),
    }
}

fn signing(v: &Value) -> SigningMessage {
    use SigningMessage::*;
    if let Some(x) = v.get("Request") {
        let task = field(field(x, "sign_task"), "Test");
        return Request {
            sign_task: WireSignTask::Test {
                message: string(task, "message").into(),
            },
            message: string(x, "message").into(),
            randomness: Randomness::from_bytes(&bytes(x, "randomness")),
        };
    }
    if let Some(x) = v.get("Offer") {
        return Offer {
            binonces: list(x, "binonces", binonces),
        };
    }
    if let Some(x) = v.get("Partial") {
        let shares = field(x, "signature_shares");
        return Partial {
            offer_subset: list(x, "offer_subset", array),
            signature_shares: ParticipantSignatureShares {
                share_index: index(field(shares, "share_index")),
                signature_shares: list(shares, "signature_shares", array),
            },
        };
    }
    assert_eq!(text(v), "Cancel");
    Cancel
}

fn vector(case: &Value) {
    let v = field(case, "value");
    match string(case, "type") {
        "PublicKey" | "EventId" | "WireEventId" => check(case, array::<32>(v)),
        "ParticipantShares" => check(case, participant(v)),
        "DeviceKind" => check(case, device_kind(text(v))),
        "DeviceRegistration" => check(case, device(v)),
        "SubchannelInvite" => check(case, invite(v)),
        "KeygenLobbyMessage" => check(case, lobby(v)),
        "KeygenProtocolMessage" => check(case, protocol(v)),
        "SigningMessage" => check(case, signing(v)),
        "RecoveryLobbyMessage" => check(case, recovery(v)),
        "SharePost" => check(case, share(v)),
        "ReceiveAddressPayload" => check(
            case,
            ReceiveAddressPayload {
                derivation_index: count(field(v, "derivation_index")) as u32,
                memo: string(v, "memo").into(),
            },
        ),
        _ => creation(case, v),
    }
}

pub fn cases() -> Value {
    json(include_bytes!(
        "../../../../doc/protocol/vectors/messages.json"
    ))
}

pub fn raw(name: &str) -> Vec<u8> {
    let data = cases();
    let case = values(field(&data, "vectors"))
        .iter()
        .find(|v| string(v, "name") == name)
        .unwrap();
    hex::decode(string(case, "hex")).unwrap()
}

#[test]
fn every_message_in_both_directions() {
    let data = cases();
    let cases = values(field(&data, "vectors"));
    assert_eq!(cases.len(), 33);
    for case in cases {
        vector(case);
    }
}
