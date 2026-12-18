use crate::{channel::*, creation::*, event::Identity, message::*, vectors::raw, wire::Wire};

fn init() -> ChannelInitData {
    ChannelInitData::decode(&raw("ChannelInitData")).unwrap().0
}

#[test]
fn standalone_participant_rejects_duplicate_shares_but_keeps_opaque_keys() {
    let mut participant = init().participants.remove(0);
    participant.pubkey = [0xff; 32];
    let encoded = participant.encode().unwrap();
    assert!(ParticipantShares::decode(&encoded).unwrap().0 == participant);
    participant.share_indices[1] = participant.share_indices[0];
    let indices = participant.share_indices.encode().unwrap();
    let bytes = [participant.pubkey.as_slice(), indices.as_ref()].concat();
    assert!(ParticipantShares::decode(&bytes).is_err());
    assert!(participant.encode().is_err());
}

fn rng(b: &mut [u8]) -> std::io::Result<()> {
    b.fill(3);
    Ok(())
}

#[test]
fn derive_channel_and_check_owner_lists() {
    let mut data = init();
    let channel = data.signing_secret().unwrap().channel(Scope::Signing(None));
    let mut expected = init();
    let access = expected.access_structure_id().unwrap();
    let id = access.as_bytes().try_into().unwrap();
    let wallet = Wallet::new(id, expected.purpose, Owners::Exact(&expected.participants));
    assert!(channel.check_wallet(&data, Some(&wallet)).is_ok());
    data.participants.reverse();
    data.key_name.clear();
    assert!(channel.check_wallet(&data, Some(&wallet)).is_ok());
    data.participants.pop();
    assert!(channel.check_wallet(&data, Some(&wallet)).is_err());
    expected.participants.remove(0);
    let partial = Wallet::new(id, expected.purpose, Owners::Known(&expected.participants));
    assert!(channel.check_wallet(&init(), Some(&partial)).is_ok());
    data.participants[0].pubkey = [7; 32];
    assert!(channel.check_wallet(&data, Some(&partial)).is_err());
    assert!(channel.check_wallet(&init(), None).is_err());
    let mut other = init();
    other.purpose = KeyPurpose::Nostr;
    assert!(channel.check_wallet(&other, Some(&partial)).is_err());
    other = init();
    other.root_shared_key =
        RootPolynomial::new(&[other.root_shared_key[1], other.root_shared_key[0]]);
    assert!(channel.check_wallet(&other, Some(&partial)).is_err());
}

#[test]
fn exact_owners_ignore_coordinators_without_shares() {
    let data = init();
    let channel = data.signing_secret().unwrap().channel(Scope::Signing(None));
    let access = data.access_structure_id().unwrap();
    let id = access.as_bytes().try_into().unwrap();
    let mut extra = init();
    extra.participants.push(ParticipantShares {
        pubkey: [7; 32],
        share_indices: vec![],
    });
    let saved = Wallet::new(id, data.purpose, Owners::Exact(&data.participants));
    assert!(channel.check_wallet(&extra, Some(&saved)).is_ok());
    let saved = Wallet::new(id, data.purpose, Owners::Exact(&extra.participants));
    assert!(channel.check_wallet(&data, Some(&saved)).is_ok());
}

#[test]
fn moving_a_saved_share_to_another_key_fails_both_owner_checks() {
    let data = init();
    let channel = data.signing_secret().unwrap().channel(Scope::Signing(None));
    let access = data.access_structure_id().unwrap();
    let id = access.as_bytes().try_into().unwrap();
    let mut moved = init();
    let index = moved.participants[0].share_indices.pop().unwrap();
    moved.participants[1].share_indices.push(index);
    moved.check().unwrap();
    for owners in [
        Owners::Exact(&data.participants),
        Owners::Known(&data.participants[..1]),
    ] {
        let wallet = Wallet::new(id, data.purpose, owners);
        assert!(channel.check_wallet(&moved, Some(&wallet)).is_err());
    }
}

