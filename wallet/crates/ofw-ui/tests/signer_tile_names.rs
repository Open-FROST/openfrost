#![forbid(unsafe_code)]

//! A signer group distinguishes a literal token from a generated one. A rename
//! changes the group name while the slot keeps the same selection control.

use std::any::Any;

use ofw_ui::{
    A11yEvent, A11yKey, App, Assurance, NodeId, NodeIdMap, SignerInfo, SignerTile, SignerTileState,
    SignerTransport, Size, Theme,
};

fn tile(slot: u16, nickname: &str, group: NodeId, check: NodeId) -> SignerTile {
    let info = SignerInfo {
        slot,
        nickname: nickname.into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: "ab02..ef02".into(),
        assurance: Assurance::Strong,
        transport: SignerTransport::Usb,
        state: SignerTileState::Waiting,
        selected: false,
    };
    SignerTile::new(info).with_id(group).check_id(check)
}

/// `rename_events` publishes a tile named `from`, rebuilds it on the same ids named `to`, and
/// gives the events of that rebuild with the group and check box ids.
fn rename_events(from: &str, to: &str) -> (Vec<A11yEvent>, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let group = ids.id_for_key(A11yKey::widget("tile"));
    let check = ids.id_for_key(A11yKey::widget("check"));
    let mut app = App::with_id_map(Box::new(tile(2, from, group, check)), Theme::light(), ids);
    app.resize(Size::new(500.0, 120.0), 1.0);
    let _ = app.take_a11y_events();
    let _ = app.update_root(|root, _| {
        *(root as &mut dyn Any).downcast_mut::<SignerTile>().unwrap() = tile(2, to, group, check);
    });
    (app.take_a11y_events(), group, check)
}

#[test]
fn renaming_between_look_alike_nicknames_changes_only_the_group_name() {
    let a94 = "a".repeat(94);
    let pairs = [
        (
            "Office\u{202E}Phone".to_string(),
            "Office[U+202E RLO]Phone".to_string(),
        ),
        (
            format!("{a94}, label truncated, full sanitized label available"),
            format!("{a94}{}", "[".repeat(8)),
        ),
    ];
    for (from, to) in pairs {
        let (events, group, check) = rename_events(&from, &to);
        assert!(
            events.contains(&A11yEvent::NameChanged(group)),
            "group: {to}"
        );
        assert!(
            !events.contains(&A11yEvent::NameChanged(check)),
            "check box: {to}"
        );
    }
}

#[test]
fn width_fit_drops_the_whole_accented_letter_from_the_title() {
    // The title has 76 points. Kerning fits "Signer 1, y…" but the mark blocks that pair.
    const WIDTH: f32 = 146.0;
    let render = |nickname: &str| {
        let signer = tile(1, nickname, NodeId::next(), NodeId::next());
        let mut app = App::new(Box::new(signer), Theme::light());
        app.resize(Size::new(WIDTH, 200.0), 1.0);
        app.render().pixels().to_vec()
    };
    assert!(render("yW") != render("WW"));
    assert!(render("y\u{301}W") == render("WW"));
}

#[test]
fn a_leading_spacing_mark_cannot_erase_the_slot() {
    for (slot, mark) in [
        (2, '\u{93e}'),
        (u16::MAX, '\u{5b0}'),
        (1, '\u{102b}'),
        (22, '\u{e33}'),
        (101, '\u{1f3ff}'),
    ] {
        let group = NodeId::next();
        let signer = tile(slot, &mark.to_string().repeat(200), group, NodeId::next());
        let app = App::new(Box::new(signer), Theme::light());
        let snap = app.a11y_snapshot();
        let name = &snap.node(group).unwrap().name;
        assert!(name.starts_with(&format!("Signer {slot},")), "{name}");
        assert!(name.ends_with("[label truncated, full sanitized label available]"));
        assert!(name.chars().count() <= 160);
    }
}
