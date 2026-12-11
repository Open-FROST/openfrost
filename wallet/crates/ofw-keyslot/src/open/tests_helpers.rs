use crate::derive::{
    bind_message, derive_sender_keypair, derive_slot_keypair, factor_message, slot_seed,
    slot_transcript,
};
use crate::fakes::{FakeWorld, ScriptedEntropy};
use crate::format::{
    FactorEntry, FactorKind, FactorParams, Header, Keyring, PasswordParams, Platform, SlotRecord,
    WRAP_CT_LEN,
};
use crate::keys::{
    BindingAnswer, BindingId, FactorOutput, MasterKey, RecipientPk, Salt, SenderSk, SlotId,
    StoreId, POINT_LEN,
};
use crate::password::{derive_password_output, Password};
use crate::platform::{binding_alias, factor_alias, KeyRole, Keystore};
use crate::slot_set::{seal_slot_set, OpenedSlotSet, SlotSetEntry};
use crate::wrap::{seal_wrap, WrapMode};

fn make_mk(fill: u8) -> MasterKey {
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut().fill(fill);
    mk
}

fn wrap_mode<'a>(
    header: &Header,
    slot_id: SlotId,
    binding: Option<&'a BindingAnswer>,
) -> WrapMode<'a> {
    match binding {
        Some(binding) => WrapMode::Phone {
            binding,
            binding_id: header.binding_id,
            slot_id,
        },
        None => WrapMode::Desktop,
    }
}

struct BuildParts<'a> {
    header: Header,
    slot: SlotRecord,
    sender_sk: SenderSk,
    mk: &'a MasterKey,
}

fn empty_slot(id: SlotId, entries: Vec<FactorEntry>) -> SlotRecord {
    SlotRecord {
        id,
        entries,
        enc: [0; POINT_LEN],
        ct: [0; WRAP_CT_LEN],
    }
}

fn seal_slot_wrap(
    p: &BuildParts<'_>,
    tr: &[u8; 32],
    pk: &RecipientPk,
    binding: Option<&BindingAnswer>,
    rng: &mut ScriptedEntropy,
) -> ([u8; POINT_LEN], [u8; WRAP_CT_LEN]) {
    let mode = wrap_mode(&p.header, p.slot.id, binding);
    let w = seal_wrap(
        mode,
        pk,
        &p.sender_sk,
        &p.header.sender_pk,
        &p.header.bytes(),
        tr,
        p.mk,
        rng,
    )
    .expect("wrap");
    (w.enc, w.ct)
}

fn seal_and_parse(
    mut p: BuildParts<'_>,
    outputs: &[FactorOutput],
    binding: Option<&BindingAnswer>,
    rng: &mut ScriptedEntropy,
) -> Keyring {
    let tr = slot_transcript(&p.header.static_bytes(), &p.slot.description());
    let kp = derive_slot_keypair(&slot_seed(&tr, outputs));
    (p.slot.enc, p.slot.ct) = seal_slot_wrap(&p, &tr, &kp.pk, binding, rng);
    let slot = SlotSetEntry {
        slot_id: p.slot.id,
        transcript: tr,
        recipient_pk: kp.pk,
    };
    let set = OpenedSlotSet {
        sender_sk: p.sender_sk,
        slots: vec![slot],
    };
    let sealed = seal_slot_set(&p.header, &set, p.mk, rng).expect("slot set");
    let plat = p.header.platform;
    let bytes = Keyring::from_parts(p.header, vec![p.slot], sealed).to_bytes();
    Keyring::parse(&bytes, plat).expect("valid keyring")
}

fn hw_out(
    ks: &mut dyn Keystore,
    store_id: StoreId,
    slot_id: SlotId,
    kind: FactorKind,
    salt: Salt,
) -> FactorOutput {
    let alias = factor_alias(slot_id, kind, salt);
    let mut out = FactorOutput::zeroed();
    let msg = factor_message(store_id, slot_id, kind, salt);
    ks.answer(&alias, &msg, out.as_mut_bytes()).unwrap();
    out
}

fn phone_entries(salts: (Salt, Salt, Salt)) -> Vec<FactorEntry> {
    vec![
        FactorEntry {
            kind: FactorKind::PhonePin,
            salt: salts.0,
            params: FactorParams::None,
        },
        FactorEntry {
            kind: FactorKind::Fingerprint,
            salt: salts.1,
            params: FactorParams::None,
        },
        FactorEntry {
            kind: FactorKind::Password,
            salt: salts.2,
            params: FactorParams::Password(PasswordParams::PINNED),
        },
    ]
}

fn seed_phone_aliases(world: &FakeWorld, bid: BindingId, sid: SlotId, pin_s: Salt, fp_s: Salt) {
    world.insert_alias(&binding_alias(bid), KeyRole::Binding);
    world.insert_alias(
        &factor_alias(sid, FactorKind::PhonePin, pin_s),
        KeyRole::PhonePin,
    );
    world.insert_alias(
        &factor_alias(sid, FactorKind::Fingerprint, fp_s),
        KeyRole::Fingerprint,
    );
}

