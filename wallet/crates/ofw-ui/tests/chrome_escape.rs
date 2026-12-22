#![forbid(unsafe_code)]

//! The same painted replacement can stand for different characters. Speech must distinguish
//! them from one another and from labels that spell a token.

use ofw_ui::{
    sanitize_live_arg, A11yAction, A11yResult, A11yValue, App, Assurance, BackendStatus, Header,
    Menu, MenuEntry, MenuSpec, Role, SignerInfo, SignerPresence, SignerStatusDot, SignerTile,
    SignerTileState, SignerTransport, Size, StatusBar, Theme, Widget, MAX_LIVE_ARG_CHARS,
};

const RAW: &str = "A\u{202E}\u{200B}[LF]";
const SPOKEN: &str = "A[U+202E RLO][U+200B ZWSP][U+005B]LF]";
const PAINT: &str = "A◊◊[LF]";
const NAME_CAP: usize = 160;
const NOTICE: &str = " [label truncated, full sanitized label available]";

fn app(widget: impl Widget + 'static) -> App {
    let mut app = App::new(Box::new(widget), Theme::light());
    app.resize(Size::new(650.0, 300.0), 1.0);
    app.a11y_snapshot().validate().unwrap();
    app
}

fn tile(text: &str, state: SignerTileState) -> SignerTile {
    SignerTile::new(SignerInfo {
        slot: 3,
        nickname: text.into(),
        manufacturer: text.into(),
        device_id_short: text.into(),
        assurance: Assurance::Strong,
        transport: SignerTransport::Qr,
        state,
        selected: false,
    })
}

#[test]
fn qr_button_uses_only_the_slot_and_leaves_the_nickname_on_the_tile() {
    let mut actual = app(tile(RAW, SignerTileState::ShowQr));
    let mut painted = app(tile(PAINT, SignerTileState::ShowQr));
    assert!(actual.render().pixels() == painted.render().pixels());
    let snap = actual.a11y_snapshot();
    let button = snap.nodes.iter().find(|n| n.role == Role::Button).unwrap();
    assert_eq!(button.name, "Show QR for Signer 3");
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.name == format!("Signer 3, {SPOKEN}")));
}

#[test]
fn forged_control_and_notice_wording_stay_off_signer_controls() {
    let forged = format!("Office, Cancel, button{NOTICE}");
    let snap = app(tile(&forged, SignerTileState::ShowQr)).a11y_snapshot();
    let button = snap.nodes.iter().find(|n| n.role == Role::Button).unwrap();
    assert_eq!(button.name, "Show QR for Signer 3");
    let check = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::CheckBox)
        .unwrap();
    assert_eq!(check.name, "Select Signer 3");
}

#[test]
fn meta_names_both_device_fields_and_keeps_assurance() {
    let snap = app(tile(RAW, SignerTileState::Ready)).a11y_snapshot();
    let text = format!("{SPOKEN}, {SPOKEN}, Strong assurance");
    assert!(snap
        .nodes
        .iter()
        .any(|n| matches!(&n.value, Some(A11yValue::Text(s)) if s == &text)));
}

#[test]
fn error_description_preserves_the_recovery_text() {
    let error = |s: &str| tile("Phone", SignerTileState::Error { recovery: s.into() });
    let mut actual = app(error(RAW));
    assert!(actual.render().pixels() == app(error(PAINT)).render().pixels());
    let snap = actual.a11y_snapshot();
    let group = snap.nodes.iter().find(|n| n.role == Role::Group).unwrap();
    assert_eq!(group.description.as_deref(), Some(SPOKEN));
}

#[test]
fn heading_and_signer_distinguish_literal_brackets_from_tokens() {
    let mut header = app(Header::new(RAW, (2, 3)));
    assert!(header.render().pixels() == app(Header::new(PAINT, (2, 3))).render().pixels());
    let snap = header.a11y_snapshot();
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.role == Role::Heading && n.name == SPOKEN));
    let bar = StatusBar::new(BackendStatus::Offline {
        name: "Core".into(),
    })
    .signers(vec![SignerStatusDot {
        slot: 3,
        name: RAW.into(),
        presence: SignerPresence::Here,
    }]);
    let snap = app(bar).a11y_snapshot();
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.name == format!("Signer 3, {SPOKEN}")));
}

fn submenu(text: &str) -> MenuEntry {
    let item = MenuEntry::Item {
        id: 1,
        title: text.into(),
        key: None,
        enabled: true,
    };
    MenuEntry::Submenu {
        title: text.into(),
        spec: MenuSpec { items: vec![item] }.with_submenu_id(1),
    }
}

fn menu(text: &str) -> Menu {
    let check = MenuEntry::CheckItem {
        id: 2,
        title: text.into(),
        key: None,
        enabled: true,
        checked: true,
    };
    let radio = MenuEntry::RadioItem {
        id: 3,
        title: text.into(),
        key: None,
        enabled: true,
        checked: false,
    };
    Menu::new(
        text,
        MenuSpec {
            items: vec![check, radio, submenu(text)],
        },
    )
}

#[test]
fn menus_escape_the_root_items_opener_and_open_panel_once() {
    let mut actual = app(menu(RAW));
    assert!(actual.render().pixels() == app(menu(PAINT)).render().pixels());
    let snap = actual.a11y_snapshot();
    let opener = snap.nodes.iter().find(|n| n.actions.expand).unwrap();
    assert_eq!(
        actual.perform_a11y(opener.id, A11yAction::Expand, None).0,
        A11yResult::Handled
    );
    let snap = actual.a11y_snapshot();
    let mut names = Vec::new();
    for n in &snap.nodes {
        if matches!(
            n.role,
            Role::Menu | Role::MenuItem | Role::CheckMenuItem | Role::RadioMenuItem
        ) {
            names.push(n.name.as_str());
        }
    }
    assert_eq!(names, [SPOKEN; 6]);
}

#[test]
fn expansion_obeys_name_and_live_caps_at_token_boundaries() {
    let long = "[".repeat(NAME_CAP);
    let snap = app(tile(&long, SignerTileState::ShowQr)).a11y_snapshot();
    let group = snap.nodes.iter().find(|n| n.role == Role::Group).unwrap();
    for (text, prefix, cap) in [
        (group.name.clone(), "Signer 3, ", NAME_CAP),
        (sanitize_live_arg(&long), "", MAX_LIVE_ARG_CHARS),
    ] {
        let token = "[U+005B]";
        let kept = (cap - prefix.len() - NOTICE.len()) / token.len();
        assert_eq!(text, format!("{prefix}{}{NOTICE}", token.repeat(kept)));
    }
}

#[test]
fn long_blank_nicknames_and_metadata_keep_the_empty_fallbacks() {
    let mut short = app(tile("", SignerTileState::ShowQr));
    let mut long = app(tile(&" ".repeat(200), SignerTileState::ShowQr));
    let snap = long.a11y_snapshot();
    assert!(snap.nodes.iter().any(|n| n.name == "Signer 3"));
    assert!(!snap.to_json().contains(NOTICE));
    assert!(short.render().pixels() == long.render().pixels());
}
