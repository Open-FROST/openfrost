use crate::{message::*, vectors::raw, wire::Wire};

const SIGNER: &[u8] = b"\x09OpenFROST\x10Reference Signer";

#[test]
fn keygen_proof_requires_an_x_only_nonce_and_canonical_response() {
    let bytes = raw("KeygenProtocolMessage (Input)");
    let (mut message, _) = KeygenProtocolMessage::decode(&bytes).unwrap();
    let RemoteKeygenPayload::Input { pop, .. } = &message.payload else {
        panic!()
    };
    let start = bytes.windows(pop.len()).position(|w| w == pop).unwrap();
    let width = pop.len() / 2;
    for (offset, invalid) in [(0, [0; 32]), (width, secp256k1::constants::CURVE_ORDER)] {
        let mut bad = bytes.clone();
        bad[start + offset..start + offset + width].copy_from_slice(&invalid);
        assert!(KeygenProtocolMessage::decode(&bad).is_err());
        let RemoteKeygenPayload::Input { pop, .. } = &mut message.payload else {
            panic!()
        };
        pop.copy_from_slice(&bad[start..start + 2 * width]);
        assert!(message.encode().is_err());
    }
    let mut zero = bytes;
    zero[start + width..start + 2 * width].fill(0);
    let (message, _) = KeygenProtocolMessage::decode(&zero).unwrap();
    assert_eq!(message.encode().unwrap(), zero);
}

#[test]
fn extensions_keep_the_original_prefix() {
    let mut register = raw("KeygenLobbyMessage::Register");
    register.extend([2, 1]);
    register.extend(SIGNER);
    register.push(0);
    let (message, n) = KeygenLobbyMessage::decode(&register).unwrap();
    assert_eq!(n, register.len());
    assert_eq!(message.encode().unwrap(), register);
    let KeygenLobbyMessage::Register { signers, .. } = message else {
        panic!()
    };
    assert_eq!(signers[0].as_ref().unwrap().manufacturer, "OpenFROST");
    assert!(signers[1].is_none());
    let mut share = raw("RecoveryLobbyMessage::Share");
    share.extend(SIGNER);
    let (message, n) = RecoveryLobbyMessage::decode(&share).unwrap();
    assert_eq!(n, share.len());
    assert_eq!(message.encode().unwrap(), share);
}

#[test]
fn bad_extensions_cannot_discard_a_base_message() {
    let base = raw("KeygenLobbyMessage::Register");
    for bad in [&[2, 1][..], &[1, 0], &[2, 0, 2], &[255], &[2, 0, 0]] {
        let input = [base.as_slice(), bad].concat();
        let (value, used) = KeygenLobbyMessage::decode(&input).unwrap();
        assert_eq!(used, base.len());
        assert_eq!(value.encode().unwrap(), base);
    }
    let share = raw("RecoveryLobbyMessage::Share");
    for bad in [
        &b"\x01 \x01x"[..],
        b"\x02 y\x01a",
        b"\x02x \x01a",
        b"\x01\x7f\x01a",
        b"\x00\x01a",
    ] {
        let input = [share.as_slice(), bad].concat();
        let (value, used) = RecoveryLobbyMessage::decode(&input).unwrap();
        assert_eq!(used, share.len());
        assert_eq!(value.encode().unwrap(), share);
    }
    let (cancel, used) = SigningMessage::decode(&[3, 1, 2, 3]).unwrap();
    assert_eq!(used, 1);
    assert_eq!(cancel.encode().unwrap(), [3]);
}

#[test]
fn discard_only_the_invalid_label() {
    let base = raw("KeygenLobbyMessage::Register");
    let mut base = base;
    // Both devices may carry the extension in this fixture.
    *base.last_mut().unwrap() = 0;
    let input = [base.as_slice(), &[2, 1], b"\x01a\x01 ", &[1], SIGNER].concat();
    let (value, _) = KeygenLobbyMessage::decode(&input).unwrap();
    let KeygenLobbyMessage::Register { signers, .. } = value else {
        panic!()
    };
    assert!(signers[0].is_none());
    assert_eq!(signers[1].as_ref().unwrap().model, "Reference Signer");
}

