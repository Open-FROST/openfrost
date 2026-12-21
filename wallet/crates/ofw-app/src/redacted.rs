//! Debug output must stay safe even for a record logged on its own.
use crate::send::{Draft, Payee, Plan, Problem};
use crate::{
    Address, Balance, Coin, Issuance, RequestId, Signer, SignerBadge, SyncStatus, Transaction,
    WalletSnapshot,
};
use std::fmt;

macro_rules! redact {
    ($($record:ident),+ $(,)?) => {$(
        impl fmt::Debug for $record {
            fn fmt(&self, f:&mut fmt::Formatter<'_>)->fmt::Result {
                f.debug_struct(stringify!($record)).finish_non_exhaustive()
            }
        }
    )+};
}
use crate::{Backend, Connection, Pin, Settings};
redact!(
    Settings,
    Backend,
    Connection,
    Pin,
    Draft,
    Payee,
    Plan,
    Problem,
    Address,
    Balance,
    Coin,
    Issuance,
    RequestId,
    Signer,
    SignerBadge,
    SyncStatus,
    Transaction,
    WalletSnapshot
);
