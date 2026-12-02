use frostsnap_core::device_nonces::{NonceStreamSlot, SecretNonceSlot};
use frostsnap_core::nonce_stream::NonceStreamId;
use rand::{CryptoRng, RngCore};
use signer_core::prf::device_keypair;
use signer_core::storage::{Binding, OpenError, Record, StateDir};
use std::path::{Path, PathBuf};

const PASSWORD: &str = "correct horse";

fn new_state(parent: &tempfile::TempDir) -> (PathBuf, StateDir) {
    let path = parent.path().join("signer");
    let state = StateDir::create(&path, PASSWORD).unwrap();
    (path, state)
}

fn slot_value(marker: [u8; 32]) -> SecretNonceSlot {
    SecretNonceSlot {
        index: 7,
        nonce_stream_id: NonceStreamId([9; 16]),
        ratchet_prg_seed_material: marker,
        last_used: 3,
        signing_state: None,
    }
}

fn corrupt_file(result: Result<impl Sized, OpenError>) -> String {
    match result {
        Err(OpenError::Corrupt { file }) => file,
        Err(other) => panic!("expected Corrupt, got {other}"),
        Ok(_) => panic!("expected Corrupt, got a state dir"),
    }
}

/// Opens the state dir and loads its nonce slots, as a signer does at start.
fn open_fully(path: &Path) -> Result<(), OpenError> {
    let state = StateDir::open(path, PASSWORD)?;
    state.nonce_slots()?;
    Ok(())
}

#[test]
fn wrong_password_is_refused() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    let id = device_keypair(state.device_secret()).public_key();
    drop(state);

    assert!(matches!(
        StateDir::open(&path, "wrong horse"),
        Err(OpenError::WrongPassword)
    ));
    let reopened = StateDir::open(&path, PASSWORD).unwrap();
    assert_eq!(device_keypair(reopened.device_secret()).public_key(), id);
}

#[test]
fn creating_over_an_existing_state_dir_is_refused() {
    let parent = tempfile::tempdir().unwrap();
    let (path, _state) = new_state(&parent);
    assert!(StateDir::create(&path, PASSWORD).is_err());
}

#[test]
fn truncated_or_flipped_file_is_corrupt() {
    let parent = tempfile::tempdir().unwrap();
    let (path, mut state) = new_state(&parent);
    state.append(vec![Record::Name("Bob".into())]).unwrap();
    state.nonce_slots().unwrap()[0].write_slot(&slot_value([1; 32]));
    drop(state);
    let pristine = parent.path().join("pristine");
    copy_dir(&path, &pristine);

    for file in ["secret", "log", "nonce-0"] {
        for damage in [truncate as fn(&Path), flip_last_byte] {
            restore_dir(&pristine, &path);
            damage(&path.join(file));
            assert_eq!(corrupt_file(open_fully(&path)), file);
        }
    }
    restore_dir(&pristine, &path);
    truncate(&path.join("header"));
    assert_eq!(corrupt_file(StateDir::open(&path, PASSWORD)), "header");
}

#[test]
fn a_file_moved_onto_another_name_is_corrupt() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    let mut slots = state.nonce_slots().unwrap();
    slots[0].write_slot(&slot_value([1; 32]));
    slots[1].write_slot(&slot_value([2; 32]));
    drop((slots, state));

    std::fs::copy(path.join("nonce-1"), path.join("nonce-0")).unwrap();
    assert_eq!(corrupt_file(open_fully(&path)), "nonce-0");
}

#[test]
fn nonce_slot_survives_reopen() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    let mut slots = state.nonce_slots().unwrap();
    assert!(slots.iter_mut().all(|slot| slot.read_slot().is_none()));
    slots[2].write_slot(&slot_value([5; 32]));
    drop((slots, state));

    let reopened = StateDir::open(&path, PASSWORD).unwrap();
    let mut slots = reopened.nonce_slots().unwrap();
    assert_eq!(slots[2].read_slot(), Some(slot_value([5; 32])));
    assert_eq!(slots[0].read_slot(), None);
}

#[test]
fn mutation_log_survives_reopen_in_order() {
    let parent = tempfile::tempdir().unwrap();
    let (path, mut state) = new_state(&parent);
    state.append(vec![Record::Name("Ann".into())]).unwrap();
    state.append(vec![Record::Name("Bob".into())]).unwrap();
    drop(state);

    let reopened = StateDir::open(&path, PASSWORD).unwrap();
    assert_eq!(
        reopened.records(),
        [Record::Name("Ann".into()), Record::Name("Bob".into())]
    );
}

/// An RNG that remembers every 32-byte value it hands out: the device secret is one of those
/// values.
struct Remembering<R> {
    inner: R,
    secrets: Vec<Vec<u8>>,
}