#[test]
fn reject_invalid_scalars_points_and_derivation_indices() {
    let mut share = raw("SharePost");
    let start = share.len() - 66;
    share[start..start + 32].fill(0);
    assert!(SharePost::decode(&share).is_err());
    share[start] = 1;
    assert!(SharePost::decode(&share).is_err());
    let mut offer = raw("SigningMessage::Offer");
    offer[2..34].fill(255);
    assert!(SigningMessage::decode(&offer).is_err());
    let mut offer = raw("SigningMessage::Offer");
    offer[35..].fill(0);
    assert!(SigningMessage::decode(&offer).is_err());
    assert!(ReceiveAddressPayload::decode(&[252, 0, 0, 0, 128, 0]).is_err());
    assert!(DeviceKind::decode(&[2]).is_err());
    assert!(KeygenLobbyMessage::decode(&[6]).is_err());
}

#[test]
fn check_unpinned_task_encodings() {
    let tx = TransactionTemplate {
        version: 2,
        lock_time: 0,
        inputs: vec![],
        outputs: vec![Output {
            value: 251,
            owner: SpkOwner::Foreign { script: vec![81] },
        }],
    };
    let task = WireSignTask::BitcoinTransaction { transaction: tx };
    let raw = task.encode().unwrap();
    assert_eq!(raw, [2, 4, 0, 0, 1, 251, 251, 0, 0, 1, 81]);
    assert!(WireSignTask::decode(&raw).unwrap().0 == task);
    let bytes = nostr_bytes(EVENT_ID);
    let (task, n) = WireSignTask::decode(&bytes).unwrap();
    assert_eq!(task.encode().unwrap(), bytes);
    assert_eq!(n, bytes.len());
    let WireSignTask::Nostr { event } = task else {
        panic!()
    };
    assert_eq!(event.created_at, -2);
    assert_eq!(event.tags, [["x"]]);
    assert_eq!(ofw_codec::hex::encode(&event.hash_bytes), EVENT_ID);
}

#[test]
fn check_local_owners() {
    let mut bytes = vec![1];
    let root = ChannelInitData::decode(&raw("ChannelInitData"))
        .unwrap()
        .0
        .root_shared_key[0];
    bytes.extend(root);
    bytes.extend([9; 32]);
    bytes.extend([0, 1, 1, 2]);
    let owner = SpkOwner::decode(&bytes).unwrap().0;
    assert_eq!(owner.encode().unwrap(), bytes);
    let SpkOwner::Local { bip32_path, .. } = owner else {
        panic!()
    };
    assert_eq!(bip32_path.address_index, 2);
    bytes.pop();
    bytes.extend([252, 0, 0, 0, 128]);
    assert!(SpkOwner::decode(&bytes).is_err());
    bytes.truncate(69);
    bytes.push(1);
    bytes[1] = 0;
    assert!(SpkOwner::decode(&bytes).is_err());
}

#[test]
fn check_outpoint_framing() {
    let mut outpoint = vec![32];
    outpoint.extend(0..32);
    outpoint.push(2);
    assert_eq!(
        Outpoint::decode(&outpoint).unwrap().0.encode().unwrap(),
        outpoint
    );
    outpoint[0] = 31;
    assert!(Outpoint::decode(&outpoint).is_err());
}

const EVENT_ID: &str = "3008807fb099ff60752b2159b1e42bdf93a59bf2118989dc7415d368275ce526";

fn nostr_bytes(id: &str) -> Vec<u8> {
    let mut bytes = vec![1, id.len() as u8];
    bytes.extend(id.as_bytes());
    bytes.extend(
        ofw_codec::hex::decode("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798")
            .unwrap(),
    );
    bytes.extend([3, 42, 1, 1, 1, b'x', 0, 32]);
    bytes.extend(ofw_codec::hex::decode(EVENT_ID).unwrap());
    bytes
}

