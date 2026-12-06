use super::{open_wrap, seal_wrap, WrapMode, WrapOpenError, WrapSealError, WrappedKey};
use crate::derive::{derive_sender_keypair, derive_slot_keypair, KemPrivateKey, SlotKeyPair};
use crate::entropy::{Draw, EntropyError};
use crate::fakes::ScriptedEntropy;
use crate::format::HEADER_LEN;
use crate::keys::{BindingAnswer, BindingId, MasterKey, SenderSk, SlotId, SlotSeed, POINT_LEN};
use crate::wipe::test_hooks;

fn fixture_seed(byte: u8) -> SlotSeed {
    let mut seed = SlotSeed::alloc_zeroed();
    seed.bytes_mut().fill(byte);
    seed
}

fn fixture_mk(byte: u8) -> MasterKey {
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut().fill(byte);
    mk
}

fn fixture_binding(byte: u8) -> BindingAnswer {
    let mut binding = BindingAnswer::zeroed();
    binding.as_mut_bytes().fill(byte);
    binding
}

struct PhoneWrapCtx {
    sender_sk: SenderSk,
    sender_pk: [u8; POINT_LEN],
    kp: SlotKeyPair,
    mk: MasterKey,
    binding: BindingAnswer,
    bid: BindingId,
    sid: SlotId,
    header: [u8; HEADER_LEN],
    transcript: [u8; 32],
    wrapped: WrappedKey,
}

impl PhoneWrapCtx {
    fn new(rng: &mut ScriptedEntropy) -> Self {
        let (sender_sk, sender_pk) = derive_sender_keypair(rng).expect("sender");
        let kp = derive_slot_keypair(&fixture_seed(0x22));
        let (mk, binding) = (fixture_mk(0x99), fixture_binding(0xaa));
        let (bid, sid) = (BindingId::new([0x10; 16]), SlotId::new([0x20; 16]));
        let (header, transcript) = ([0x05; HEADER_LEN], [0x06; 32]);
        let mut ctx = Self {
            sender_sk,
            sender_pk,
            kp,
            mk,
            binding,
            bid,
            sid,
            header,
            transcript,
            wrapped: WrappedKey {
                enc: [0; POINT_LEN],
                ct: [0; crate::format::WRAP_CT_LEN],
            },
        };
        ctx.wrapped = ctx.seal_phone(rng);
        ctx
    }

    fn seal_phone(&self, rng: &mut ScriptedEntropy) -> WrappedKey {
        let mode = WrapMode::Phone {
            binding: &self.binding,
            binding_id: self.bid,
            slot_id: self.sid,
        };
        seal_wrap(
            mode,
            &self.kp.pk,
            &self.sender_sk,
            &self.sender_pk,
            &self.header,
            &self.transcript,
            &self.mk,
            rng,
        )
        .unwrap()
    }

    fn open(&self) -> Result<MasterKey, WrapOpenError> {
        let mode = WrapMode::Phone {
            binding: &self.binding,
            binding_id: self.bid,
            slot_id: self.sid,
        };
        open_wrap(
            mode,
            &self.kp.sk,
            &self.sender_pk,
            &self.header,
            &self.transcript,
            &self.wrapped.enc,
            &self.wrapped.ct,
        )
    }

    fn open_with_sk(&self, sk: &KemPrivateKey) -> Result<MasterKey, WrapOpenError> {
        let mode = WrapMode::Phone {
            binding: &self.binding,
            binding_id: self.bid,
            slot_id: self.sid,
        };
        open_wrap(
            mode,
            sk,
            &self.sender_pk,
            &self.header,
            &self.transcript,
            &self.wrapped.enc,
            &self.wrapped.ct,
        )
    }
}

