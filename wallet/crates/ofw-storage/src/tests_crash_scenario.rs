//! The create scenarios that the crash harness sweeps: the create, the directory before the
//! create, and the wallet that a successful create makes.

#![forbid(unsafe_code)]

use ofw_keyslot::Password;

use crate::tests_crash_checks::Created;
use crate::tests_crash_support::Case;
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::{pw, T0};
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::StorageError;

const FIRST_PASSWORD: &str = "fallback-password-1";
const SECOND_PASSWORD: &str = "fallback-password-2";

/// Names the create that a scenario runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Create {
    /// The create enrolls the keychain slot alone.
    Keychain,
    /// The create enrolls the keychain slot and then a fallback password.
    Fallback,
    /// The fallback password's two entries differ, so create rolls the new wallet back.
    Rollback,
    /// The create enrolls a password slot alone.
    Password,
    /// The password's two entries differ, so `Store::create` fails.
    PasswordMismatch,
    /// Every floor read fails, so `Store::create` fails before its commit.
    FloorUnreadable,
}

impl Create {
    pub(crate) fn succeeds(self) -> bool {
        matches!(self, Self::Keychain | Self::Fallback | Self::Password)
    }

    /// Reports whether the create enrolls a keychain slot first. A rollback's wallet keeps the
    /// slot until the rollback's record exists.
    pub(crate) fn has_keychain_slot(self) -> bool {
        matches!(self, Self::Keychain | Self::Fallback | Self::Rollback)
    }

    /// Describes the wallet that a successful create of this kind makes. A fallback create's
    /// second slot commits generation 2.
    pub(crate) fn made(self) -> Created {
        let fallback = self == Self::Fallback;
        Created {
            items: usize::from(self.has_keychain_slot()),
            slots: 1 + usize::from(fallback),
            generation: 1 + u64::from(fallback),
        }
    }

    /// Returns the password that a committed wallet of this scenario opens with.
    pub(crate) fn password(self) -> Option<Password> {
        matches!(self, Self::Fallback | Self::Password).then(|| pw(FIRST_PASSWORD))
    }
}

/// Names a create's directory before the create.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    /// No directory exists.
    New,
    /// An empty directory with [`crate::tests_crash_support::PRIOR_MODE`] exists.
    Found,
    /// A found directory holds the leftovers of an interrupted create.
    Leftovers,
    /// A found directory carries the backup exclusion already, so create updates the attribute.
    Excluded,
}

/// Describes one create scenario by its create and its directory's prior state.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scenario {
    pub(crate) kind: Create,
    pub(crate) dir: Dir,
}

impl Scenario {
    pub(crate) fn case(self) -> Case {
        let mut case = Case::new("crash-create", self.dir != Dir::New);
        case.kc.seed_orphan = self.kind == Create::Rollback;
        case.opens_with_keychain = self.kind.has_keychain_slot();
        match self.dir {
            Dir::Leftovers => plant_leftovers(&case),
            Dir::Excluded => case.exclude(),
            Dir::New | Dir::Found => {}
        }
        case
    }
}

fn plant_leftovers(case: &Case) {
    private_file(&case.dir.join("keyring.tmp"), b"half-written keyring");
    let state = private_dir(&case.dir.join("state-00000000000000AB"));
    private_file(&state.join("state"), &[0x5a; 3 * 8192]);
    private_file(&state.join("state.tmp"), b"staged leftover");
}

pub(crate) fn create(case: &mut Case, kind: Create) -> Result<(), StorageError> {
    let (one, two) = (pw(FIRST_PASSWORD), pw(SECOND_PASSWORD));
    let auth = match kind {
        Create::Keychain | Create::FloorUnreadable => CreateAuth::Keychain,
        Create::Fallback => CreateAuth::KeychainWithPasswordFallback {
            typed: &one,
            retyped: &one,
        },
        Create::Rollback => CreateAuth::KeychainWithPasswordFallback {
            typed: &one,
            retyped: &two,
        },
        Create::Password => CreateAuth::Password {
            typed: &one,
            retyped: &one,
        },
        Create::PasswordMismatch => CreateAuth::Password {
            typed: &one,
            retyped: &two,
        },
    };
    case.kc.unreadable_floor = kind == Create::FloorUnreadable;
    let created = create_wallet(&case.dir, auth, &mut case.kc, T0).map(drop);
    case.kc.unreadable_floor = false;
    created
}
