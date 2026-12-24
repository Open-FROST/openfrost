//! HPKE single-shot wraps sealing the master key to each slot (design 24).

#[cfg(test)]
mod tests;

use core::fmt;
use hpke::aead::{AeadTag, ChaCha20Poly1305 as HpkeAead};
use hpke::kdf::HkdfSha256 as HpkeKdf;
use hpke::kem::{DhP256HkdfSha256 as HpkeKem, Kem};
use hpke::{
    single_shot_open_in_place_detached, single_shot_seal_in_place_detached, Deserializable,
    OpModeR, OpModeS, PskBundle, Serializable,
};
use ofw_secret::Secret;

use crate::derive::{
    psk_id, KemPrivateKey, KemPublicKey, LABEL_SEP, L_WRAP, PSK_ID_LEN, TRANSCRIPT_LEN,
};
use crate::entropy::{Entropy, EntropyError, EphemeralRng};
use crate::format::{HEADER_LEN, WRAP_CT_LEN};
use crate::keys::{
    BindingAnswer, BindingId, MasterKey, RecipientPk, SenderSk, SlotId, KEY_LEN, POINT_LEN,
};
use crate::wipe::Wiped;

/// Byte length of the ChaCha20-Poly1305 authentication tag.
const TAG_LEN: usize = 16;

/// Byte length of HPKE `aad` (`H || T_i`).
const WRAP_AAD_LEN: usize = HEADER_LEN + TRANSCRIPT_LEN;

/// Byte length of HPKE `info` (`L_wrap || 0x00`).
const WRAP_INFO_LEN: usize = L_WRAP.len() + LABEL_SEP.len();

/// HPKE suite aliases for DHKEM(P-256, HKDF-SHA256), HKDF-SHA256 and ChaCha20-Poly1305.
pub(crate) type SuiteAead = HpkeAead;
pub(crate) type SuiteKdf = HpkeKdf;
pub(crate) type SuiteKem = HpkeKem;

/// Platform-specific HPKE authentication inputs preventing mismatched modes at compile time.
pub(crate) enum WrapMode<'a> {
    /// Signer mode (`mode_auth_psk`) with the chip-binding answer as PSK.
    Bound {
        binding: &'a BindingAnswer,
        binding_id: BindingId,
        slot_id: SlotId,
    },
    /// Desktop mode (`mode_auth`) with no PSK.
    Desktop,
}

/// Output of sealing one slot's wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WrappedKey {
    pub(crate) enc: [u8; POINT_LEN],
    pub(crate) ct: [u8; WRAP_CT_LEN],
}

/// Error while sealing a wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WrapSealError {
    Entropy(EntropyError),
    InvalidKey,
    SealFailed,
}

/// Single opaque error when opening a slot wrap fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WrapOpenError;

impl fmt::Display for WrapOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the factors are wrong or the file is damaged")
    }
}

impl std::error::Error for WrapOpenError {}

/// Raw HPKE PSK inputs shared by keyslot wraps and RFC 9180 vectors.
pub(crate) enum RawPsk<'a> {
    None,
    Psk { psk: &'a [u8], psk_id: &'a [u8] },
}

fn wrap_info() -> [u8; WRAP_INFO_LEN] {
    let mut info = [0u8; WRAP_INFO_LEN];
    info[..L_WRAP.len()].copy_from_slice(L_WRAP);
    info[L_WRAP.len()] = LABEL_SEP[0];
    info
}

fn wrap_aad(header: &[u8; HEADER_LEN], transcript: &[u8; TRANSCRIPT_LEN]) -> [u8; WRAP_AAD_LEN] {
    let mut aad = [0u8; WRAP_AAD_LEN];
    aad[..HEADER_LEN].copy_from_slice(header);
    aad[HEADER_LEN..].copy_from_slice(transcript);
    aad
}

