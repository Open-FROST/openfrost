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
