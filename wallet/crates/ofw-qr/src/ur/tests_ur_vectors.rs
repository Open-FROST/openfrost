//! Unit tests for UR encoding, decoding, BCR-2020-006 PSBT vector, duplicate skip and store cap.
//!
//! Vectors from Blockchain Commons' bc-ur, test/test.cpp, commit
//! 4479fb81b2350ae8bafa042a5572b9c64c2c32ca, and BCR-2020-006.

use std::collections::BTreeSet;

use super::cbor::encode_bytes;
use super::chooser::choose_fragments;
use super::crc32::crc32;
use super::decoder::UrDecoder;
use super::encoder::{encode_multipart_ur, encode_single_ur};
use super::fountain_encoder::FountainEncoder;
use super::tests_chooser::{hex_encode, make_message};
use super::{
    Progress, Received, UrEncodeError, UrEncoder, UrMessage, UrType, MAX_PAYLOAD_LEN,
    MIN_FRAGMENT_LEN,
};

#[test]
fn test_single_part_ur() {
    let payload = make_message(50, "Wolf");
    let cbor = encode_bytes(&payload);
    let encoded = encode_single_ur("bytes", &cbor);
    let expected = "ur:bytes/hdeymejtswhhylkepmykhhtsytsnoyoyaxaedsuttydmmhhpktpmsrjtgwdpfnsboxgwlbaawzuefywkdplrsrjynbvygabwjldapfcsdwkbrkch";
    assert_eq!(encoded.to_ascii_lowercase(), expected);
    assert_eq!(encoded, expected.to_ascii_uppercase());

    let mut decoder = UrDecoder::new();
    assert_eq!(
        decoder.receive_bytes_ur(encoded.as_bytes()),
        Ok(Some(payload.clone()))
    );
    assert_eq!(
        decoder.receive_bytes_ur(expected.as_bytes()),
        Ok(Some(payload))
    );
}

#[test]
fn test_ur_encoder() {
    let cbor = encode_bytes(&make_message(256, "Wolf"));
    let mut fountain = FountainEncoder::new(&cbor, 30, 0);
    let parts: Vec<String> = (0..20)
        .map(|_| encode_multipart_ur("bytes", &fountain.next_part()))
        .collect();
    let expected = [
        "ur:bytes/1-9/lpadascfadaxcywenbpljkhdcahkadaemejtswhhylkepmykhhtsytsnoyoyaxaedsuttydmmhhpktpmsrjtdkgslpgh",
        "ur:bytes/2-9/lpaoascfadaxcywenbpljkhdcagwdpfnsboxgwlbaawzuefywkdplrsrjynbvygabwjldapfcsgmghhkhstlrdcxaefz",
        "ur:bytes/3-9/lpaxascfadaxcywenbpljkhdcahelbknlkuejnbadmssfhfrdpsbiegecpasvssovlgeykssjykklronvsjksopdzmol",
        "ur:bytes/4-9/lpaaascfadaxcywenbpljkhdcasotkhemthydawydtaxneurlkosgwcekonertkbrlwmplssjtammdplolsbrdzcrtas",
        "ur:bytes/5-9/lpahascfadaxcywenbpljkhdcatbbdfmssrkzmcwnezelennjpfzbgmuktrhtejscktelgfpdlrkfyfwdajldejokbwf",
        "ur:bytes/6-9/lpamascfadaxcywenbpljkhdcackjlhkhybssklbwefectpfnbbectrljectpavyrolkzczcpkmwidmwoxkilghdsowp",
        "ur:bytes/7-9/lpatascfadaxcywenbpljkhdcavszmwnjkwtclrtvaynhpahrtoxmwvwatmedibkaegdosftvandiodagdhthtrlnnhy",
        "ur:bytes/8-9/lpayascfadaxcywenbpljkhdcadmsponkkbbhgsoltjntegepmttmoonftnbuoiyrehfrtsabzsttorodklubbuyaetk",
        "ur:bytes/9-9/lpasascfadaxcywenbpljkhdcajskecpmdckihdyhphfotjojtfmlnwmadspaxrkytbztpbauotbgtgtaeaevtgavtny",
        "ur:bytes/10-9/lpbkascfadaxcywenbpljkhdcahkadaemejtswhhylkepmykhhtsytsnoyoyaxaedsuttydmmhhpktpmsrjtwdkiplzs",
        "ur:bytes/11-9/lpbdascfadaxcywenbpljkhdcahelbknlkuejnbadmssfhfrdpsbiegecpasvssovlgeykssjykklronvsjkvetiiapk",
        "ur:bytes/12-9/lpbnascfadaxcywenbpljkhdcarllaluzmdmgstospeyiefmwejlwtpedamktksrvlcygmzemovovllarodtmtbnptrs",
        "ur:bytes/13-9/lpbtascfadaxcywenbpljkhdcamtkgtpknghchchyketwsvwgwfdhpgmgtylctotzopdrpayoschcmhplffziachrfgd",
        "ur:bytes/14-9/lpbaascfadaxcywenbpljkhdcapazewnvonnvdnsbyleynwtnsjkjndeoldydkbkdslgjkbbkortbelomueekgvstegt",
        "ur:bytes/15-9/lpbsascfadaxcywenbpljkhdcaynmhpddpzmversbdqdfyrehnqzlugmjzmnmtwmrouohtstgsbsahpawkditkckynwt",
        "ur:bytes/16-9/lpbeascfadaxcywenbpljkhdcawygekobamwtlihsnpalnsghenskkiynthdzotsimtojetprsttmukirlrsbtamjtpd",
        "ur:bytes/17-9/lpbyascfadaxcywenbpljkhdcamklgftaxykpewyrtqzhydntpnytyisincxmhtbceaykolduortotiaiaiafhiaoyce",
        "ur:bytes/18-9/lpbgascfadaxcywenbpljkhdcahkadaemejtswhhylkepmykhhtsytsnoyoyaxaedsuttydmmhhpktpmsrjtntwkbkwy",
        "ur:bytes/19-9/lpbwascfadaxcywenbpljkhdcadekicpaajootjzpsdrbalpeywllbdsnbinaerkurspbncxgslgftvtsrjtksplcpeo",
        "ur:bytes/20-9/lpbbascfadaxcywenbpljkhdcayapmrleeleaxpasfrtrdkncffwjyjzgyetdmlewtkpktgllepfrltataztksmhkbot",
    ];
    for (got, want) in parts.iter().zip(expected.iter()) {
        assert_eq!(got.to_ascii_lowercase(), *want);
        assert_eq!(got, &want.to_ascii_uppercase());
    }
}

