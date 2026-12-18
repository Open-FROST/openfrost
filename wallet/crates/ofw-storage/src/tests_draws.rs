//! Proves that every random draw of a wallet's life names a registered draw site.

#![forbid(unsafe_code)]

use ofw_keyslot::MissingFloor;

use crate::entropy::trace::{self, Site};
use crate::entropy::StorageDraw;
use crate::keychain::MemoryKeychain;
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_dir::open_with_keychain;

#[test]
fn every_draw_of_a_wallet_names_a_registered_site_and_length() {
    let tmp = TestDir::new("draws");
    let (dir, mut kc) = (tmp.wallet(), MemoryKeychain::new());
    let password = pw("fallback-password-1");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &password,
        retyped: &password,
    };
    trace::start();
    let mut wallet = create_wallet(&dir, auth, &mut kc, T0).unwrap();
    wallet.save_snapshot(b"snapshot", T0 + 1).unwrap();
    drop(wallet);
    drop(open_with_keychain(&dir, &mut kc, MissingFloor::Refuse).unwrap());
    let draws = trace::take();
    for &(site, len) in &draws {
        let expected = match site {
            Site::Keyslot(draw) => draw.byte_len(),
            Site::Storage(draw) => draw.byte_len(),
        };
        assert_eq!(len, expected, "{site:?} drew {len} bytes");
    }
    let count = |kind| {
        (draws.iter())
            .filter(|(site, _)| *site == Site::Storage(kind))
            .count()
    };
    assert_eq!(count(StorageDraw::UnlockSecret), 1);
    assert!(count(StorageDraw::StateNonce) >= 2);
}

#[test]
fn storage_draw_labels_are_unique_and_lengths_match_their_values() {
    let labels: std::collections::BTreeSet<_> =
        (StorageDraw::ALL.iter()).map(|draw| draw.label()).collect();
    assert_eq!(labels.len(), StorageDraw::ALL.len());
    assert_eq!(StorageDraw::UnlockSecret.byte_len(), 32);
    assert_eq!(StorageDraw::StateNonce.byte_len(), 12);
}
