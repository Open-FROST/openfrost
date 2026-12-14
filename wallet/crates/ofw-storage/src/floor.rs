//! Desktop [`ofw_keyslot::VersionFloor`] implementation backed by a [`KeychainBackend`].

#![forbid(unsafe_code)]

use std::sync::Mutex;

use ofw_keyslot::{FloorError, StoreId, VersionFloor};

use crate::keychain::{floor_account, KeychainBackend, KeychainDomain};
use crate::KeychainError;

/// Exact byte length of a stored little-endian `u64` version floor.
const FLOOR_BYTES: usize = 8;

/// Serializes in-process read-compare-set floor updates across concurrent handles.
static FLOOR_RAISE_LOCK: Mutex<()> = Mutex::new(());

/// Writes of one raise before the raise fails closed. Each write after the first answers a write
/// of a lower floor by another process.
const MAX_FLOOR_WRITES: usize = 3;

/// Adapts any [`KeychainBackend`] to [`ofw_keyslot::VersionFloor`] with monotone `max` updates.
///
/// In-process raises serialize through a process-wide mutex. Two processes that open copies of one
/// store in different directories hold different directory locks, so their raises can interleave.
/// Each raise therefore reads the floor back and writes the floor again while the value is lower.
pub struct KeychainFloor<'a> {
    backend: &'a mut dyn KeychainBackend,
}

impl<'a> KeychainFloor<'a> {
    /// Wraps `backend` as a desktop version-floor store.
    pub fn new(backend: &'a mut dyn KeychainBackend) -> Self {
        Self { backend }
    }
}

fn map_floor_err(err: KeychainError) -> FloorError {
    match err {
        KeychainError::Unavailable | KeychainError::AuthFailed => FloorError::Unavailable,
        _ => FloorError::Io,
    }
}

impl VersionFloor for KeychainFloor<'_> {
    fn read(&mut self, store: &StoreId) -> Result<Option<u64>, FloorError> {
        let account = floor_account(*store);
        let secret = match self.backend.get(KeychainDomain::VersionFloor, &account) {
            Ok(Some(secret)) => secret,
            Ok(None) | Err(KeychainError::InvalidData) => return Ok(None),
            Err(err) => return Err(map_floor_err(err)),
        };
        let Ok(raw): Result<[u8; FLOOR_BYTES], _> = secret.as_bytes().try_into() else {
            return Ok(None);
        };
        Ok(Some(u64::from_le_bytes(raw)))
    }

    /// Raises the floor to `generation`, reads the floor back and repeats while the stored value
    /// is lower. A floor that stays low after [`MAX_FLOOR_WRITES`] writes fails the raise.
    fn raise(&mut self, store: &StoreId, generation: u64) -> Result<(), FloorError> {
        let _guard = FLOOR_RAISE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let account = floor_account(*store);
        for _ in 0..MAX_FLOOR_WRITES {
            if self
                .read(store)?
                .is_some_and(|current| current >= generation)
            {
                return Ok(());
            }
            let value = generation.to_le_bytes();
            (self
                .backend
                .set(KeychainDomain::VersionFloor, &account, &value))
            .map_err(map_floor_err)?;
        }
        match self.read(store)? {
            Some(current) if current >= generation => Ok(()),
            _ => Err(FloorError::Io),
        }
    }
}

#[cfg(test)]
mod tests {
    use ofw_keyslot::{FloorError, SlotId, StoreId, VersionFloor};

    use super::KeychainFloor;
    use crate::keychain::{
        floor_account, pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain, NoKeychain,
        MAX_KEYCHAIN_ITEM_BYTES,
    };
    use crate::KeychainError;

    #[test]
    fn memory_keychain_crud_and_overwrite_wipe() {
        let mut kc = MemoryKeychain::new();
        let dom = KeychainDomain::UnlockSecret;
        kc.set(dom, "acct-b", b"secret-canary").unwrap();
        let hook = kc.secret_mut(dom, "acct-b").unwrap().record_on_drop();
        kc.set(dom, "acct-b", b"updated").unwrap();
        let snap = hook.lock().unwrap().take().expect("overwritten wiped");
        assert_eq!(snap.bytes, vec![0u8; b"secret-canary".len()]);

        kc.set(dom, "acct-a", b"other").unwrap();
        assert_eq!(kc.list_accounts(dom).unwrap(), vec!["acct-a", "acct-b"]);
        let dbg = format!("{kc:?}");
        assert!(!dbg.contains("updated") && !dbg.contains("acct-b"));
        let got = kc.get(dom, "acct-b").unwrap().unwrap();
        assert_eq!(got.as_bytes(), b"updated");
        kc.delete(dom, "acct-b").unwrap();
        kc.delete(dom, "missing").unwrap();
        assert!(kc.get(dom, "acct-b").unwrap().is_none());
    }

