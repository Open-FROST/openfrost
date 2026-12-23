//! Deterministic fixtures. The chip uses RustCrypto for the same raw ECDH as the adapter.

use crate::{fakes::FakeWorld, keys::POINT_LEN, wipe::Wiped, *};
use p256::{ecdh::diffie_hellman, elliptic_curve::sec1::ToEncodedPoint, PublicKey, SecretKey};
use std::collections::BTreeMap;

pub(crate) const SECURITY: NewFactor<'static> = NewFactor::SecurityKey { require_uv: true };
pub(crate) const TOUCH: NewFactor<'static> = NewFactor::TouchId;
type Point = [u8; POINT_LEN];

#[derive(Default)]
pub(crate) struct Devices {
    pub(crate) chip: Chip,
    pub(crate) fido: Fido,
    /// Runs without a version floor backend.
    pub(crate) no_floor: bool,
    pub(crate) no_enclave: bool,
    pub(crate) no_security_key: bool,
}

impl Devices {
    pub(crate) fn run<T>(&mut self, world: &FakeWorld, f: impl FnOnce(&mut Env<'_>) -> T) -> T {
        self.chip.world = Some(world.clone());
        let (mut root, mut base, mut states, mut floor) = world.handles();
        let mut keys = HardwareKeystore {
            base: &mut base,
            enclave: (!self.no_enclave).then_some(&mut self.chip as &mut dyn SecureEnclave),
            security_key: (!self.no_security_key).then_some(&mut self.fido as &mut dyn SecurityKey),
        };
        f(&mut Env {
            root: &mut root,
            keystore: &mut keys,
            states: &mut states,
            floor: (!self.no_floor).then_some(&mut floor as &mut dyn VersionFloor),
        })
    }
}

fn public(sk: &SecretKey) -> Point {
    let mut guard = Wiped::new("test scalar");
    #[expect(
        clippy::disallowed_methods,
        reason = "the copy goes straight into a Wiped guard"
    )]
    let pk = PublicKey::from_secret_scalar(guard.put(sk.to_nonzero_scalar()));
    pk.to_encoded_point(false).as_bytes().try_into().unwrap()
}

#[derive(Default)]
pub(crate) struct Chip {
    pub(crate) keys: BTreeMap<String, SecretKey>,
    pub(crate) peers: Vec<Point>,
    pub(crate) create_calls: usize,
    pub(crate) delete_calls: Vec<String>,
    pub(crate) panic_delete_tag: Option<String>,
    pub(crate) fail_delete: bool,
    pub(crate) mismatch: bool,
    pub(crate) sticky: bool,
    pub(crate) short: bool,
    /// Puts another key under this tag while the next Touch ID prompt is on the screen.
    pub(crate) swap_during_prompt: Option<(String, SecretKey)>,
    /// Deletions of a key that a keyring on disk named at that moment.
    pub(crate) live_deletes: Vec<String>,
    /// Numbers every call together with the root's calls, for the crash and fault sweeps.
    world: Option<FakeWorld>,
    sequence: u8,
}

impl Chip {
    fn next_call(&self, op: &'static str) -> Result<(), KeyError> {
        let Some(world) = &self.world else {
            return Ok(());
        };
        let numbered = world.0.borrow_mut().next_call(op);
        numbered.map_err(|_| KeyError::Unavailable)
    }

    fn named_on_disk(&self, tag: &str) -> bool {
        let Some(world) = &self.world else {
            return false;
        };
        let inner = world.0.borrow();
        let disks = [&inner.volatile_keyring, &inner.durable_keyring];
        let mut keyrings = disks
            .into_iter()
            .flatten()
            .flat_map(|bytes| PLATFORMS.iter().map(|p| Keyring::parse(bytes, *p)))
            .flatten();
        keyrings.any(|keyring| crate::pending::live_enclave_tags(&keyring).contains(tag))
    }
}

const PLATFORMS: &[Platform] = &[
    Platform::Desktop,
    #[cfg(feature = "mac-signer")]
    Platform::MacSigner,
];

/// `<prefix><store32>.<slot32>.<salt16>`, all lowercase hex.
fn is_touch_id_tag(tag: &str) -> bool {
    let prefixes = [
        "org.openfrost.wallet.ks.",
        #[cfg(feature = "mac-signer")]
        "org.openfrost.signer.ks.",
    ];
    let ids = prefixes.iter().find_map(|prefix| tag.strip_prefix(prefix));
    let lens = ids.map(|ids| ids.split('.').map(hex_len).collect::<Vec<_>>());
    lens == Some(vec![Some(32), Some(32), Some(16)])
}

/// `org.openfrost.signer.bind.<binding32>`, all lowercase hex.
#[cfg(feature = "mac-signer")]
fn is_full_binding_tag(tag: &str) -> bool {
    let id = tag.strip_prefix("org.openfrost.signer.bind.");
    id.and_then(hex_len) == Some(32)
}

