use crate::{BackupStatus, Signer, SignerBadge, SignerState, SignerTransport};

pub(super) fn normal() -> Vec<Signer> {
    vec![desk(), vault(), phone()]
}

fn desk() -> Signer {
    Signer {
        device_id: 1,
        slot: 1,
        name: "Desk".into(),
        manufacturer: "Frostsnap".into(),
        model: "Gen 1".into(),
        badge: SignerBadge::Checked {
            what: "Genuine Frostsnap hardware".into(),
            when: "3 Dec 2026".into(),
        },
        kind: SignerTransport::Usb,
        state: SignerState::Ready,
        last_health_check: Some("12 Dec 2026".into()),
        backup: BackupStatus::Confirmed,
    }
}
fn vault() -> Signer {
    Signer {
        device_id: 2,
        slot: 2,
        name: "Vault".into(),
        manufacturer: "Acme".into(),
        model: "S1".into(),
        badge: SignerBadge::NotChecked { phone_check: None },
        kind: SignerTransport::Qr,
        state: SignerState::Offline,
        last_health_check: Some("8 Dec 2026".into()),
        backup: BackupStatus::Confirmed,
    }
}
fn phone() -> Signer {
    Signer {
        device_id: 3,
        slot: 3,
        name: "Phone".into(),
        manufacturer: "Google".into(),
        model: "Pixel 8".into(),
        badge: SignerBadge::NotChecked {
            phone_check: Some("Android checked this Pixel 8. The app isn't checked.".into()),
        },
        kind: SignerTransport::Nostr,
        state: SignerState::AskedOverNostr,
        last_health_check: None,
        backup: BackupStatus::Unconfirmed,
    }
}

pub(super) fn hostile(long: &str) -> Vec<Signer> {
    let mut first = desk();
    first.name = "W".repeat(14);
    first.model = "Rev [A]\u{202e}\nB".into();
    first.state = SignerState::Offline;
    let mut second = vault();
    second.name = "V".into();
    second.manufacturer = "Acme\u{2066}[lab]".into();
    second.model = long.into();
    second.kind = SignerTransport::File;
    second.backup = BackupStatus::Unconfirmed;
    let mut third = phone();
    third.name = "[Work] #1".into();
    third.state = SignerState::Waiting;
    third.kind = SignerTransport::Qr;
    third.model = "Pixel e\u{301} 8\t[dev]".into();
    vec![first, second, third]
}