    #[test]
    fn keychain_validation_no_keychain_and_prefixes() {
        let mut kc = MemoryKeychain::new();
        let dom = KeychainDomain::UnlockSecret;
        assert_eq!(kc.set(dom, "", b"x"), Err(KeychainError::InvalidInput));
        assert_eq!(kc.set(dom, "a\0b", b"x"), Err(KeychainError::InvalidInput));
        let big = vec![1u8; MAX_KEYCHAIN_ITEM_BYTES + 1];
        assert_eq!(kc.set(dom, "ok", &big), Err(KeychainError::InvalidInput));

        let mut none = NoKeychain;
        assert!(!none.supports_floor());
        assert_eq!(none.get(dom, "a").unwrap_err(), KeychainError::Unavailable);
        assert_eq!(none.set(dom, "a", b"x"), Err(KeychainError::Unavailable));
        assert_eq!(none.delete(dom, "a"), Err(KeychainError::Unavailable));
        assert_eq!(none.list_accounts(dom), Err(KeychainError::Unavailable));

        let store = StoreId::new([0x11; 16]);
        let pw = pwslot_account(store, SlotId::new([0x22; 16]));
        assert!(pw.starts_with("pwslot.") && !pw.starts_with("ks."));
        assert!(floor_account(store).starts_with("floor."));
    }

    struct FailKeychain(KeychainError);

    impl KeychainBackend for FailKeychain {
        fn get(
            &self,
            _: KeychainDomain,
            _: &str,
        ) -> Result<Option<ofw_secret::Secret>, KeychainError> {
            Err(self.0)
        }
        fn set(&mut self, _: KeychainDomain, _: &str, _: &[u8]) -> Result<(), KeychainError> {
            Err(self.0)
        }
        fn delete(&mut self, _: KeychainDomain, _: &str) -> Result<(), KeychainError> {
            Err(self.0)
        }
        fn contains(&self, _: KeychainDomain, _: &str) -> Result<bool, KeychainError> {
            Err(self.0)
        }
        fn list_accounts(&self, _: KeychainDomain) -> Result<Vec<String>, KeychainError> {
            Err(self.0)
        }
    }

    #[test]
    fn floor_is_monotone_and_treats_bad_length_as_missing() {
        let store = StoreId::new([0xAB; 16]);
        let mut kc = MemoryKeychain::new();
        let mut floor = KeychainFloor::new(&mut kc);
        assert_eq!(floor.read(&store), Ok(None));

        floor.raise(&store, 5).expect("initial raise");
        assert_eq!(floor.read(&store), Ok(Some(5)));

        floor.raise(&store, 3).expect("lower is no-op");
        assert_eq!(floor.read(&store), Ok(Some(5)));

        floor.raise(&store, 8).expect("higher advances");
        assert_eq!(floor.read(&store), Ok(Some(8)));

        kc.set(
            KeychainDomain::VersionFloor,
            &floor_account(store),
            b"short",
        )
        .unwrap();
        let mut floor = KeychainFloor::new(&mut kc);
        assert_eq!(floor.read(&store), Ok(None));
        floor.raise(&store, 9).expect("repairs corrupt length");
        assert_eq!(floor.read(&store), Ok(Some(9)));
    }

    /// Lowers the floor right after each of the first `races` floor writes. A second process
    /// with an older copy of the store does the same when its raise interleaves.
    struct RacingKeychain {
        inner: MemoryKeychain,
        races: usize,
        sets: usize,
    }

    impl KeychainBackend for RacingKeychain {
        fn get(
            &self,
            domain: KeychainDomain,
            account: &str,
        ) -> Result<Option<ofw_secret::Secret>, KeychainError> {
            self.inner.get(domain, account)
        }
        fn set(&mut self, d: KeychainDomain, acct: &str, val: &[u8]) -> Result<(), KeychainError> {
            self.sets += 1;
            self.inner.set(d, acct, val)?;
            let raised = u64::from_le_bytes(val.try_into().unwrap());
            if self.sets <= self.races {
                self.inner.set(d, acct, &(raised - 1).to_le_bytes())?;
            }
            Ok(())
        }
        fn delete(&mut self, d: KeychainDomain, acct: &str) -> Result<(), KeychainError> {
            self.inner.delete(d, acct)
        }
        fn contains(&self, d: KeychainDomain, acct: &str) -> Result<bool, KeychainError> {
            self.inner.contains(d, acct)
        }
        fn list_accounts(&self, d: KeychainDomain) -> Result<Vec<String>, KeychainError> {
            self.inner.list_accounts(d)
        }
    }

    #[test]
    fn a_raise_that_another_process_undoes_raises_the_floor_again() {
        let store = StoreId::new([0xEF; 16]);
        let mut kc = RacingKeychain {
            inner: MemoryKeychain::new(),
            races: 1,
            sets: 0,
        };
        KeychainFloor::new(&mut kc).raise(&store, 7).unwrap();
        assert_eq!(KeychainFloor::new(&mut kc).read(&store), Ok(Some(7)));
        assert_eq!(kc.sets, 2);
        kc.races = usize::MAX;
        let endless = KeychainFloor::new(&mut kc).raise(&store, 9);
        assert_eq!(endless, Err(FloorError::Io));
    }

    #[test]
    fn floor_maps_keychain_errors_conservatively() {
        let store = StoreId::new([0xCD; 16]);
        let mut none = NoKeychain;
        assert_eq!(
            KeychainFloor::new(&mut none).read(&store),
            Err(FloorError::Unavailable)
        );

        let mut locked = FailKeychain(KeychainError::AuthFailed);
        assert_eq!(
            KeychainFloor::new(&mut locked).read(&store),
            Err(FloorError::Unavailable)
        );

        let mut bad_data = FailKeychain(KeychainError::InvalidData);
        assert_eq!(KeychainFloor::new(&mut bad_data).read(&store), Ok(None));

        let mut os_err = FailKeychain(KeychainError::OsError(-50));
        assert_eq!(
            KeychainFloor::new(&mut os_err).raise(&store, 1),
            Err(FloorError::Io)
        );
    }
}
