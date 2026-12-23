use bitcoin::{Psbt, Wtxid};
use ofw_wallet::VerifiedTx;

use crate::{Error, Result};

/// Extraction checks signatures on wallet inputs and raw transaction structure.
#[must_use = "mixed transactions must pass testmempoolaccept before broadcast"]
pub enum Extraction {
    /// Every input belongs to the wallet. The fee guard passed. Before
    /// broadcast the caller must still check current spendability, address
    /// use and relay policy, including dust and standard weight limits.
    Ready(Finalized),
    /// Other inputs were not checked. Test this exact transaction first.
    NeedsMempoolTest(NeedsMempoolTest),
}

/// A mixed transaction awaiting Bitcoin Core's acceptance test.
///
/// ```compile_fail
/// fn broadcast_bytes(pending: &ofw_psbt::NeedsMempoolTest) -> &[u8] {
///     pending.transaction().raw_bytes()
/// }
/// ```
pub struct NeedsMempoolTest(Finalized);

/// The result for a single transaction from Bitcoin Core's `testmempoolaccept`.
pub struct MempoolResult {
    /// The witness transaction ID returned by the node.
    pub wtxid: Wtxid,
    /// True only for an explicit positive response.
    pub allowed: bool,
}

impl NeedsMempoolTest {
    /// Submit these exact bytes to `testmempoolaccept` through the caller's
    /// trusted node. Return `None` for an error or an incomplete response.
    /// A txid alone cannot identify the tested witness.
    pub fn test_mempool_accept(
        self,
        test: impl FnOnce(&[u8]) -> Option<MempoolResult>,
    ) -> Result<Finalized> {
        let tx = self.0.transaction();
        let result = test(tx.raw_bytes()).ok_or(Error::MempoolAcceptance)?;
        if !result.allowed || result.wtxid != tx.transaction().compute_wtxid() {
            return Err(Error::MempoolAcceptance);
        }
        Ok(self.0)
    }
}

/// A finalized PSBT and the transaction extracted from it.
pub struct Finalized {
    psbt: Psbt,
    transaction: VerifiedTx,
}

impl Extraction {
    pub(crate) fn new(psbt: Psbt, transaction: VerifiedTx, owned: usize) -> Self {
        let mixed = owned != psbt.inputs.len();
        let result = Finalized { psbt, transaction };
        if mixed {
            Self::NeedsMempoolTest(NeedsMempoolTest(result))
        } else {
            Self::Ready(result)
        }
    }
}

impl Finalized {
    /// The PSBT retains the UTXOs, extension maps and final spending data.
    pub fn psbt(&self) -> &Psbt {
        &self.psbt
    }

    /// The network transaction and exact serialized bytes.
    pub fn transaction(&self) -> &VerifiedTx {
        &self.transaction
    }
}