#[test]
fn test_multipart_ur() {
    let payload = make_message(32_767, "Wolf");
    let cbor = encode_bytes(&payload);
    let mut fountain = FountainEncoder::new(&cbor, 1_000, 100);
    let mut decoder = UrDecoder::new();
    loop {
        let part = encode_multipart_ur("bytes", &fountain.next_part());
        if let Some(decoded) = decoder.receive_bytes_ur(part.as_bytes()).unwrap() {
            assert_eq!(decoded, payload);
            break;
        }
    }
}

#[test]
fn test_bcr_2020_006_psbt_vector() {
    let ur_text = concat!(
        "ur:psbt/hdosjojkidjyzmadaenyaoaeaeaeaohdvsknclrejnpebncnrnmnjojofejzeojlkerdonspkpkkdkykfelokg",
        "prpyutkpaeaeaeaeaezmzmzmzmlslgaaditiwpihbkispkfgrkbdaslewdfycprtjsprsgksecdratkkhktikewdcaadaeae",
        "aeaezmzmzmzmaojopkwtayaeaeaeaecmaebbtphhdnjstiambdassoloimwmlyhygdnlcatnbggtaevyykahaeaeaeaecmae",
        "bbaeplptoevwwtyakoonlourgofgvsjydpcaltaemyaeaeaeaeaeaeaeaeaebkgdcarh",
    );
    let expected_hex = concat!(
        "70736274ff01009a020000000258e87a21b56daf0c23be8e7070456c336f7cbaa5c8757924f545887bb2abdd75000000",
        "0000ffffffff838d0427d0ec650a68aa46bb0b098aea4422c071b2ca78352a077959d07cea1d0100000000ffffffff02",
        "70aaf00800000000160014d85c2b71d0060b09c9886aeb815e50991dda124d00e1f5050000000016001400aea9a2e5f0",
        "f876a588df5546e8742d1d87008f000000000000000000",
    );

    let mut decoder = UrDecoder::new();
    let Received::Complete(msg) = decoder.receive(ur_text.as_bytes()).unwrap() else {
        panic!("single-part BCR-2020-006 PSBT should complete immediately");
    };
    assert_eq!(msg.ur_type, UrType::Psbt);
    assert_eq!(hex_encode(&msg.payload), expected_hex);
}

