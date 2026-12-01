//! The state directory: where it lives, creating and unlocking it with plain answers, and doing
//! that work off the window's thread.

use signer_laptop::state::{self, Job};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PASSWORD: &str = "correct horse";

#[cfg(target_os = "macos")]
#[test]
fn the_state_directory_lives_in_application_support() {
    let dir = state::default_dir_from(Some("/Users/dan".into()), Some("/ignored".into()));
    assert_eq!(
        dir,
        Some(PathBuf::from(
            "/Users/dan/Library/Application Support/org.openfrost.signer/state"
        ))
    );
    assert_eq!(state::default_dir_from(None, None), None);
}

#[cfg(target_os = "linux")]
#[test]
fn the_state_directory_lives_in_xdg_data_home() {
    let home = Some(PathBuf::from("/home/dan"));
    let dir = |xdg: Option<&str>| state::default_dir_from(home.clone(), xdg.map(Into::into));
    assert_eq!(
        dir(Some("/data")),
        Some("/data/openfrost-signer/state".into())
    );
    assert_eq!(
        dir(None),
        Some("/home/dan/.local/share/openfrost-signer/state".into())
    );
    assert_eq!(
        dir(Some("relative")),
        Some("/home/dan/.local/share/openfrost-signer/state".into()),
        "XDG says to ignore a relative path"
    );
}

fn signer_path(dir: &Path) -> PathBuf {
    dir.join("Application Support").join("signer")
}

#[test]
fn creates_a_signer_then_unlocks_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = signer_path(dir.path());
    let created = state::create(&path, PASSWORD).unwrap();
    let id = created.signer.device_id();
    drop(created);

    let unlocked = state::unlock(&path, PASSWORD).unwrap();
    assert_eq!(unlocked.signer.device_id(), id);
}

#[test]
fn says_plainly_why_it_wont_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = signer_path(dir.path());
    let open = state::create(&path, PASSWORD).unwrap();

    assert_eq!(
        state::unlock(&path, PASSWORD).err().as_deref(),
        Some("This signer is already open in another window.")
    );
    drop(open);
    assert_eq!(
        state::unlock(&path, "wrong").err().as_deref(),
        Some("Wrong device password.")
    );
    assert!(state::create(&path, PASSWORD)
        .err()
        .is_some_and(|e| e.contains("already")));
}

#[cfg(target_os = "macos")]
#[test]
fn keeps_the_state_out_of_time_machine() {
    let dir = tempfile::tempdir().unwrap();
    let path = signer_path(dir.path());
    let created = state::create(&path, PASSWORD).unwrap();
    assert_eq!(created.warning, None);

    let output = std::process::Command::new("tmutil")
        .arg("isexcluded")
        .arg(&path)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains("[Excluded]"), "{said}");
}

#[test]
fn a_job_hands_back_its_result_once() {
    let mut job = Job::spawn(|| 42, || {});
    let started = Instant::now();
    let result = loop {
        if let Some(result) = job.take() {
            break result;
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(result, 42);
    assert_eq!(job.take(), None);
}