impl<R: RngCore> RngCore for Remembering<R> {
    fn next_u32(&mut self) -> u32 {
        self.inner.next_u32()
    }
    fn next_u64(&mut self) -> u64 {
        self.inner.next_u64()
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        self.inner.fill_bytes(dest);
        if dest.len() == 32 {
            self.secrets.push(dest.to_vec());
        }
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl<R: CryptoRng> CryptoRng for Remembering<R> {}

#[test]
fn no_plaintext_on_disk() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("signer");
    let mut rng = Remembering {
        inner: rand::rngs::OsRng,
        secrets: vec![],
    };
    let mut state = StateDir::create_with_rng(&path, PASSWORD, &Binding::none(), &mut rng).unwrap();
    let name_marker = "MARKER-NAME-1f3a9c";
    state
        .append(vec![Record::Name(name_marker.into())])
        .unwrap();
    let seed_marker = [0x5a; 32];
    state.nonce_slots().unwrap()[0].write_slot(&slot_value(seed_marker));

    let mut secrets = rng.secrets;
    assert!(!secrets.is_empty(), "the device secret came from the RNG");
    secrets.push(name_marker.as_bytes().to_vec());
    secrets.push(seed_marker.to_vec());
    for (file, bytes) in files_in(&path) {
        for secret in &secrets {
            assert!(
                !contains(&bytes, secret),
                "{file} holds a secret in plain text"
            );
        }
        assert!(
            !contains(&bytes, PASSWORD.as_bytes()),
            "{file} holds the password"
        );
    }
}

#[test]
fn wipe_removes_everything() {
    let parent = tempfile::tempdir().unwrap();
    let (path, mut state) = new_state(&parent);
    state.append(vec![Record::Name("Bob".into())]).unwrap();
    state.nonce_slots().unwrap()[0].write_slot(&slot_value([1; 32]));

    state.wipe().unwrap();
    assert!(!path.exists());
    assert!(StateDir::open(&path, PASSWORD).is_err());
}

fn files_in(dir: &Path) -> Vec<(String, Vec<u8>)> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&path).unwrap())
        })
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for (name, bytes) in files_in(from) {
        std::fs::write(to.join(name), bytes).unwrap();
    }
}

fn restore_dir(pristine: &Path, path: &Path) {
    std::fs::remove_dir_all(path).unwrap();
    copy_dir(pristine, path);
}

fn truncate(file: &Path) {
    let bytes = std::fs::read(file).unwrap();
    std::fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
}

fn flip_last_byte(file: &Path) {
    let mut bytes = std::fs::read(file).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(file, bytes).unwrap();
}

/// For a forgotten device password: the state goes without being unlocked.
#[test]
fn a_locked_state_dir_can_be_erased() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    drop(state);

    signer_core::storage::erase_dir(&path).unwrap();
    assert!(!path.exists());
}

/// A header can't make the signer spend more, or other, effort than this build writes: a
/// tampered cost could otherwise ask Argon2id for terabytes.
#[test]
fn a_header_with_another_cost_is_corrupt() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    drop(state);
    let header = path.join("header");
    let mut bytes = std::fs::read(&header).unwrap();
    let memory_kib = 5..9;
    bytes[memory_kib].copy_from_slice(&(128 * 1024u32).to_le_bytes());
    std::fs::write(&header, bytes).unwrap();

    assert_eq!(corrupt_file(StateDir::open(&path, PASSWORD)), "header");
}

/// Every file is written when the signer is made, so one taken away is noticed, not read as
/// "nothing saved yet".
#[test]
fn a_missing_file_is_corrupt() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    drop(state);
    let pristine = parent.path().join("pristine");
    copy_dir(&path, &pristine);

    for file in ["secret", "log", "nonce-0", "nonce-7"] {
        restore_dir(&pristine, &path);
        std::fs::remove_file(path.join(file)).unwrap();
        assert_eq!(corrupt_file(open_fully(&path)), file);
    }
}

/// Two signers running on one state directory would sign from the same nonces.
#[test]
fn a_state_dir_opens_in_one_place_at_a_time() {
    let parent = tempfile::tempdir().unwrap();
    let (path, state) = new_state(&parent);
    let slots = state.nonce_slots().unwrap();
    assert!(matches!(
        StateDir::open(&path, PASSWORD),
        Err(OpenError::InUse)
    ));
    assert!(signer_core::storage::erase_dir(&path).is_err());

    drop(state);
    assert!(
        matches!(StateDir::open(&path, PASSWORD), Err(OpenError::InUse)),
        "the nonce slots still hold it"
    );
    drop(slots);
    StateDir::open(&path, PASSWORD).unwrap();
}