#[test]
fn reject_duplicate_owners_and_zero_root() {
    let mut data = init();
    data.participants[0].pubkey = data.participants[1].pubkey;
    assert!(data.encode().is_err());
    let mut data = init();
    let repeated = data.participants[1].share_indices[0];
    data.participants[0].share_indices.push(repeated);
    assert!(data.encode().is_err());
    let mut data = init();
    data.root_shared_key = RootPolynomial::new(&[[0; 33]]);
    assert!(data.signing_secret().is_err());
    data.root_shared_key = RootPolynomial::new(&[]);
    assert!(data.signing_secret().is_err());
}

#[test]
fn invites_use_ecdh_and_the_selected_recipient() {
    let host = Identity::from_bytes(&[1; 32]).unwrap();
    let peer = Identity::from_bytes(&[2; 32]).unwrap();
    let secret = ChannelSecret::generate(&mut rng).unwrap();
    let invite = secret.invite(&host, peer.public_key(), &mut rng).unwrap();
    assert_eq!(invite.ciphertext.len(), 99);
    let channel = invite.open(&peer, host.public_key()).unwrap();
    assert_eq!(channel.id(), secret.channel(Scope::Protocol).id());
    assert!(invite.open(&host, peer.public_key()).is_err());
    assert!(invite.open(&peer, peer.public_key()).is_err());
}

#[test]
fn inconsistent_saved_assignments_are_not_collapsed() {
    let data = init();
    let channel = data.signing_secret().unwrap().channel(Scope::Signing(None));
    let mut saved = init().participants;
    let duplicate = ParticipantShares {
        pubkey: saved[0].pubkey,
        share_indices: vec![],
    };
    saved.insert(0, duplicate);
    let access = data.access_structure_id().unwrap();
    let wallet = Wallet::new(
        access.as_bytes().try_into().unwrap(),
        data.purpose,
        Owners::Exact(&saved),
    );
    assert!(channel.check_wallet(&data, Some(&wallet)).is_err());
}
#[test]
fn check_the_full_wallet_id_even_when_the_link_matches() {
    let data = init();
    let channel = data
        .signing_secret()
        .unwrap()
        .channel(Scope::Signing(Some([5; 32])));
    let wrong = Wallet::new(&[0; 32], data.purpose, Owners::Exact(&data.participants));
    assert!(channel.check_wallet(&data, Some(&wrong)).is_err());
    let id = data.access_structure_id().unwrap();
    let wallet = Wallet::new(
        id.as_bytes().try_into().unwrap(),
        data.purpose,
        Owners::Known(&[]),
    );
    assert!(channel.check_wallet(&data, Some(&wallet)).is_ok());
}

#[test]
fn threshold_one_uses_the_application_point_alone() {
    use ofw_codec::hex;
    let mut data = init();
    // Keep only the published constant 42·G. The application point is (42 + tweak)·G.
    data.root_shared_key = RootPolynomial::new(&data.root_shared_key[..1]);
    assert_eq!(
        hex::encode(data.access_structure_id().unwrap().as_bytes()),
        "489625c73c473a908075b6b926cdce7c3f1ce16f67c1e65e8d2ddc7a8fdc2908"
    );
    let channel = data.signing_secret().unwrap().channel(Scope::Signing(None));
    assert_eq!(
        hex::encode(&channel.id()),
        "a7990ed01e850ee1e9bc279badee8cb6b2413f5336ad28f59f273a74e611bcb4"
    );
}

#[test]
fn published_polynomial_derives_the_expected_channel() {
    use ofw_codec::hex;
    let data = init();
    assert_eq!(
        hex::encode(data.access_structure_id().unwrap().as_bytes()),
        "9ff5bbc835416ff0ebff7de7c776dcdec465086d62c726a6ac9863eb8c810a1b"
    );
    let channel = data.signing_secret().unwrap().channel(Scope::Signing(None));
    assert_eq!(
        hex::encode(&channel.id()),
        "ff6a436a61b567d3d51cc546743f4cd6f06ce27af9856ee0020821ffbd5a2eba"
    );
}
