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
}

impl Devices {
    pub(crate) fn run<T>(&mut self, world: &FakeWorld, f: impl FnOnce(&mut Env<'_>) -> T) -> T {
        let (mut root, mut base, mut states, mut floor) = world.handles();
        let mut keys = HardwareKeystore {
            base: &mut base,
            enclave: Some(&mut self.chip),
            security_key: Some(&mut self.fido),
        };
        f(&mut Env {
            root: &mut root,
            keystore: &mut keys,
            states: &mut states,
            floor: Some(&mut floor),
        })
    }
}

fn public(sk: &SecretKey) -> Point {
    let mut guard = Wiped::new("test scalar");
    let pk = PublicKey::from_secret_scalar(guard.put(sk.to_nonzero_scalar()));
    pk.to_encoded_point(false).as_bytes().try_into().unwrap()
}

#[derive(Default)]
pub(crate) struct Chip {
    pub(crate) keys: BTreeMap<String, SecretKey>,
    pub(crate) peers: Vec<Point>,
    pub(crate) mismatch: bool,
    pub(crate) sticky: bool,
    pub(crate) short: bool,
    sequence: u8,
}

impl SecureEnclave for Chip {
    fn create(&mut self, tag: &str, role: EnclaveRole) -> Result<Point, KeyError> {
        match role {
            EnclaveRole::TouchId => assert!(tag.contains(".ks.")),
            #[cfg(feature = "mac-signer")]
            EnclaveRole::Binding => assert!(tag.starts_with("org.openfrost.signer.bind.")),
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
        assert_eq!(public(&self.keys[tag]), *pk);
        self.peers.push(*peer);
        let mut guard = Wiped::new("test scalar");
        let scalar = guard.put(self.keys[tag].to_nonzero_scalar());
        let peer = PublicKey::from_sec1_bytes(peer).unwrap();
        let z = diffie_hellman(&*scalar, peer.as_affine());
        out.copy_from_slice(z.raw_secret_bytes());
        Ok(out.len() - usize::from(self.short))
    }

    fn delete(&mut self, tag: &str, pk: &Point) -> Result<(), KeyError> {
        if self.public_key(tag)? != *pk {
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
    pub(crate) assertions: Vec<u8>,
    pub(crate) fixture: Option<ofw_secret::Secret>,
    pub(crate) oversize: bool,
    pub(crate) unstable: bool,
}

impl SecurityKey for Fido {
    fn create(&mut self, id: FactorId, require_uv: bool) -> Result<SecurityKeyParams, KeyError> {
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