fn mode_psk<'a>(mode: WrapMode<'a>, pid_buf: &'a mut [u8; PSK_ID_LEN]) -> RawPsk<'a> {
    match mode {
        WrapMode::Desktop => RawPsk::None,
        WrapMode::Bound {
            binding,
            binding_id,
            slot_id,
        } => {
            *pid_buf = psk_id(binding_id, slot_id);
            RawPsk::Psk {
                psk: binding.bytes(),
                psk_id: pid_buf,
            }
        }
    }
}

/// Seals `master_key` to `recipient_pk` under `mode`, `header` and `transcript`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn seal_wrap(
    mode: WrapMode<'_>,
    recipient_pk: &RecipientPk,
    sender_sk: &SenderSk,
    sender_pk: &[u8; POINT_LEN],
    header: &[u8; HEADER_LEN],
    transcript: &[u8; TRANSCRIPT_LEN],
    master_key: &MasterKey,
    rng: &mut dyn Entropy,
) -> Result<WrappedKey, WrapSealError> {
    let (info, aad) = (wrap_info(), wrap_aad(header, transcript));
    // Copy the master key into a fresh wiping buffer before sealing in place.
    let mut buf = copy_to_wiping_buf(master_key);
    let mut pid_buf = [0u8; PSK_ID_LEN];
    let psk = mode_psk(mode, &mut pid_buf);
    let (enc, tag) = hpke_seal_in_place(
        psk,
        recipient_pk.bytes(),
        sender_sk.bytes(),
        sender_pk,
        &info,
        &aad,
        buf.as_mut_bytes(),
        rng,
    )?;
    Ok(WrappedKey {
        enc,
        ct: join_ct_tag(buf.as_bytes(), &tag),
    })
}

fn copy_to_wiping_buf(master_key: &MasterKey) -> Secret {
    let mut buf = Secret::zeroed(KEY_LEN);
    buf.as_mut_bytes().copy_from_slice(master_key.bytes());
    buf
}

fn join_ct_tag(ct_body: &[u8], tag: &[u8; TAG_LEN]) -> [u8; WRAP_CT_LEN] {
    let mut ct = [0u8; WRAP_CT_LEN];
    ct[..KEY_LEN].copy_from_slice(ct_body);
    ct[KEY_LEN..].copy_from_slice(tag);
    ct
}

/// Opens a wrapped master key using the slot's private key `sk_r`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_wrap(
    mode: WrapMode<'_>,
    sk_r: &KemPrivateKey,
    sender_pk: &[u8; POINT_LEN],
    header: &[u8; HEADER_LEN],
    transcript: &[u8; TRANSCRIPT_LEN],
    enc: &[u8; POINT_LEN],
    ct: &[u8; WRAP_CT_LEN],
) -> Result<MasterKey, WrapOpenError> {
    let (info, aad) = (wrap_info(), wrap_aad(header, transcript));
    // Allocate the wiping MasterKey before decryption so failures wipe partial output.
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut().copy_from_slice(&ct[..KEY_LEN]);
    let mut pid_buf = [0u8; PSK_ID_LEN];
    let psk = mode_psk(mode, &mut pid_buf);
    hpke_open_in_place(
        psk,
        sk_r,
        sender_pk,
        enc,
        &info,
        &aad,
        mk.bytes_mut(),
        &ct[KEY_LEN..],
    )?;
    Ok(mk)
}

