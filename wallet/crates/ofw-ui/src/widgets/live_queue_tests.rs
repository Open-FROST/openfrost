use super::*;
use crate::access::Priority;

fn signed_office_event() -> WalletSpeech {
    WalletSpeech::SignerSigned {
        slot: 2,
        nickname: "Office\u{202E}Phone".into(),
        signed: 1,
        selected: 3,
        threshold: 2,
    }
}

fn signed_slot(slot: u16) -> WalletSpeech {
    WalletSpeech::SignerSigned {
        slot,
        nickname: format!("S{slot}"),
        signed: slot,
        selected: 18,
        threshold: 16,
    }
}

#[test]
fn nostr_flood_preserves_signed_and_threshold() {
    let mut q = LiveQueue::new();
    q.push(signed_office_event());
    for i in 0..1_000_u16 {
        q.push(WalletSpeech::SignerWaiting {
            slot: 10 + (i % 40),
            nickname: format!("R{i}"),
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
    assert!(signed.text.contains("Office\u{25CA}Phone") && !signed.text.contains('\u{202E}'));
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
        detail: "Expected Signet\nnot Mainnet".into(),
    });
    let alerts = w.drain_announcements();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].priority, Priority::Assertive);
    assert!(alerts[0].text.contains("Signet\u{25CA}not") && !alerts[0].text.contains('\n'));
}

#[test]
fn signed_replaces_waiting_and_blocking_warning_survives_milestone_saturation() {
    let mut q = LiveQueue::new();
    q.push(WalletSpeech::BlockingWarning {
        kind: WarningKind::WrongNetwork,
        detail: "Signet mismatch".into(),
    });
    q.push(WalletSpeech::SignerWaiting {
        slot: 1,
        nickname: "Desk".into(),
    });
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