fn hex_len(text: &str) -> Option<usize> {
    let hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text.bytes().all(hex).then_some(text.len())
}

impl SecureEnclave for Chip {
    fn create(&mut self, tag: &str, role: EnclaveRole) -> Result<Point, KeyError> {
        self.create_calls += 1;
        self.next_call("enclave.create")?;
        match role {
            EnclaveRole::TouchId => assert!(is_touch_id_tag(tag), "{tag}"),
            #[cfg(feature = "mac-signer")]
            EnclaveRole::Binding => assert!(is_full_binding_tag(tag), "{tag}"),
        }
        if self.keys.contains_key(tag) {
            return Err(KeyError::Unavailable);
        }
        self.sequence += 1;
        let sk = SecretKey::from_slice(&[self.sequence; 32]).unwrap();
        let pk = public(&sk);
        self.keys.insert(tag.into(), sk);
        Ok(pk)
    }

    fn public_key(&mut self, tag: &str) -> Result<Point, KeyError> {
        self.next_call("enclave.public_key")?;
        if self.mismatch {
            return Ok(public(&SecretKey::from_slice(&[0x55; 32]).unwrap()));
        }
        self.keys.get(tag).map(public).ok_or(KeyError::NotFound)
    }

    fn agree(
        &mut self,
        tag: &str,
        pk: &Point,
        peer: &Point,
        out: &mut [u8],
    ) -> Result<usize, KeyError> {
        self.next_call("enclave.agree")?;
        assert_eq!(public(&self.keys[tag]), *pk);
        self.peers.push(*peer);
        let mut guard = Wiped::new("test scalar");
        #[expect(
            clippy::disallowed_methods,
            reason = "the copy goes straight into a Wiped guard"
        )]
        let scalar = guard.put(self.keys[tag].to_nonzero_scalar());
        let peer = PublicKey::from_sec1_bytes(peer).unwrap();
        let z = diffie_hellman(&*scalar, peer.as_affine());
        out.copy_from_slice(z.raw_secret_bytes());
        if is_touch_id_tag(tag) {
            self.keys.extend(self.swap_during_prompt.take());
        }
        Ok(out.len() - usize::from(self.short))
    }

    fn delete(&mut self, tag: &str, pk: &Point) -> Result<(), KeyError> {
        self.delete_calls.push(tag.to_string());
        if self.named_on_disk(tag) {
            self.live_deletes.push(tag.to_string());
        }
        self.next_call("enclave.delete")?;
        if self.panic_delete_tag.as_deref() == Some(tag) {
            panic!("enclave delete unwound");
        }
        if self.fail_delete {
            return Err(KeyError::Unavailable);
        }
        if self.keys.get(tag).map(public).ok_or(KeyError::NotFound)? != *pk {
            return Err(KeyError::Voided);
        }
        if !self.sticky {
            self.keys.remove(tag);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Fido {
    /// The first salt byte and UV setting of each created credential, in call order.
    pub(crate) created: Vec<(u8, bool)>,
    pub(crate) assertions: Vec<u8>,
    pub(crate) fixture: Option<ofw_secret::Secret>,
    pub(crate) oversize: bool,
    pub(crate) unstable: bool,
}

impl SecurityKey for Fido {
    fn create(&mut self, id: FactorId, require_uv: bool) -> Result<SecurityKeyParams, KeyError> {
        self.created.push((id.salt.as_bytes()[0], require_uv));
        let credential_id = if self.oversize {
            vec![1; MAX_FIDO_CRED_ID_LEN + 1]
        } else if self.fixture.is_some() {
            (0..64).collect()
        } else {
            id.salt.as_bytes().to_vec()
        };
        Ok(SecurityKeyParams {
            credential_id,
            uv: if require_uv { FidoUv::Pin } else { FidoUv::Off },
            aaguid: [0xee; 16],
            transports: TRANSPORT_USB,
            credential_pk: public(&SecretKey::from_slice(&[0x62; 32]).unwrap()),
        })
    }

    fn assertion(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
    ) -> Result<FactorOutput, KeyError> {
        if let Some(fixed) = &self.fixture {
            return Ok(FactorOutput::from_secret(ofw_secret::Secret::from_bytes(
                fixed.as_bytes(),
            )));
        }
        assert_eq!(params.credential_id, id.salt.as_bytes());
        self.assertions.push(id.salt.as_bytes()[0]);
        let mut out = FactorOutput::zeroed();
        out.as_mut_bytes().copy_from_slice(id.salt.as_bytes());
        if self.unstable && self.assertions.len() > 1 {
            out.as_mut_bytes()[0] ^= 1;
        }
        Ok(out)
    }
}
