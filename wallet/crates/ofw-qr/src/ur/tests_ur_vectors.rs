//! Unit tests for UR encoding against the bc-ur reference vectors.
//!
//! Vectors from Blockchain Commons' bc-ur, test/test.cpp, commit
//! 4479fb81b2350ae8bafa042a5572b9c64c2c32ca.

use super::cbor::encode_bytes;
use super::encoder::{encode_multipart_ur, encode_single_ur};
use super::fountain_encoder::FountainEncoder;
use super::tests_chooser::make_message;
use super::{UrEncodeError, UrEncoder, UrType, MAX_PAYLOAD_LEN, MIN_FRAGMENT_LEN};

#[test]
fn test_single_part_ur_encode() {
    let cbor = encode_bytes(&make_message(50, "Wolf"));
    let encoded = encode_single_ur("bytes", &cbor);
    let expected = "ur:bytes/hdeymejtswhhylkepmykhhtsytsnoyoyaxaedsuttydmmhhpktpmsrjtgwdpfnsboxgwlbaawzuefywkdplrsrjynbvygabwjldapfcsdwkbrkch";
    assert_eq!(encoded.to_ascii_lowercase(), expected);
    assert_eq!(encoded, expected.to_ascii_uppercase());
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
    let restarted = enc.next_part();
    assert!(restarted.starts_with("UR:FROST-ENVELOPE/1-3/"));
}