fn phone_outputs_and_binding(
    world: &FakeWorld,
    hdr: &Header,
    sid: SlotId,
    salts: (Salt, Salt, Salt),
    password: &Password,
) -> ([FactorOutput; 3], BindingAnswer) {
    seed_phone_aliases(world, hdr.binding_id, sid, salts.0, salts.1);
    let (_, mut ks, _, _) = world.handles();
    let outputs = [
        hw_out(&mut ks, hdr.store_id, sid, FactorKind::PhonePin, salts.0),
        hw_out(&mut ks, hdr.store_id, sid, FactorKind::Fingerprint, salts.1),
        derive_password_output(password, salts.2, PasswordParams::PINNED).unwrap(),
    ];
    let mut binding = BindingAnswer::zeroed();
    let msg = bind_message(hdr.store_id, hdr.binding_id, sid);
    ks.answer(&binding_alias(hdr.binding_id), &msg, binding.as_mut_bytes())
        .unwrap();
    (outputs, binding)
}

fn phone_header(sender_pk: [u8; POINT_LEN]) -> Header {
    Header {
        platform: Platform::Phone,
        store_id: StoreId::new([0x11; 16]),
        sender_pk,
        generation: 2,
        state_gen: 2,
        binding_id: BindingId::new([0x22; 16]),
        slot_count: 1,
    }
}

fn desktop_header(sender_pk: [u8; POINT_LEN], generation: u64) -> Header {
    Header {
        platform: Platform::Desktop,
        store_id: StoreId::new([0x99; 16]),
        sender_pk,
        generation,
        state_gen: 1,
        binding_id: BindingId::ZERO,
        slot_count: 1,
    }
}

pub(super) fn build_phone_keyring(
    world: &FakeWorld,
    rng: &mut ScriptedEntropy,
    password: &Password,
) -> (Keyring, SlotId, MasterKey) {
    let (sender_sk, sender_pk) = derive_sender_keypair(rng).expect("sender");
    let slot_id = SlotId::new([0x33; 16]);
    let salts = (
        Salt::new([0x44; 32]),
        Salt::new([0x55; 32]),
        Salt::new([0x66; 32]),
    );
    let header = phone_header(sender_pk);
    let slot = empty_slot(slot_id, phone_entries(salts));
    let (outputs, binding) = phone_outputs_and_binding(world, &header, slot_id, salts, password);
    let mk = make_mk(0x7a);
    let parts = BuildParts {
        header,
        slot,
        sender_sk,
        mk: &mk,
    };
    let kr = seal_and_parse(parts, &outputs, Some(&binding), rng);
    let raw = kr.to_bytes();
    let mut inner = world.0.borrow_mut();
    inner.volatile_keyring = Some(raw.clone());
    inner.durable_keyring = Some(raw);
    drop(inner);
    (kr, slot_id, mk)
}

pub(super) fn build_desktop_keyring(
    rng: &mut ScriptedEntropy,
    password: &Password,
    generation: u64,
) -> (Keyring, SlotId, MasterKey) {
    let (sender_sk, sender_pk) = derive_sender_keypair(rng).expect("sender");
    let (slot_id, pwd_salt) = (SlotId::new([0x88; 16]), Salt::new([0x77; 32]));
    let header = desktop_header(sender_pk, generation);
    let entry = FactorEntry {
        kind: FactorKind::Password,
        salt: pwd_salt,
        params: FactorParams::Password(PasswordParams::PINNED),
    };
    let slot = empty_slot(slot_id, vec![entry]);
    let out_pwd = derive_password_output(password, pwd_salt, PasswordParams::PINNED).unwrap();
    let mk = make_mk(0x55);
    let parts = BuildParts {
        header,
        slot,
        sender_sk,
        mk: &mk,
    };
    (seal_and_parse(parts, &[out_pwd], None, rng), slot_id, mk)
}

std::thread_local! {
    static REAUTH_DROPS: std::cell::RefCell<Vec<ofw_secret::DropHook>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static OPEN_DROPS: std::cell::RefCell<Vec<ofw_secret::DropHook>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn record_reauth_drops(store: &mut crate::store::Store) {
    let hooks = store.record_secret_drops();
    REAUTH_DROPS.with(|slot| *slot.borrow_mut() = hooks);
}

pub(crate) fn take_reauth_drop_hooks() -> Vec<ofw_secret::DropHook> {
    REAUTH_DROPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

pub(super) fn record_open_drops(store: &mut crate::store::Store) {
    let hooks = store.record_secret_drops();
    OPEN_DROPS.with(|slot| *slot.borrow_mut() = hooks);
}

pub(crate) fn take_open_drop_hooks() -> Vec<ofw_secret::DropHook> {
    OPEN_DROPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}
