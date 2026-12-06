use super::{
    BindingAnswer, BindingId, FactorOutput, MasterKey, RecipientPk, Salt, SenderSk, SlotId,
    SlotSeed, SlotSetKey, StateKey, StoreId, KEY_LEN, POINT_LEN,
};

#[test]
fn id_types_encode_lowercase_hex_and_check_zero() {
    let store = StoreId::new([
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0, 0, 0, 0, 0, 0, 0, 0xfe,
    ]);
    assert_eq!(store.to_hex(), "0123456789abcdef00000000000000fe");

    let slot = SlotId::new([0xaa; 16]);
    assert_eq!(slot.to_hex(), "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");

    assert!(BindingId::ZERO.is_zero());
    assert!(!BindingId::new([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]).is_zero());
    assert_eq!(BindingId::ZERO.to_hex(), "00000000000000000000000000000000");

    let mut raw_salt = [0u8; 32];
    raw_salt[..8].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef, 0x01, 0x02, 0x03, 0x04]);
    let salt = Salt::new(raw_salt);
    assert_eq!(salt.salt8_hex(), "deadbeef01020304");
}

#[test]
fn every_secret_key_type_hides_debug_and_wipes_on_drop() {
    macro_rules! check_secret {
        ($ty:ident, $len:expr, $expected_debug:expr) => {{
            let mut value = $ty::alloc_zeroed();
            value.bytes_mut().fill(0xA5);
            let shown = format!("{value:?}");
            assert_eq!(shown, $expected_debug);
            assert!(!shown.contains("a5"));
            assert!(!shown.contains("165"));
            let hook = value.record_on_drop();
            drop(value);
            let snap = hook.lock().unwrap().take().expect("secret dropped");
            assert_eq!(snap.len, 0);
            assert_eq!(snap.bytes, vec![0; $len]);
        }};
    }

    check_secret!(MasterKey, KEY_LEN, "MasterKey(..)");
    check_secret!(StateKey, KEY_LEN, "StateKey(..)");
    check_secret!(FactorOutput, KEY_LEN, "FactorOutput(..)");
    check_secret!(BindingAnswer, KEY_LEN, "BindingAnswer(..)");
    check_secret!(SlotSeed, KEY_LEN, "SlotSeed(..)");
    check_secret!(SlotSetKey, KEY_LEN, "SlotSetKey(..)");
    check_secret!(SenderSk, KEY_LEN, "SenderSk(..)");
    check_secret!(RecipientPk, POINT_LEN, "RecipientPk(..)");
}

#[test]
fn constant_time_equality_compares_master_key_and_recipient_pk() {
    let mut mk_a = MasterKey::alloc_zeroed();
    let mut mk_b = MasterKey::alloc_zeroed();
    let mut mk_c = MasterKey::alloc_zeroed();
    mk_a.bytes_mut().fill(0x55);
    mk_b.bytes_mut().fill(0x55);
    mk_c.bytes_mut().fill(0x55);
    mk_c.bytes_mut()[31] = 0x54;

    assert!(bool::from(mk_a.ct_eq(&mk_b)));
    assert!(!bool::from(mk_a.ct_eq(&mk_c)));

    let mut pk_a = RecipientPk::alloc_zeroed();
    let mut pk_b = RecipientPk::alloc_zeroed();
    let mut pk_c = RecipientPk::alloc_zeroed();
    pk_a.bytes_mut().fill(0x04);
    pk_b.bytes_mut().fill(0x04);
    pk_c.bytes_mut().fill(0x04);
    pk_c.bytes_mut()[64] = 0x05;

    assert!(bool::from(pk_a.ct_eq(&pk_b)));
    assert!(!bool::from(pk_a.ct_eq(&pk_c)));
}

#[test]
fn constant_time_equality_compares_binding_answer() {
    let mut a = BindingAnswer::zeroed();
    let mut b = BindingAnswer::zeroed();
    let mut c = BindingAnswer::zeroed();
    a.as_mut_bytes().fill(0x33);
    b.as_mut_bytes().fill(0x33);
    c.as_mut_bytes().fill(0x33);
    c.as_mut_bytes()[0] ^= 1;

    assert!(bool::from(a.ct_eq(&b)));
    assert!(!bool::from(a.ct_eq(&c)));
}
