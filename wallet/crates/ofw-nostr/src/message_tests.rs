use crate::{message::*, vectors::raw, wire::Wire};

const SIGNER: &[u8] = b"\x09OpenFROST\x10Reference Signer";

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
        let (value, _) = KeygenLobbyMessage::decode(&input).unwrap();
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
        assert_eq!(
            RecoveryLobbyMessage::decode(&input)
                .unwrap()
                .0
                .encode()
                .unwrap(),
            share
        );
    }
    let (cancel, used) = SigningMessage::decode(&[3, 1, 2, 3]).unwrap();
    assert_eq!(used, 1);
    assert_eq!(cancel.encode().unwrap(), [3]);
}

#[test]
fn discard_only_the_invalid_label() {
    let base = raw("KeygenLobbyMessage::Register");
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
    let mut bytes = vec![1, 1, b'a'];
    bytes.extend([1; 32]);
    bytes.extend([3, 42, 1, 1, 1, b'x', 0, 32]);
    bytes.extend([9; 32]);
    let (task, n) = WireSignTask::decode(&bytes).unwrap();
    assert_eq!(task.encode().unwrap(), bytes);
    assert_eq!(n, bytes.len());
    let WireSignTask::Nostr { event } = task else {
        panic!()
    };
    assert_eq!(event.created_at, -2);
    assert_eq!(event.tags, [["x"]]);
    assert_eq!(event.hash_bytes, [9; 32]);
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
