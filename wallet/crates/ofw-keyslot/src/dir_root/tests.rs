use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::DirRoot;
use crate::format::MAX_KEYRING_LEN;
use crate::platform::{state_dir_name, Root};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn fresh() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ofw-keyslot-dir-root-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn write_replace_read_sync_and_delete_temp_round_trip() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    assert_eq!(root.path(), temp.0.as_path());
    assert_eq!(root.read_keyring(), Ok(None));
    assert_eq!(root.delete_temp(), Ok(()));

    root.write_temp(b"keyring-bytes").expect("write temp");
    assert!(temp.0.join("keyring.tmp").exists());
    assert_eq!(root.read_keyring(), Ok(None));

    root.replace_keyring().expect("replace keyring");
    root.sync_root().expect("sync root");
    root.sync_keyring().expect("sync keyring");
    assert!(!temp.0.join("keyring.tmp").exists());
    assert_eq!(root.read_keyring(), Ok(Some(b"keyring-bytes".to_vec())));

    root.write_temp(b"leftover").expect("write leftover temp");
    root.delete_temp().expect("delete temp");
    assert!(!temp.0.join("keyring.tmp").exists());
}

#[test]
fn read_keyring_caps_size_at_max_plus_one() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let oversize = vec![0x42u8; MAX_KEYRING_LEN + 4096];
    fs::write(temp.0.join("keyring"), &oversize).expect("write oversize keyring");

    let read = root
        .read_keyring()
        .expect("capped read succeeds")
        .expect("keyring exists");
    assert_eq!(read.len(), MAX_KEYRING_LEN + 1);
}

#[test]
fn states_lists_and_erases_safe_names_and_refuses_traversal() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let s1 = state_dir_name(1);
    let s2 = state_dir_name(2);
    fs::create_dir_all(temp.0.join(&s1)).expect("create s1");
    fs::write(temp.0.join(&s1).join("state"), b"sealed").expect("write inner file");
    fs::create_dir_all(temp.0.join(&s2)).expect("create s2");
    fs::write(temp.0.join("other"), b"ignore").expect("write unrelated file");

    assert_eq!(root.states(), Ok(vec![s1.clone(), s2.clone()]));

    root.erase_state(&s1).expect("erase s1");
    assert!(!temp.0.join(&s1).exists());
    assert_eq!(root.erase_state(&s1), Ok(()));
    assert_eq!(root.states(), Ok(vec![s2]));

    for bad in [
        "other",
        "state-../escape",
        "state-a/b",
        "state-a\\b",
        "../state-1",
    ] {
        let err = root.erase_state(bad).expect_err("must reject unsafe name");
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
    }
    assert!(temp.0.join("other").exists());
}

#[test]
fn states_and_erase_state_agree_on_state_dotdot() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let dotdot = "state-..";
    fs::create_dir_all(temp.0.join(dotdot)).expect("create state-..");

    assert_eq!(root.states(), Ok(vec![dotdot.to_string()]));
    root.erase_state(dotdot).expect("erase state-..");
    assert!(!temp.0.join(dotdot).exists());
    assert_eq!(root.states(), Ok(Vec::new()));
}

#[cfg(unix)]
#[test]
fn write_temp_replaces_symlink_and_sets_mode_0600() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let victim = temp.0.join("victim");
    let tmp_path = temp.0.join("keyring.tmp");
    fs::write(&victim, b"untouched").expect("write victim");
    symlink(&victim, &tmp_path).expect("symlink keyring.tmp");

    root.write_temp(b"secret-keyring").expect("write temp");

    assert_eq!(fs::read(&victim).expect("read victim"), b"untouched");
    let meta = fs::symlink_metadata(&tmp_path).expect("temp metadata");
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn read_keyring_refuses_symlink() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let target = temp.0.join("target");
    let kr_path = temp.0.join("keyring");
    fs::write(&target, b"real-bytes").expect("write target");
    symlink(&target, &kr_path).expect("symlink keyring");

    let err = root.read_keyring().expect_err("symlink must be refused");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
}

#[cfg(unix)]
#[test]
fn read_keyring_refuses_fifo_without_blocking() {
    use std::process::Command;

    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let kr_path = temp.0.join("keyring");
    let status = Command::new("mkfifo")
        .arg(&kr_path)
        .status()
        .expect("run mkfifo");
    assert!(status.success());

    let err = root.read_keyring().expect_err("FIFO must be refused");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
    let sync_err = root.sync_keyring().expect_err("FIFO sync must be refused");
    assert_eq!(sync_err.kind(), ErrorKind::InvalidInput);
}

