//! Design 24's canary: enrollment and unlocks with known secrets, recording every byte Rust passes
//! to the transport and every byte the transport passes back. The record must hold none of the
//! secrets, nor their SHA-256.

use sha2::{Digest, Sha256};

use super::{bytes, salt1, Run, PIN};
use crate::testing::InfoSpec;
use crate::{Draw, UvPath, UvSetting};

/// The shortest secret slice the record may not hold. Every secret is checked in each window of
/// this length, so half of a key leaking fails the test too.
const WINDOW: usize = 16;

fn secrets(run: &Run, outputs: &[[u8; 32]]) -> Vec<Vec<u8>> {
    let pin_hash = Sha256::digest(PIN).to_vec();
    let mut secrets = vec![PIN.to_vec(), pin_hash.clone(), pin_hash[..16].to_vec()];
    secrets.push(run.key.token.to_vec());
    secrets.push([0x3c; 32].to_vec());
    secrets.extend(run.key.seen.shared.iter().map(|shared| shared.to_vec()));
    secrets.extend(run.key.seen.outputs.iter().map(|output| output.to_vec()));
    secrets.extend(outputs.iter().map(|output| output.to_vec()));
    secrets.extend(
        run.rng
            .drawn()
            .iter()
            .filter(|(draw, _)| *draw == Draw::FidoKeyAgreement)
            .map(|(_, bytes)| bytes.clone()),
    );
    let hashes: Vec<Vec<u8>> = secrets.iter().map(|s| Sha256::digest(s).to_vec()).collect();
    secrets.extend(hashes);
    secrets
}

fn assert_clean(run: &Run, outputs: &[[u8; 32]]) {
    let record: Vec<&[u8]> = run
        .log
        .iter()
        .flat_map(|(out, back)| [out.as_slice(), back.as_slice()])
        .collect();
    assert!(!record.is_empty());
    for secret in secrets(run, outputs) {
        let windows: Vec<&[u8]> = if secret.len() <= WINDOW {
            vec![&secret]
        } else {
            secret.windows(WINDOW).collect()
        };
        for window in windows {
            for bytes in &record {
                assert!(
                    !bytes.windows(window.len()).any(|w| w == window),
                    "the transport saw a secret"
                );
            }
        }
    }
}

#[test]
#[should_panic(expected = "the transport saw a secret")]
fn the_canary_catches_half_of_a_leaked_token() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    let output = bytes(run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap());
    let leak = run.key.token[8..8 + WINDOW].to_vec();
    run.log.push((leak, Vec::new()));
    assert_clean(&run, &[output]);
}

#[test]
fn a_recording_transport_learns_no_secret_on_the_pin_path() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::On).unwrap();
    let first = bytes(run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap());
    let second = bytes(run.unlock(&entry, Some(UvPath::Pin), &salt1()).unwrap());
    assert_eq!(
        run.key.seen.pin_hashes.len(),
        3,
        "the key did see the PIN's hash"
    );
    assert_clean(&run, &[first, second]);
}

#[test]
fn a_recording_transport_learns_no_secret_with_uv_off() {
    let mut run = Run::new(InfoSpec::pin_key());
    let entry = run.enroll(UvSetting::Off).unwrap();
    let output = bytes(run.unlock(&entry, None, &salt1()).unwrap());
    assert_clean(&run, &[output]);
}

#[test]
fn a_recording_transport_learns_no_secret_on_the_builtin_path() {
    let mut run = Run::new(
        InfoSpec::pin_key()
            .option("clientPin", None)
            .option("uv", Some(true)),
    );
    let entry = run.enroll(UvSetting::On).unwrap();
    let output = bytes(run.unlock(&entry, Some(UvPath::BuiltIn), &salt1()).unwrap());
    assert_clean(&run, &[output]);
}
