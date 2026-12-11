//! Debug and Display redaction checks for secrets, input wrappers and errors.

use std::io;

use super::CleanupError;
use crate::change::{
    ChangeCause, ChangeError, CleanupIssue, NewFactor, NewSlot, Rekey, SlotConfigError,
};
use crate::entropy::EntropyError;
use crate::format::FormatError;
use crate::keys::{BindingAnswer, FactorOutput, MasterKey, StateKey};
use crate::open::{Inputs, OpenError};
use crate::password::{Password, PasswordError};
use crate::platform::{FloorError, IoError, KeyError, StateError};
use crate::slot_set::SlotSetError;
use crate::store::{Locked, StartError};

fn secret_debug_samples() -> Vec<String> {
    let pwd = Password::from_bytes(b"CANARY-SECRET-42").unwrap();
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let factor = NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    };
    let factors = [factor];
    let slot = NewSlot { factors: &factors };
    let mut mk = MasterKey::alloc_zeroed();
    mk.bytes_mut().fill(0x5a);
    let mut sk = StateKey::alloc_zeroed();
    sk.bytes_mut().fill(0x5a);
    let mut fo = FactorOutput::zeroed();
    fo.as_mut_bytes().fill(0x5a);
    let mut ba = BindingAnswer::zeroed();
    ba.as_mut_bytes().fill(0x5a);
    vec![
        format!("{pwd:?}"),
        format!("{inputs:?}"),
        format!("{:?}", factors[0]),
        format!("{slot:?}"),
        format!("{mk:?}"),
        format!("{sk:?}"),
        format!("{fo:?}"),
        format!("{ba:?}"),
    ]
}

fn fmt_err<E: std::fmt::Debug + std::fmt::Display>(err: E) -> String {
    format!("{err:?} {err}")
}

fn open_and_cleanup_error_samples(io_err: IoError) -> Vec<String> {
    vec![
        fmt_err(Password::from_bytes(b"CANARY\x01").unwrap_err()),
        fmt_err(FormatError::BadMagic),
        fmt_err(SlotSetError::DecryptFailed),
        fmt_err(OpenError::Locked),
        fmt_err(OpenError::KeyringChanged),
        fmt_err(OpenError::Io(io_err)),
        fmt_err(OpenError::WrapFailed),
        fmt_err(OpenError::FloorUnreadable(FloorError::Io)),
        fmt_err(OpenError::Cleanup(CleanupError::Sync(io_err))),
        fmt_err(StartError::Io(io_err)),
        fmt_err(CleanupError::Sync(io_err)),
        fmt_err(CleanupError::Locked),
        fmt_err(CleanupError::BelowFloor),
        fmt_err(Locked),
    ]
}

fn change_and_platform_error_samples() -> Vec<String> {
    vec![
        fmt_err(EntropyError),
        fmt_err(KeyError::Voided),
        fmt_err(StateError::Corrupt),
        fmt_err(FloorError::Io),
        fmt_err(SlotConfigError::DuplicateFactorKind),
        fmt_err(ChangeCause::BindingAnswerMismatch),
        fmt_err(ChangeCause::EnrollmentFailed),
        fmt_err(CleanupIssue::Locked),
        fmt_err(CleanupIssue::KeyringChanged),
        fmt_err(CleanupIssue::BelowFloor),
        fmt_err(CleanupIssue::AliasStillPresent),
        fmt_err(ChangeError::BelowFloor),
        fmt_err(ChangeError::FloorUnreadable(FloorError::Io)),
        fmt_err(ChangeError::NotCommitted(ChangeCause::Entropy(
            EntropyError,
        ))),
        fmt_err(ChangeError::Locked),
        format!("{:?}", Rekey::Monthly),
        format!("{:?}", PasswordError::TooShort),
    ]
}

#[test]
fn password_input_and_new_slot_debug_never_show_password_bytes() {
    let pwd = Password::from_bytes(b"CANARY-SECRET-42").unwrap();
    let inputs = Inputs {
        password: Some(&pwd),
    };
    let factor = NewFactor::Password {
        typed: &pwd,
        retyped: &pwd,
    };
    let factors = [factor];
    let slot = NewSlot { factors: &factors };

    assert_eq!(format!("{inputs:?}"), "Inputs(..)");
    assert_eq!(format!("{:?}", factors[0]), "NewFactor::Password(..)");
    assert_eq!(format!("{slot:?}"), "NewSlot(..)");
    for shown in [
        format!("{inputs:#?}"),
        format!("{:#?}", factors[0]),
        format!("{slot:#?}"),
    ] {
        assert!(!shown.contains("CANARY"));
        assert!(!shown.contains("SECRET"));
        assert!(!shown.contains("43414e415259"));
    }
}

#[test]
fn no_secret_or_error_debug_or_display_leaks_canary() {
    let io_err = IoError::new("write_temp", io::ErrorKind::Other);
    for text in secret_debug_samples()
        .into_iter()
        .chain(open_and_cleanup_error_samples(io_err))
        .chain(change_and_platform_error_samples())
    {
        assert!(!text.contains("CANARY"), "leaked canary: {text}");
        assert!(!text.contains("5a5a"), "leaked hex: {text}");
        assert!(!text.contains("90, 90"), "leaked decimal bytes: {text}");
    }
}