#[test]
fn unsigned_event_rejects_wrong_lengths_before_reading_the_field() {
    let long_id = "a".repeat(EVENT_ID.len() + 1);
    let id = nostr_bytes(&long_id);
    let mut hash = nostr_bytes(EVENT_ID);
    let start = hash.len() - size_of::<crate::event::Id>();
    hash[start - 1] += 1;
    hash.push(0);
    for (bytes, field) in [(&id, long_id.as_bytes()), (&hash, &hash[start..])] {
        let mut reader = crate::wire::Reader::new(bytes).unwrap();
        assert!(reader.get::<WireSignTask>().is_err());
        assert_eq!(reader.length().unwrap(), field.len());
        assert_eq!(reader.take(field.len()).unwrap(), field);
    }
}

#[test]
fn task_id_requires_lowercase_hex() {
    let (WireSignTask::Nostr { mut event }, _) =
        WireSignTask::decode(&nostr_bytes(EVENT_ID)).unwrap()
    else {
        panic!()
    };
    for id in ["a".into(), "a".repeat(65), "A".repeat(64), "z".repeat(64)] {
        assert!(WireSignTask::decode(&nostr_bytes(&id)).is_err());
        event.id = id;
        assert!(event.encode().is_err());
    }
}

#[test]
fn task_key_is_a_point() {
    let mut bytes = nostr_bytes(EVENT_ID);
    let (WireSignTask::Nostr { mut event }, _) = WireSignTask::decode(&bytes).unwrap() else {
        panic!()
    };
    bytes[66..98].fill(255);
    assert!(WireSignTask::decode(&bytes).is_err());
    event.pubkey = [255; 32];
    assert!(event.encode().is_err());
}

#[test]
fn extensions_need_a_message_boundary() {
    let bytes = [2, 1, 0, 0];
    let (messages, n) = Vec::<KeygenLobbyMessage>::decode(&bytes).unwrap();
    assert_eq!(n, bytes.len());
    assert_eq!(messages.encode().unwrap(), bytes);
    let mut share = raw("RecoveryLobbyMessage::Share");
    share.extend(SIGNER);
    let (value, _) = RecoveryLobbyMessage::decode(&share).unwrap();
    assert!(vec![value].encode().is_err());
}

#[test]
fn wrong_count_does_not_reserve_or_consume_a_vector() {
    let mut bytes = raw("KeygenLobbyMessage::Register");
    let base = bytes.len();
    bytes.extend([251, 32, 78]);
    bytes.extend([0; 20_000]);
    assert_eq!(KeygenLobbyMessage::decode(&bytes).unwrap().1, base);
}

#[test]
fn app_keys_do_not_carry_manufacturer_labels() {
    let mut bytes = raw("KeygenLobbyMessage::Register");
    let n = bytes.len();
    bytes.extend([2, 0, 1]);
    bytes.extend(SIGNER);
    let (mut value, used) = KeygenLobbyMessage::decode(&bytes).unwrap();
    assert_eq!(used, n);
    let KeygenLobbyMessage::Register { signers, .. } = &mut value else {
        panic!()
    };
    assert!(signers.is_empty());
    signers.extend([None, Some(ThirdPartySigner::decode(SIGNER).unwrap().0)]);
    assert!(value.encode().is_err());
    let (mut share, _) = RecoveryLobbyMessage::decode(&raw("RecoveryLobbyMessage::Share")).unwrap();
    let RecoveryLobbyMessage::Share { post, signer } = &mut share else {
        panic!()
    };
    post.device_kind = DeviceKind::AppKey;
    *signer = Some(ThirdPartySigner::decode(SIGNER).unwrap().0);
    assert!(share.encode().is_err());
}

#[test]
fn overlong_neighbor_does_not_hide_a_valid_hardware_label() {
    let mut base = raw("KeygenLobbyMessage::Register");
    *base.last_mut().unwrap() = 0;
    let mut encoded = base.clone();
    encoded.extend([2, 1, 33]);
    encoded.extend([b'a'; 33]);
    encoded.extend(b"\x01x\x01");
    encoded.extend(SIGNER);
    let (decoded, used) = KeygenLobbyMessage::decode(&encoded).unwrap();
    assert_eq!(used, encoded.len());
    let normalized = decoded.encode().unwrap();
    assert_eq!(&normalized[..base.len()], base);
    assert_eq!(&normalized[base.len()..], [&[2, 0, 1][..], SIGNER].concat());
}