fn seal_desktop(
    kp: &SlotKeyPair,
    sender_sk: &SenderSk,
    sender_pk: &[u8; POINT_LEN],
    mk: &MasterKey,
    rng: &mut ScriptedEntropy,
) -> Result<WrappedKey, WrapSealError> {
    seal_wrap(
        WrapMode::Desktop,
        &kp.pk,
        sender_sk,
        sender_pk,
        &[0x01; HEADER_LEN],
        &[0x02; 32],
        mk,
        rng,
    )
}

#[test]
fn desktop_auth_wrap_round_trips_and_wipes_decoded_recipient_pk() {
    let mut rng = ScriptedEntropy::new();
    let (sender_sk, sender_pk) = derive_sender_keypair(&mut rng).expect("sender");
    let kp = derive_slot_keypair(&fixture_seed(0x11));
    let mk = fixture_mk(0x42);

    test_hooks::clear();
    let wrapped = seal_desktop(&kp, &sender_sk, &sender_pk, &mk, &mut rng).expect("desktop seal");
    assert!(test_hooks::take()
        .iter()
        .any(|e| e.kind == "RecipientPk" && e.len > 0 && e.all_zero));
    assert_eq!(rng.log().last(), Some(&(Draw::WrapEphemeral, 32)));

    let opened = open_wrap(
        WrapMode::Desktop,
        &kp.sk,
        &sender_pk,
        &[0x01; HEADER_LEN],
        &[0x02; 32],
        &wrapped.enc,
        &wrapped.ct,
    )
    .expect("desktop open");
    assert!(bool::from(opened.ct_eq(&mk)));
}

#[test]
fn phone_auth_psk_wrap_round_trips_and_rejects_key_mismatches() {
    let mut rng = ScriptedEntropy::new();
    let mut c = PhoneWrapCtx::new(&mut rng);
    let _ = &c.sender_sk;
    assert!(bool::from(c.open().expect("phone open").ct_eq(&c.mk)));

    let other_kp = derive_slot_keypair(&fixture_seed(0x33));
    assert_eq!(c.open_with_sk(&other_kp.sk).unwrap_err(), WrapOpenError);

    let orig_b = std::mem::replace(&mut c.binding, fixture_binding(0xbb));
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
    c.binding = orig_b;

    let orig_bid = std::mem::replace(&mut c.bid, BindingId::new([0x11; 16]));
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
    c.bid = orig_bid;

    let orig_sid = std::mem::replace(&mut c.sid, SlotId::new([0x21; 16]));
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
    c.sid = orig_sid;

    c.sender_pk = derive_sender_keypair(&mut rng).unwrap().1;
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
}

#[test]
fn phone_auth_psk_wrap_rejects_aad_and_ciphertext_mismatches() {
    let mut rng = ScriptedEntropy::new();
    let mut c = PhoneWrapCtx::new(&mut rng);

    c.header[87] ^= 1;
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
    c.header[87] ^= 1;

    c.transcript[0] ^= 1;
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
    c.transcript[0] ^= 1;

    c.wrapped.ct[47] ^= 1;
    assert_eq!(c.open().unwrap_err(), WrapOpenError);
}

#[test]
fn seal_fails_closed_on_entropy_error_and_draws_fresh_ephemeral_each_time() {
    let mut rng = ScriptedEntropy::new();
    let (sender_sk, sender_pk) = derive_sender_keypair(&mut rng).expect("sender");
    let kp = derive_slot_keypair(&fixture_seed(0x44));
    let mk = fixture_mk(0x12);

    let w1 = seal_desktop(&kp, &sender_sk, &sender_pk, &mk, &mut rng).expect("first seal");
    let w2 = seal_desktop(&kp, &sender_sk, &sender_pk, &mk, &mut rng).expect("second seal");
    assert_ne!(w1.enc, w2.enc);
    assert_ne!(w1.ct, w2.ct);

    rng.fail_next();
    assert_eq!(
        seal_desktop(&kp, &sender_sk, &sender_pk, &mk, &mut rng),
        Err(WrapSealError::Entropy(EntropyError))
    );
    assert_eq!(
        WrapOpenError.to_string(),
        "the factors are wrong or the file is damaged"
    );
}
