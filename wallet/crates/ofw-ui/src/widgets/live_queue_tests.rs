use super::*;
use crate::access::Priority;

fn signed_slot_two() -> WalletSpeech {
    WalletSpeech::SignerSigned {
        slot: 2,
        signed: 1,
        selected: 3,
        threshold: 2,
    }
}

fn signed_slot(slot: u16) -> WalletSpeech {
    WalletSpeech::SignerSigned {
        slot,
        signed: slot,
        selected: 18,
        threshold: 16,
    }
}

#[test]
fn nostr_flood_preserves_signed_and_threshold() {
    let mut q = LiveQueue::new();
    q.push(signed_slot_two());
    for i in 0..1_000_u16 {
        q.push(WalletSpeech::SignerWaiting {
            slot: 10 + (i % 40),
        });
    }
    q.push(WalletSpeech::ThresholdReached { threshold: 2 });
    assert!(q.overflow_count() > 0);
    let out = q.drain_announcements();
    assert!(out.len() <= MAX_QUEUED_SPEECH + 1);
    let signed = out
        .iter()
        .find(|a| a.text.contains("is now Signed"))
        .unwrap();
    assert_eq!(signed.priority, Priority::Polite);
    assert!(signed.text.starts_with("Signer 2 is now Signed."));
    assert!(out
        .iter()
        .any(|a| a.text.contains("Review the transaction")));
    assert!(out.last().is_some_and(|a| a.text.contains("omitted.")));
}

#[test]
fn blocking_warning_is_assertive_and_sanitized() {
    let mut w = LiveQueue::new();
    w.push(WalletSpeech::BlockingWarning {
        kind: WarningKind::WrongNetwork,
        detail: "Expected [Signet]\nnot Mainnet".into(),
    });
    let alerts = w.drain_announcements();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].priority, Priority::Assertive);
    assert!(alerts[0].text.contains("[U+005B]Signet][LF]not") && !alerts[0].text.contains('\n'));
}

#[test]
fn signed_replaces_waiting_and_blocking_warning_survives_milestone_saturation() {
    let mut q = LiveQueue::new();
    q.push(WalletSpeech::BlockingWarning {
        kind: WarningKind::WrongNetwork,
        detail: "Signet mismatch".into(),
    });
    q.push(WalletSpeech::SignerWaiting { slot: 1 });
    for slot in 1..=18_u16 {
        q.push(signed_slot(slot));
    }
    q.push(WalletSpeech::ThresholdReached { threshold: 16 });
    let out = q.drain_announcements();
    assert!(!out
        .iter()
        .any(|a| a.text.contains("waiting for a response")));
    assert!(out
        .iter()
        .any(|a| a.priority == Priority::Assertive && a.text.contains("Signet mismatch")));
    assert!(out.iter().any(|a| a.text.contains("16-signer threshold")));
    assert!(out.iter().any(|a| a
        .text
        .contains("returned signature responses (18 of 18 selected)")));
}

#[test]
fn blocking_warning_evicts_threshold_losslessly_and_folded_signed_dedups_slots() {
    let mut q = LiveQueue::new();
    for i in 0..15_u16 {
        q.push(WalletSpeech::BlockingWarning {
            kind: WarningKind::ValidationRejected,
            detail: format!("Warn {i}"),
        });
    }
    q.push(WalletSpeech::ThresholdReached { threshold: 2 });
    q.push(WalletSpeech::BlockingWarning {
        kind: WarningKind::WrongNetwork,
        detail: "Final critical alert".into(),
    });
    q.push(signed_slot(17));
    q.push(signed_slot(17));
    let out = q.drain_announcements();
    assert!(out.iter().any(|a| a.text.contains("Final critical alert")));
    assert!(out.iter().any(|a| a.text.contains("2-signer threshold")));
    assert!(out.iter().any(|a| a.text.contains("1 additional signer")));
    assert!(!out.iter().any(|a| a.text.contains("2 additional signers")));
}

#[test]
fn signer_speech_names_the_slot_with_fixed_state_wording_only() {
    let events = [
        WalletSpeech::SignerWaiting { slot: 2 },
        WalletSpeech::SignerConnection {
            slot: 4,
            online: false,
        },
        WalletSpeech::SignerSigned {
            slot: 5,
            signed: 1,
            selected: 3,
            threshold: 2,
        },
    ];
    let mut q = LiveQueue::new();
    events.into_iter().for_each(|e| q.push(e));
    let texts: Vec<String> = q
        .drain_announcements()
        .into_iter()
        .map(|a| a.text.into_string())
        .collect();
    assert_eq!(
        texts,
        [
            "Signer 2 is waiting for a response.",
            "Signer 4 is offline.",
            "Signer 5 is now Signed. 1 of 3 selected signers have returned signature responses. 1 more response is required.",
        ]
    );
}
