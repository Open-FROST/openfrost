//! The mutation log: what the signer has saved, replayed into a `FrostSigner` at start.
//!
//! Records are only ever appended, as in Frostsnap firmware's flash log. On disk the log is one
//! sealed file, rewritten whole on each append: a log cut short anywhere, even between two
//! records, then fails to open rather than loading a part of the signer's state. A signer's log
//! stays small (a few hundred bytes per key), so the rewrite is cheap.

use super::seal::Sealer;
use super::OpenError;
use frostsnap_core::device::Mutation;
use std::io;
use std::sync::Arc;
use zeroize::Zeroizing;

const LOG_FILE: &str = "log";

/// One saved change to the signer.
#[derive(Clone, Debug, PartialEq, bincode::Encode, bincode::Decode)]
pub enum Record {
    /// A change to the `FrostSigner`'s keys or restorations. A restoration's record holds a
    /// share backup in plain form, which is one reason the log is sealed.
    Core(Mutation),
    /// The signer's name, as the user gave it in the app.
    Name(String),
}

pub(super) struct MutationLog {
    sealer: Arc<Sealer>,
    records: Vec<Record>,
}

impl MutationLog {
    pub(super) fn empty(sealer: Arc<Sealer>) -> Self {
        MutationLog {
            sealer,
            records: vec![],
        }
    }

    pub(super) fn open(sealer: Arc<Sealer>) -> Result<Self, OpenError> {
        let records = match sealer.read(LOG_FILE)? {
            None => vec![],
            Some(plaintext) => decode(&plaintext).ok_or(OpenError::corrupt(LOG_FILE))?,
        };
        Ok(MutationLog { sealer, records })
    }

    pub(super) fn records(&self) -> &[Record] {
        &self.records
    }

    pub(super) fn append(&mut self, new: impl IntoIterator<Item = Record>) -> io::Result<()> {
        let mut records = self.records.clone();
        let before = records.len();
        records.extend(new);
        if records.len() == before {
            return Ok(());
        }
        let plaintext = Zeroizing::new(
            bincode::encode_to_vec(&records, bincode::config::standard())
                .map_err(io::Error::other)?,
        );
        self.sealer.write(LOG_FILE, &plaintext)?;
        self.records = records;
        Ok(())
    }
}

fn decode(plaintext: &[u8]) -> Option<Vec<Record>> {
    let (records, read) =
        bincode::decode_from_slice(plaintext, bincode::config::standard()).ok()?;
    (read == plaintext.len()).then_some(records)
}