#[test]
fn test_mixed_store_bound_caps_at_four_times_seq_len() {
    let payload = make_message(198, "Wolf");
    let cbor = encode_bytes(&payload);
    let checksum = crc32(&cbor);
    let mut enc = UrEncoder::new(UrType::FrostEnvelope, &payload, 20).unwrap();
    let seq_len = enc.fragment_count();
    assert_eq!(seq_len, 10);
    let cap = 4 * seq_len;

    let pure_parts: Vec<String> = (0..seq_len).map(|_| enc.next_part()).collect();
    let mut seen_sets = BTreeSet::new();
    let mut decoder = UrDecoder::new();
    let mut seq_num = seq_len as u32;

    // Degree-3 sets can never be strict subsets of each other, so every distinct one tries to enter
    // the mixed store until the 4 * seq_len bound drops new entries.
    while seen_sets.len() < cap + 30 {
        let part = enc.next_part();
        seq_num += 1;
        let indexes = choose_fragments(seq_num, seq_len, checksum);
        if indexes.len() != 3 || !seen_sets.insert(indexes) {
            continue;
        }
        assert_eq!(
            decoder.receive(part.as_bytes()),
            Ok(Received::Partial(Progress {
                fragments_known: 0,
                fragments_total: seq_len,
            }))
        );
        assert!(decoder.mixed_store_len() <= cap);
    }
    assert_eq!(decoder.mixed_store_len(), cap);

    // Pure parts still finish the message cleanly after the mixed store hit its cap.
    let mut completed = None;
    for part in &pure_parts {
        if let Received::Complete(msg) = decoder.receive(part.as_bytes()).unwrap() {
            completed = Some(msg);
        }
    }
    assert_eq!(
        completed,
        Some(UrMessage {
            ur_type: UrType::FrostEnvelope,
            payload,
        })
    );
}

#[test]
fn test_consecutive_duplicate_seq_num_skips_chooser() {
    let payload = make_message(500, "Wolf");
    let mut enc = UrEncoder::new(UrType::FrostEnvelope, &payload, 100).unwrap();
    let first = enc.next_part();

    let mut decoder = UrDecoder::new();
    assert!(matches!(
        decoder.receive(first.as_bytes()),
        Ok(Received::Partial(Progress {
            fragments_known: 1,
            ..
        }))
    ));
    assert_eq!(decoder.choose_calls(), 1);

    for _ in 0..20 {
        assert!(matches!(
            decoder.receive(first.as_bytes()),
            Ok(Received::Partial(Progress {
                fragments_known: 1,
                ..
            }))
        ));
    }
    assert_eq!(decoder.choose_calls(), 1);
}

#[test]
fn test_ur_encoder_limits_and_restart_after_u16_max() {
    assert_eq!(
        UrEncoder::new(UrType::FrostEnvelope, &[], 100).unwrap_err(),
        UrEncodeError::Empty
    );
    assert_eq!(
        UrEncoder::new(UrType::Psbt, &vec![1u8; MAX_PAYLOAD_LEN + 1], 400).unwrap_err(),
        UrEncodeError::TooLarge
    );
    assert_eq!(
        UrEncoder::new(UrType::CryptoPsbt, &[1u8; 20], MIN_FRAGMENT_LEN - 1).unwrap_err(),
        UrEncodeError::FragmentTooShort
    );
    assert_eq!(
        UrEncoder::new(UrType::FrostEnvelope, &vec![1u8; MAX_PAYLOAD_LEN], 10).unwrap_err(),
        UrEncodeError::TooManyFragments
    );

    let payload = make_message(500, "Wolf");
    let mut enc = UrEncoder::new(UrType::FrostEnvelope, &payload, 200).unwrap();
    assert!(!enc.is_single_part());
    assert_eq!(enc.fragment_count(), 3);
    let mut last = String::new();
    for _ in 0..usize::from(u16::MAX) {
        last = enc.next_part();
    }
    assert!(last.starts_with("UR:FROST-ENVELOPE/65535-3/"));
    assert!(enc.next_part().starts_with("UR:FROST-ENVELOPE/1-3/"));
}

#[test]
fn test_max_fragment_len_fits_max_part_len_across_types_and_restart() {
    use super::cbor::MAX_MESSAGE_LEN;
    use super::encoder::encode_multipart_ur;
    use super::fountain_encoder::FountainPart;
    use super::{MAX_FRAGMENTS, MAX_FRAGMENT_LEN, MAX_PART_LEN};

    let worst = FountainPart {
        seq_num: u32::from(u16::MAX),
        seq_len: MAX_FRAGMENTS,
        message_len: MAX_MESSAGE_LEN,
        checksum: u32::MAX,
        data: vec![0xFF; MAX_FRAGMENT_LEN],
    };
    let worst_ur = encode_multipart_ur(UrType::FrostEnvelope.name(), &worst);
    assert_eq!(worst_ur.len(), 4_173);
    assert!(worst_ur.len() <= MAX_PART_LEN);

    let max_payload = vec![0x41u8; MAX_PAYLOAD_LEN];
    for ur_type in [UrType::FrostEnvelope, UrType::CryptoPsbt, UrType::Psbt] {
        let mut enc = UrEncoder::new(ur_type, &max_payload, MAX_FRAGMENT_LEN).unwrap();
        assert!(enc.next_part().len() <= MAX_PART_LEN);
        enc.set_seq_num_for_test(u32::from(u16::MAX) - 1);
        let (at_max, after_restart) = (enc.next_part(), enc.next_part());
        assert!(at_max.contains("/65535-") && at_max.len() <= MAX_PART_LEN);
        assert!(after_restart.contains("/1-") && after_restart.len() <= MAX_PART_LEN);
    }
}
