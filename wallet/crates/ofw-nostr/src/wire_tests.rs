use crate::message::{RootPolynomial, ThirdPartySigner};
use crate::wire::*;
use ofw_codec::hex;

fn check<T: Wire + PartialEq>(value: T, bytes: &str) {
    let raw = hex::decode(bytes).unwrap();
    assert_eq!(value.encode().unwrap(), raw);
    let (decoded, used) = T::decode(&raw).unwrap();
    assert!(decoded == value);
    assert_eq!(used, raw.len());
}

#[test]
fn varint_widths_and_zigzag() {
    check(250u64, "fa");
    check(251u16, "fbfb00");
    check(65536u32, "fc00000100");
    check(u64::MAX, "fdffffffffffffffff");
    check(i64::MIN, "fdffffffffffffffff");
    check(i32::MIN, "fcffffffff");
    check(2i32, "04");
    check(-2i64, "03");
    check(Some(251u16), "01fbfb00");
    check(None::<u16>, "00");
    check(vec![false, true], "020001");
    check(String::from("Γ"), "02ce93");
}

#[test]
fn standalone_polynomials_require_a_nonzero_constant_and_valid_points() {
    let key = crate::event::Identity::from_bytes(&[1; 32]).unwrap();
    let point = key
        .public_key()
        .public_key(secp256k1::Parity::Even)
        .serialize();
    for points in [vec![], vec![[0; 33]], vec![point, [1; 33]]] {
        let bytes = points.encode().unwrap();
        assert!(RootPolynomial::decode(&bytes).is_err());
        assert!(RootPolynomial::new(&points).encode().is_err());
    }
    let valid = RootPolynomial::new(&[point, [0; 33]]);
    let bytes = valid.encode().unwrap();
    assert_eq!(RootPolynomial::decode(&bytes).unwrap().0, valid);
}

#[test]
fn standalone_signer_labels_check_both_fields() {
    for invalid in ["", &"x".repeat(33), " x", "x ", "x\n", "Δ"] {
        for (manufacturer, model) in [(invalid, "x"), ("x", invalid)] {
            let signer = ThirdPartySigner {
                manufacturer: manufacturer.into(),
                model: model.into(),
            };
            let first = signer.manufacturer.encode().unwrap();
            let last = signer.model.encode().unwrap();
            let bytes = [first.as_ref(), last.as_ref()].concat();
            assert!(ThirdPartySigner::decode(&bytes).is_err());
            assert!(signer.encode().is_err());
        }
    }
}

#[test]
fn standalone_and_nested_byte_arrays_must_consume_input() {
    type Empty = [u8; 0];
    assert!(Empty::decode(&[]).is_err());
    assert!(Empty::default().encode().is_err());
    assert!(Vec::<Empty>::decode(&[1, 0]).is_err());
    assert!(vec![Empty::default()].encode().is_err());
    check(vec![[7u8]], "0107");
}

#[test]
fn reject_invalid_lengths_types_and_depth() {
    assert!(bool::decode(&[2]).is_err());
    assert!(Option::<u16>::decode(&[2]).is_err());
    assert!(String::decode(&[1, 255]).is_err());
    assert!(u16::decode(&[252, 1, 0, 0, 0]).is_err());
    assert!(u32::decode(&[251, 0]).is_err());
    assert!(u64::decode(&[254; 20]).is_err());
    assert!(Vec::<String>::decode(&[253, 255, 255, 255, 255, 255, 255, 255, 255]).is_err());
    assert!(String::decode(&vec![0; LIMIT + 1]).is_err());
    assert!(vec![0u8; LIMIT + 1].encode().is_err());
    let mut many = vec![252, 0, 0, 1, 0];
    many.resize(65541, 0);
    assert!(Vec::<String>::decode(&many).is_err());
    assert!(Deep::decode(&[1; 100]).is_err());
}

struct Deep;
impl Wire for Deep {
    fn read(r: &mut Reader<'_>) -> crate::Result<Self> {
        r.get()
    }
    fn write(&self, w: &mut Writer) -> crate::Result<()> {
        w.put(self)
    }
}

#[test]
fn sets_have_one_ascending_encoding() {
    use std::collections::BTreeSet;
    check(BTreeSet::from([251u16, 2, 1]), "030102fbfb00");
    assert!(BTreeSet::<u16>::decode(&[2, 1, 1]).is_err());
    assert!(BTreeSet::<u16>::decode(&[2, 2, 1]).is_err());
}

#[test]
fn reject_overlong_values_before_interpreting_their_type() {
    for bytes in ["fbfa00", "fcffff0000", "fdffffffff00000000"] {
        assert!(
            u64::decode(&hex::decode(bytes).unwrap()).is_err(),
            "{bytes}"
        );
    }
    check(1u64 << 32, "fd0000000001000000");
    assert!(i32::decode(&[251, 3, 0]).is_err());
    assert!(crate::message::SigningMessage::decode(&[251, 3, 0]).is_err());
    assert!(String::decode(&[251, 1, 0, 97]).is_err());
    let mut outpoint = vec![251, 32, 0];
    outpoint.extend([0; 33]);
    assert!(crate::message::Outpoint::decode(&outpoint).is_err());
}