#[test]
fn open_holds_exclusive_lock_until_drop() {
    let temp = TempDir::fresh();
    let first = DirRoot::open(temp.0.clone()).expect("first open");

    let err = DirRoot::open(temp.0.clone()).expect_err("second open while locked must fail");
    assert_eq!(err.op(), "lock");
    assert_eq!(err.kind(), ErrorKind::WouldBlock);
    assert!(err.is_in_use());
    assert_eq!(err.to_string(), "the store is in use");

    drop(first);
    let _second = DirRoot::open(temp.0.clone()).expect("open after drop succeeds");
}

#[test]
fn open_refuses_regular_file_as_root() {
    let temp = TempDir::fresh();
    let file = temp.0.join("not-a-dir");
    fs::write(&file, b"plain").expect("write file");

    let err = DirRoot::open(file).expect_err("file as root must fail");
    assert_eq!(err.op(), "lock");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
    assert!(!err.is_in_use());
}

#[cfg(unix)]
#[test]
fn open_refuses_symlink_as_root() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::fresh();
    let real_dir = temp.0.join("real");
    let link_dir = temp.0.join("link");
    fs::create_dir(&real_dir).expect("create real dir");
    symlink(&real_dir, &link_dir).expect("symlink dir");

    let err = DirRoot::open(link_dir).expect_err("symlink as root must fail");
    assert_eq!(err.op(), "lock");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
    assert!(!err.is_in_use());
}

fn create_desktop_on_dir_root(env: &mut crate::Env<'_>) {
    let mut rng = crate::fakes::ScriptedEntropy::new();
    let pwd = crate::Password::from_bytes(b"dir-root-commit1").unwrap();
    let f = [crate::NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    }];
    crate::Store::create(
        env,
        &mut rng,
        crate::Platform::Desktop,
        &crate::NewSlot { factors: &f },
    )
    .expect("commit lands over non-file keyring.tmp");
}

fn assert_start_and_commit_clear_temp(temp: &TempDir, plant: impl Fn(&std::path::Path)) {
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let world = crate::fakes::FakeWorld::new();
    let (_, _, mut states, _) = world.handles();
    let mut ks = crate::NoKeystore;
    let mut env = crate::Env {
        root: &mut root,
        keystore: &mut ks,
        states: &mut states,
        floor: None,
    };
    let tmp = temp.0.join("keyring.tmp");
    plant(&tmp);
    assert_eq!(
        crate::start(&mut env, crate::Platform::Desktop),
        Ok(crate::Start::Empty)
    );
    assert!(fs::symlink_metadata(&tmp).is_err());

    plant(&tmp);
    create_desktop_on_dir_root(&mut env);
    assert!(matches!(
        crate::start(&mut env, crate::Platform::Desktop),
        Ok(crate::Start::Keyring(_))
    ));
}

#[test]
fn temp_directory_with_file_lets_start_succeed_and_commit_land() {
    let temp = TempDir::fresh();
    assert_start_and_commit_clear_temp(&temp, |tmp| {
        fs::create_dir(tmp).expect("create temp dir");
        fs::write(tmp.join("nested"), b"junk").expect("write nested file");
    });
}

#[cfg(unix)]
#[test]
fn temp_unix_socket_lets_start_succeed_and_commit_land() {
    use std::os::unix::net::UnixListener;

    let temp = TempDir::fresh();
    assert_start_and_commit_clear_temp(&temp, |tmp| {
        let _listener = UnixListener::bind(tmp).expect("bind unix socket at keyring.tmp");
    });
}

#[cfg(unix)]
#[test]
fn delete_temp_removes_symlink_without_touching_target() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    let victim = temp.0.join("victim");
    let tmp_path = temp.0.join("keyring.tmp");
    fs::write(&victim, b"untouched").expect("write victim");
    symlink(&victim, &tmp_path).expect("symlink keyring.tmp");

    root.delete_temp().expect("delete symlink temp");
    assert!(fs::symlink_metadata(&tmp_path).is_err());
    assert_eq!(fs::read(&victim).expect("read victim"), b"untouched");
}

#[test]
fn session_starts_at_zero_and_keeps_the_newest_recorded_number() {
    let temp = TempDir::fresh();
    let mut root = DirRoot::open(temp.0.clone()).expect("open root");
    assert_eq!(root.session(), 0);
    root.set_session(7);
    assert_eq!(root.session(), 7);
    drop(root);
    let reopened = DirRoot::open(temp.0.clone()).expect("reopen root");
    assert_eq!(reopened.session(), 0);
}
