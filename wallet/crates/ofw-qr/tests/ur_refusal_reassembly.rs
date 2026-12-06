//! Integration tests verifying refusal of non-zero reassembly padding, forged message checksums,
//! non-canonical message CBOR, empty payloads and payloads over `MAX_PAYLOAD_LEN`.

mod common_ur;

use common_ur::{
    cbor_bytes, crc32, forge_multipart_cbor, forge_multipart_ur, forge_single_ur, make_payload,
};
use ofw_qr::ur::{Progress, Received, UrDecoder, UrError, UrType, MAX_PAYLOAD_LEN};

#[test]
fn reassembly_rejects_nonzero_padding_and_bad_checksum_and_resets() {
    let payload = make_payload(30, 91);
    let message = cbor_bytes(&payload);
    assert_eq!(message.len(), 32);
    let checksum = crc32(&message);

    // Non-zero padding after messageLen returns Malformed and resets the decoder.
    let mut frag2 = message[20..].to_vec();
    frag2.resize(20, 0);
    frag2[19] = 0x01;
    let ur1 = forge_multipart_ur(
        UrType::Psbt,
        "1-2",
        &forge_multipart_cbor(1, 2, 32, checksum, &message[..20]),
    );
    let ur2_bad_pad = forge_multipart_ur(
        UrType::Psbt,
        "2-2",
        &forge_multipart_cbor(2, 2, 32, checksum, &frag2),
    );

    let mut decoder = UrDecoder::new();
    let one_of_two = Ok(Received::Partial(Progress {
        fragments_known: 1,
        fragments_total: 2,
    }));
    assert_eq!(decoder.receive(ur1.as_bytes()), one_of_two);
    assert_eq!(
        decoder.receive(ur2_bad_pad.as_bytes()),
        Err(UrError::Malformed)
    );
    // Re-feeding part 1 starts fresh at 1/2, proving the padding failure reset state.
    assert_eq!(decoder.receive(ur1.as_bytes()), one_of_two);
    decoder.reset();

    // Forged message checksum returns BadChecksum and resets the decoder.
    let forged_crc = checksum ^ 1;
    let mut frag2_good = message[20..].to_vec();
    frag2_good.resize(20, 0);
    let bad_crc_1 = forge_multipart_ur(
        UrType::Psbt,
        "1-2",
        &forge_multipart_cbor(1, 2, 32, forged_crc, &message[..20]),
    );
    let bad_crc_2 = forge_multipart_ur(
        UrType::Psbt,
        "2-2",
        &forge_multipart_cbor(2, 2, 32, forged_crc, &frag2_good),
    );
    assert_eq!(decoder.receive(bad_crc_1.as_bytes()), one_of_two);
    assert_eq!(
        decoder.receive(bad_crc_2.as_bytes()),
        Err(UrError::BadChecksum)
    );
    assert_eq!(decoder.receive(ur1.as_bytes()), one_of_two);
}

#[test]
fn single_part_rejects_empty_non_canonical_wrong_type_and_oversized_cbor() {
    let mut decoder = UrDecoder::new();

    let empty = forge_single_ur(UrType::FrostEnvelope, &[0x40]);
    let non_canon = forge_single_ur(UrType::FrostEnvelope, &[0x58, 0x01, 0xaa]);
    let text_item = forge_single_ur(UrType::FrostEnvelope, &[0x63, b'a', b'b', b'c']);
    let mut trailing_cbor = cbor_bytes(b"abc");
    trailing_cbor.push(0x00);
    let trailing = forge_single_ur(UrType::FrostEnvelope, &trailing_cbor);
    let mut over_cbor = vec![0x5a];
    over_cbor.extend_from_slice(&((MAX_PAYLOAD_LEN + 1) as u32).to_be_bytes());
    over_cbor.extend_from_slice(&[0xaa; 10]);
    let oversized = forge_single_ur(UrType::FrostEnvelope, &over_cbor);

    for ur in [empty, non_canon, text_item, trailing, oversized] {
        assert_eq!(decoder.receive(ur.as_bytes()), Err(UrError::Malformed));
    }
}

#[test]
fn multipart_reassembly_rejects_empty_non_canonical_and_oversized_payloads() {
    let mut decoder = UrDecoder::new();

    for bad_msg in [
        vec![0x40],
        vec![0x58, 0x02, 0xaa, 0xbb],
        vec![0x64, b't', b'e', b's', b't'],
    ] {
        let crc = crc32(&bad_msg);
        let cbor = forge_multipart_cbor(1, 1, bad_msg.len() as u32, crc, &bad_msg);
        let ur = forge_multipart_ur(UrType::CryptoPsbt, "1-1", &cbor);
        assert_eq!(decoder.receive(ur.as_bytes()), Err(UrError::Malformed));
    }

    // Reassembled message within MAX_PAYLOAD_LEN + 5 whose CBOR header claims MAX_PAYLOAD_LEN + 1.
    let mut big_bad = Vec::new();
    big_bad.push(0x5a);
    big_bad.extend_from_slice(&((MAX_PAYLOAD_LEN + 1) as u32).to_be_bytes());
    big_bad.resize(MAX_PAYLOAD_LEN + 5, 0x42);
    let big_crc = crc32(&big_bad);
    let frag_len = 400usize;
    let seq_len = big_bad.len().div_ceil(frag_len) as u32;
    for (idx, chunk) in big_bad.chunks(frag_len).enumerate() {
        let mut frag = chunk.to_vec();
        frag.resize(frag_len, 0);
        let cbor = forge_multipart_cbor(
            (idx + 1) as u32,
            seq_len,
            big_bad.len() as u32,
            big_crc,
            &frag,
        );
        let ur = forge_multipart_ur(
            UrType::FrostEnvelope,
            &format!("{}-{seq_len}", idx + 1),
            &cbor,
        );
        let res = decoder.receive(ur.as_bytes());
        if idx + 1 == seq_len as usize {
            assert_eq!(res, Err(UrError::Malformed));
        } else {
            assert!(matches!(res, Ok(Received::Partial(_))));
        }
    }
}
