//! This module works out what each prompt shows from `frostsnap_core`'s phases. The transaction
//! prompt is `frostsnap_core`'s own `user_prompt`, the one Frostsnap firmware shows.

use crate::ui::{AddressSummary, KeygenSummary, Ours, OutputSummary, RestoredSummary, SignSummary};
use frostsnap_core::bitcoin_transaction::{PromptDestination, PromptRecipient};
use frostsnap_core::device::KeyGenPhase3;
use frostsnap_core::schnorr_fun::frost::ShareImage;
use frostsnap_core::tweak::{BitcoinBip32Path, Keychain};
use frostsnap_core::{CheckedSignTask, SignTask};

/// This is how many bytes of the session hash show as the keygen check code, as on Frostsnap
/// devices.
const CHECK_CODE_BYTES: usize = 4;

pub(crate) fn keygen(phase: &KeyGenPhase3) -> KeygenSummary {
    let (threshold, signers) = phase.t_of_n();
    KeygenSummary {
        key_name: phase.key_name().into(),
        threshold,
        signers,
        check_code: check_code(&phase.session_hash().0[..CHECK_CODE_BYTES]),
    }
}

/// `check_code` writes the bytes as "abcd ef01", the format Frostsnap devices show.
fn check_code(bytes: &[u8]) -> String {
    let hex: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    hex.chunks(2)
        .map(|pair| pair.concat())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `unshowable` says why a task can't be shown truthfully, and returns `None` when it can be
/// shown. A Nostr event is signed by its hash alone, so the id shown must be that hash. This
/// function can't check the event's content against the hash.
pub(crate) fn unshowable(task: &CheckedSignTask) -> Option<&'static str> {
    match &task.inner {
        SignTask::Nostr { event } if event.id != frostsnap_core::hex::encode(&event.hash_bytes) => {
            Some("the Nostr event's id isn't the hash it asks to sign")
        }
        _ => None,
    }
}

pub(crate) fn sign(task: &CheckedSignTask) -> SignSummary {
    match &task.inner {
        SignTask::Test { message } => SignSummary::Test {
            message: message.clone(),
        },
        SignTask::Nostr { event } => SignSummary::Nostr {
            event_id: event.id.clone(),
            content: event.content.clone(),
        },
        SignTask::BitcoinTransaction {
            tx_template,
            network,
        } => {
            let prompt = tx_template.user_prompt(*network);
            SignSummary::Bitcoin {
                network: network.to_string(),
                outputs: prompt.recipients.iter().map(output).collect(),
                fee: prompt.fee,
                fee_rate_sats_per_vbyte: prompt.fee_rate_sats_per_vbyte,
            }
        }
    }
}

fn output(recipient: &PromptRecipient) -> OutputSummary {
    let destination = match &recipient.destination {
        PromptDestination::Address(address) => address.to_string(),
        PromptDestination::UnrecognizedScript(script) => format!("script {script:x}"),
    };
    let ours = recipient
        .owned
        .map(|path| match path.account_keychain.keychain {
            Keychain::Internal => Ours::Change,
            Keychain::External => Ours::Receive,
        });
    OutputSummary {
        destination,
        amount: recipient.amount,
        ours,
    }
}

pub(crate) fn address(address: &bitcoin::Address, path: BitcoinBip32Path) -> AddressSummary {
    AddressSummary {
        address: address.to_string(),
        index: path.index.to_u32(),
    }
}

pub(crate) fn restored(
    share_image: ShareImage,
    key_name: Option<String>,
    threshold: Option<u16>,
) -> RestoredSummary {
    RestoredSummary {
        key_name,
        share_index: u16::try_from(share_image.index)
            .map_or_else(|_| share_image.index.to_string(), |index| index.to_string()),
        threshold,
    }
}