/// Seals arbitrary `buf` in place with HPKE Auth or AuthPSK, drawing one ephemeral IKM.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hpke_seal_in_place(
    psk: RawPsk<'_>,
    recipient_pk_bytes: &[u8],
    sender_sk_bytes: &[u8],
    sender_pk_bytes: &[u8],
    info: &[u8],
    aad: &[u8],
    buf: &mut [u8],
    rng: &mut dyn Entropy,
) -> Result<([u8; POINT_LEN], [u8; TAG_LEN]), WrapSealError> {
    let mut eph_rng = EphemeralRng::draw(rng).map_err(WrapSealError::Entropy)?;
    let mut pk_r_guard = Wiped::new("RecipientPk");
    let pk_r = pk_r_guard
        .put(KemPublicKey::from_bytes(recipient_pk_bytes).map_err(|_| WrapSealError::InvalidKey)?);
    let op_mode = decode_sender_op_mode(sender_sk_bytes, sender_pk_bytes, psk)?;
    let (encapped, tag) = single_shot_seal_in_place_detached::<SuiteAead, SuiteKdf, SuiteKem, _>(
        &op_mode,
        pk_r,
        info,
        buf,
        aad,
        &mut eph_rng,
    )
    .map_err(|_| WrapSealError::SealFailed)?;
    Ok(encode_seal_output(&encapped, &tag))
}

#[inline(always)]
fn decode_sender_op_mode<'a>(
    sender_sk_bytes: &[u8],
    sender_pk_bytes: &[u8],
    psk: RawPsk<'a>,
) -> Result<OpModeS<'a, SuiteKem>, WrapSealError> {
    let sk_s = KemPrivateKey::from_bytes(sender_sk_bytes).map_err(|_| WrapSealError::InvalidKey)?;
    let pk_s = KemPublicKey::from_bytes(sender_pk_bytes).map_err(|_| WrapSealError::InvalidKey)?;
    build_op_mode_s(sk_s, pk_s, psk)
}

fn encode_seal_output(
    encapped: &<SuiteKem as Kem>::EncappedKey,
    tag: &AeadTag<SuiteAead>,
) -> ([u8; POINT_LEN], [u8; TAG_LEN]) {
    let mut enc = [0u8; POINT_LEN];
    encapped.write_exact(&mut enc);
    let mut tag_out = [0u8; TAG_LEN];
    tag.write_exact(&mut tag_out);
    (enc, tag_out)
}

#[inline(always)]
fn build_op_mode_s<'a>(
    sk_s: KemPrivateKey,
    pk_s: KemPublicKey,
    psk: RawPsk<'a>,
) -> Result<OpModeS<'a, SuiteKem>, WrapSealError> {
    match psk {
        RawPsk::None => Ok(OpModeS::Auth((sk_s, pk_s))),
        RawPsk::Psk { psk, psk_id } => {
            let bundle = PskBundle::new(psk, psk_id).map_err(|_| WrapSealError::InvalidKey)?;
            Ok(OpModeS::AuthPsk((sk_s, pk_s), bundle))
        }
    }
}

/// Opens arbitrary `buf` in place with HPKE Auth or AuthPSK.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hpke_open_in_place(
    psk: RawPsk<'_>,
    sk_r: &KemPrivateKey,
    sender_pk_bytes: &[u8],
    enc_bytes: &[u8],
    info: &[u8],
    aad: &[u8],
    buf: &mut [u8],
    tag_bytes: &[u8],
) -> Result<(), WrapOpenError> {
    let pk_s = KemPublicKey::from_bytes(sender_pk_bytes).map_err(|_| WrapOpenError)?;
    let encapped =
        <SuiteKem as Kem>::EncappedKey::from_bytes(enc_bytes).map_err(|_| WrapOpenError)?;
    let tag = AeadTag::<SuiteAead>::from_bytes(tag_bytes).map_err(|_| WrapOpenError)?;
    let op_mode = match psk {
        RawPsk::None => OpModeR::Auth(pk_s),
        RawPsk::Psk { psk, psk_id } => {
            let bundle = PskBundle::new(psk, psk_id).map_err(|_| WrapOpenError)?;
            OpModeR::AuthPsk(pk_s, bundle)
        }
    };
    single_shot_open_in_place_detached::<SuiteAead, SuiteKdf, SuiteKem>(
        &op_mode, sk_r, &encapped, info, buf, aad, &tag,
    )
    .map_err(|_| WrapOpenError)
}
