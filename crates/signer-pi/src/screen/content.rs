//! This module says what each screen says. Every string from the app goes through
//! [`Page::show`], which makes it inert. Amounts, codes and addresses come from `frostsnap_core`.

use super::page::{Page, Tone};
use super::text::btc;
use signer_core::ui::{
    AddressSummary, BackupWords, KeygenSummary, Ours, OutputSummary, RestoredSummary, SignSummary,
    APP_TOO_OLD,
};

/// This is how the core shows an output script that has no address.
const SCRIPT_PREFIX: &str = "script ";

/// `idle` is the ready screen, with a warning never to copy the SD card.
pub fn idle() -> Page {
    Page::new("OpenFROST")
        .good("Ready.")
        .gap()
        .note("Never copy this SD card or put it in another board. To move a share, restore it from its backup words.")
}

/// `name_preview` shows the name the app is giving this signer.
pub fn name_preview(name: &str) -> Page {
    Page::new("Naming")
        .say("The app is naming this signer.")
        .gap()
        .show(name, Tone::Strong)
}

/// `keygen` shows the keygen check. It fits one screen, so the check code is never scrolled away
/// from the question.
pub fn keygen(check: &KeygenSummary) -> Page {
    Page::new("New key")
        .show(&check.key_name, Tone::Strong)
        .say(&format!("{} of {} signers", check.threshold, check.signers))
        .gap()
        .note("Check code")
        .show(&check.check_code, Tone::Strong)
        .gap()
        .say("Do the app and every signer show this code?")
}

/// `sign` shows what the user is asked to sign, which is a transaction's outputs and fee, a Nostr
/// event, or a test message.
pub fn sign(task: &SignSummary) -> Page {
    match task {
        SignSummary::Bitcoin {
            network,
            outputs,
            fee,
            fee_rate_sats_per_vbyte,
        } => transaction(network, outputs, *fee, *fee_rate_sats_per_vbyte),
        SignSummary::Nostr { event_id, content } => Page::new("Nostr event")
            .note("Event id")
            .show_grouped(event_id, Tone::Strong)
            .gap()
            .note("The app says it reads as below, which the signer can't check.")
            .show(content, Tone::Plain),
        SignSummary::Test { message } => Page::new("Test message")
            .note("Message")
            .show(message, Tone::Strong),
    }
}

fn transaction(
    network: &str,
    outputs: &[OutputSummary],
    fee: bitcoin::Amount,
    rate: Option<f64>,
) -> Page {
    let mut page = Page::new("Transaction")
        .note("Network")
        .show(network, Tone::Strong);
    for (i, out) in outputs.iter().enumerate() {
        let whose = match out.ours {
            None => "",
            Some(Ours::Change) => " (change)",
            Some(Ours::Receive) => " (to this wallet)",
        };
        page = page
            .gap()
            .note(&format!("Output {} of {}{whose}", i + 1, outputs.len()))
            .show(&btc(out.amount), Tone::Strong);
        page = destination(page, &out.destination);
    }
    page = page.gap().note("Fee").show(&btc(fee), Tone::Strong);
    match rate {
        Some(rate) => page.show(&format!("{rate:.1} sat/vB"), Tone::Plain),
        None => page,
    }
}

fn destination(page: Page, destination: &str) -> Page {
    match destination.strip_prefix(SCRIPT_PREFIX) {
        Some(script) => page
            .note("to a script with no address")
            .show_grouped(script, Tone::Plain),
        None => page.show_grouped(destination, Tone::Plain),
    }
}

/// `verify_address` shows a receive address for the user to compare with the app.
pub fn verify_address(address: &AddressSummary) -> Page {
    Page::new("Address")
        .say(&format!("Receive address #{}", address.index))
        .show_grouped(&address.address, Tone::Strong)
        .gap()
        .say("Check it matches the app.")
}

/// `reveal_backup` asks whether to show a key's backup words.
pub fn reveal_backup(key_name: &str) -> Page {
    Page::new("Backup")
        .say("Show the backup words for")
        .show(key_name, Tone::Strong)
        .gap()
        .warn("Anyone who sees them can take this share.")
}

/// `show_backup` shows the share number and the 25 words for the user to record.
pub fn show_backup(backup: &BackupWords) -> Page {
    let index = u32::try_from(backup.index()).map_or("?".into(), |i| i.to_string());
    let mut page = Page::new("Backup")
        .say("Write down the share number and all 25 words, in order.")
        .gap()
        .show(&format!("Share #{index}"), Tone::Strong)
        .gap();
    for (i, word) in backup.to_words().iter().enumerate() {
        page = page.show(&format!("{:>2}. {word}", i + 1), Tone::Strong);
    }
    page
}

/// `backup_checked` says whether the backup the user entered matches this share.
pub fn backup_checked(matches: bool) -> Page {
    match matches {
        true => Page::new("Checked").good("The backup matches this share."),
        false => Page::new("Checked").warn("That backup doesn't match this share."),
    }
}

/// `backup_saved` says which share was restored, and of which key.
pub fn backup_saved(restored: &RestoredSummary) -> Page {
    let page = Page::new("Restored")
        .say("Restored share")
        .show(&format!("#{}", restored.share_index), Tone::Strong)
        .say("of the key")
        .show(
            restored.key_name.as_deref().unwrap_or("(unnamed)"),
            Tone::Strong,
        );
    match restored.threshold {
        Some(threshold) => page.say(&format!("{threshold} of its signers sign.")),
        None => page,
    }
}

/// `confirm_erase` asks the user to confirm erasing everything on the signer.
pub fn confirm_erase() -> Page {
    Page::new("Erase")
        .warn("Everything on this signer goes. Its shares are gone for good unless you have their backups.")
}

/// `app_too_old` tells the user to update the Frostsnap app.
pub fn app_too_old() -> Page {
    Page::new("Update").say(APP_TOO_OLD)
}

/// `working` is shown while the signer works on an answer.
pub fn working() -> Page {
    Page::new("Working").say("This takes a moment.")
}
