use super::decode::MAX_DEPTH;
use super::{decode, decode_prefix, CborError, Encoder, Value};

fn hex(text: &str) -> Vec<u8> {
    ofw_codec::hex::decode(text).expect("test hex")
}

#[test]
fn decodes_every_item_type_in_shortest_form() {
    let cases: [(&str, Value<'static>); 12] = [
        ("00", Value::Unsigned(0)),
        ("17", Value::Unsigned(23)),
        ("1818", Value::Unsigned(24)),
        ("190100", Value::Unsigned(256)),
        ("1a00010000", Value::Unsigned(65_536)),
        ("1b0000000100000000", Value::Unsigned(1 << 32)),
        ("20", Value::Negative(0)),
        ("3818", Value::Negative(24)),
        ("f4", Value::Bool(false)),
        ("f5", Value::Bool(true)),
        ("f6", Value::Null),
        ("f7", Value::Undefined),
    ];
    for (input, want) in cases {
        assert_eq!(decode(&hex(input)), Ok(want), "{input}");
    }
    assert_eq!(decode(&hex("4401020304")), Ok(Value::Bytes(&[1, 2, 3, 4])));
    assert_eq!(decode(&hex("62fffe")), Err(CborError::Utf8));
    assert_eq!(decode(&hex("626964")), Ok(Value::Text("id")));
}

#[test]
fn refuses_integers_and_lengths_that_are_not_shortest() {
    for input in [
        "1817",
        "1900ff",
        "1a0000ffff",
        "1b00000000ffffffff",
        "3817",
        "5801ff",
        "780161",
        "980100",
        "b8010000",
    ] {
        assert_eq!(decode(&hex(input)), Err(CborError::NotShortest), "{input}");
    }
}

#[test]
fn refuses_indefinite_lengths_and_lone_breaks() {
    for input in ["5fff", "7fff", "9fff", "bfff", "ff"] {
        assert_eq!(decode(&hex(input)), Err(CborError::Indefinite), "{input}");
    }
}

#[test]
fn refuses_tags_floats_and_other_simple_values() {
    assert_eq!(decode(&hex("c11a514b67b0")), Err(CborError::Tag));
    for input in [
        "f93c00",
        "fa3f800000",
        "fb3ff0000000000000",
        "f820",
        "e0",
        "f3",
    ] {
        assert_eq!(decode(&hex(input)), Err(CborError::Unsupported), "{input}");
    }
    for input in ["1c", "3d", "5e", "fc"] {
        assert_eq!(decode(&hex(input)), Err(CborError::Reserved), "{input}");
    }
}

#[test]
fn refuses_truncated_input_and_trailing_bytes() {
    for input in ["", "18", "19ff", "4401", "62", "8201", "a101"] {
        assert_eq!(decode(&hex(input)), Err(CborError::Truncated), "{input}");
    }
    assert_eq!(decode(&hex("0000")), Err(CborError::TrailingBytes));
    assert_eq!(decode_prefix(&hex("0102")), Ok((Value::Unsigned(1), 1)));
}

#[test]
fn refuses_lengths_past_the_input_before_allocating() {
    assert_eq!(
        decode(&hex("9bffffffffffffffff")),
        Err(CborError::Truncated)
    );
    assert_eq!(
        decode(&hex("bb7fffffffffffffff")),
        Err(CborError::Truncated)
    );
    assert_eq!(
        decode(&hex("5bffffffffffffffff")),
        Err(CborError::Truncated)
    );
}

#[test]
fn sorts_map_keys_by_major_type_then_length_then_bytes() {
    // The integer 24 encodes as 18 18 and -1 as 20, so 24 sorts first by major type.
    assert!(decode(&hex("a21818012002")).is_ok());
    assert_eq!(decode(&hex("a22002181801")), Err(CborError::KeyOrder));
    // A COSE_Key's keys 1, 3, -1, -2, -3 in canonical order.
    assert!(decode(&hex("a50102033818200121402240")).is_ok());
    // Shorter text sorts before longer text, whatever the bytes.
    assert!(decode(&hex("a2617a0162616101")).is_ok());
    assert_eq!(decode(&hex("a262616101617a01")), Err(CborError::KeyOrder));
    // A byte-string key (major type 2) sorts before a text key (major type 3).
    assert!(decode(&hex("a1410102")).is_ok());
    assert!(decode(&hex("a2410101616102")).is_ok());
    assert_eq!(decode(&hex("a2616102410101")), Err(CborError::KeyOrder));
}

#[test]
fn refuses_duplicate_keys_and_keys_of_other_types() {
    assert_eq!(decode(&hex("a201010102")), Err(CborError::KeyOrder));
    assert_eq!(decode(&hex("a1f501")), Err(CborError::KeyType));
    assert_eq!(decode(&hex("a18000")), Err(CborError::KeyType));
}

#[test]
fn allows_four_levels_of_nesting_and_refuses_a_fifth() {
    assert_eq!(MAX_DEPTH, 4);
    assert!(decode(&hex("8181818100")).is_ok());
    assert_eq!(decode(&hex("818181818100")), Err(CborError::TooDeep));
    assert!(decode(&hex("a101a101a101a10101")).is_ok());
    assert_eq!(
        decode(&hex("a101a101a101a101a10101")),
        Err(CborError::TooDeep)
    );
}

#[test]
fn encodes_every_head_in_shortest_form() {
    let mut enc = Encoder::bare();
    enc.uint(23)
        .uint(24)
        .uint(255)
        .uint(256)
        .uint(65_535)
        .uint(65_536);
    enc.uint(u64::from(u32::MAX)).uint(u64::from(u32::MAX) + 1);
    enc.int(-1).int(-24).int(-25).int(-257).int(i64::MIN);
    assert_eq!(
        enc.finish(),
        hex(concat!(
            "17",
            "1818",
            "18ff",
            "190100",
            "19ffff",
            "1a00010000",
            "1affffffff",
            "1b0000000100000000",
            "20",
            "37",
            "3818",
            "390100",
            "3b7fffffffffffffff"
        ))
    );
}

#[test]
fn encoded_maps_decode_under_the_strict_rules() {
    let mut enc = Encoder::command(0x06);
    enc.map(3).int(1).uint(2).int(2).uint(1).int(3);
    enc.map(2).int(1).uint(2).int(-1).uint(1);
    let bytes = enc.finish();
    assert_eq!(bytes[0], 0x06);
    let value = decode(&bytes[1..]).expect("canonical request");
    let map = value.as_map().expect("map");
    assert_eq!(map.int(1).and_then(Value::as_uint), Some(2));
    assert_eq!(
        map.int(3).and_then(|v| v.as_map()).map(|m| m.len()),
        Some(2)
    );
    assert!(map.int(4).is_none());
    assert!(map.text("x").is_none());
}

#[test]
fn reads_signed_integers_without_overflow() {
    assert_eq!(Value::Negative(0).as_int(), Some(-1));
    assert_eq!(Value::Negative(i64::MAX as u64).as_int(), Some(i64::MIN));
    assert_eq!(Value::Negative(i64::MAX as u64 + 1).as_int(), None);
    assert_eq!(Value::Unsigned(i64::MAX as u64 + 1).as_int(), None);
    assert_eq!(Value::Unsigned(7).as_int(), Some(7));
}
