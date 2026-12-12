//! Deterministic scenes for `tests/chrome_goldens.rs`.

use super::basics::{id, key};
use super::menu_fix::sample_menu_spec;
use ofw_ui::{
    App, Assurance, BackendStatus, Button, Column, Dialog, DialogKind, Header, Key, Label, Menu,
    Mods, NetworkKind, NodeId, NodeIdMap, Padding, RailItem, Row, SideRail, SignerInfo,
    SignerPresence, SignerStatusDot, SignerTile, SignerTileState, SignerTransport, Size, StatusBar,
    TextStyle, Theme, TxDiagram, TxInput, TxModel, TxOutput,
};

fn shell_rail(ids: &mut NodeIdMap) -> (SideRail, NodeId) {
    let rail_id = id(ids, "shell-rail");
    let items = vec![
        RailItem::new("Transactions").with_id(id(ids, "r-tx")),
        RailItem::new("Send").with_id(id(ids, "r-send")),
        RailItem::new("Receive").with_id(id(ids, "r-recv")),
        RailItem::new("Signers").with_id(id(ids, "r-sign")),
        RailItem::new("Settings").with_id(id(ids, "r-set")),
    ];
    (SideRail::new(items).with_id(rail_id).current(1), rail_id)
}

fn shell_header(ids: &mut NodeIdMap) -> Header {
    let send = Button::new("Send").with_id(id(ids, "shell-send")).primary();
    Header::new("Treasury Vault", (2, 3))
        .with_id(id(ids, "shell-hdr"))
        .network(NetworkKind::Signet, false)
        .balance_sats(Some(125_000_000))
        .with_action(send)
}

pub fn shell_scene() -> App {
    let mut ids = NodeIdMap::new();
    let (rail, rail_id) = shell_rail(&mut ids);
    let body = Column::new().padding(Padding::all(16.0)).push(
        Label::new("Signet demo workspace")
            .with_id(id(&mut ids, "shell-body"))
            .style(TextStyle::Body),
    );
    let main_col = Column::new()
        .push(shell_header(&mut ids))
        .push_flex(1.0, body)
        .push(shell_status(&mut ids));
    let root = Row::new().push(rail).push_flex(1.0, main_col);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids).with_title("Wallet Shell");
    app.resize(Size::new(720.0, 260.0), 1.0);
    let _ = app.set_focus(Some(rail_id));
    app
}

fn dot(slot: u16, name: &str, presence: SignerPresence) -> SignerStatusDot {
    SignerStatusDot {
        slot,
        name: name.into(),
        presence,
    }
}

fn shell_status(ids: &mut NodeIdMap) -> StatusBar {
    let backend = BackendStatus::Connected {
        name: "Electrum".into(),
        block_height: 890_123,
    };
    StatusBar::new(backend)
        .with_id(id(ids, "shell-status"))
        .signers(vec![
            dot(1, "Desk", SignerPresence::Here),
            dot(2, "Phone", SignerPresence::Waiting),
            dot(3, "Vault", SignerPresence::Offline),
        ])
        .nostr_waiting(1)
}

fn mk_signer(
    slot: u16,
    nick: &str,
    strong: bool,
    transport: SignerTransport,
    state: SignerTileState,
    selected: bool,
) -> SignerInfo {
    let assurance = if strong {
        Assurance::Strong
    } else {
        Assurance::Standard
    };
    SignerInfo {
        slot,
        nickname: nick.into(),
        manufacturer: "OpenFROST".into(),
        device_id_short: format!("ab0{slot}..ef0{slot}"),
        assurance,
        transport,
        state,
        selected,
    }
}

fn tile_card(ids: &mut NodeIdMap, key: &str, info: SignerInfo, qr: bool) -> SignerTile {
    let mut t = SignerTile::new(info)
        .with_id(id(ids, key))
        .check_id(id(ids, &format!("{key}-c")));
    if qr {
        t = t.action_button_id(id(ids, &format!("{key}-b")));
    }
    t
}

fn signer_tile_specs() -> [(&'static str, SignerInfo, bool); 4] {
    use SignerTileState::{PlugIn, ShowQr, Signed, Waiting};
    use SignerTransport::{Nostr, Qr, Usb};
    [
        (
            "st-1",
            mk_signer(1, "Desk USB", true, Usb, PlugIn, false),
            false,
        ),
        (
            "st-2",
            mk_signer(2, "Airgap Cam", false, Qr, ShowQr, true),
            true,
        ),
        (
            "st-3",
            mk_signer(3, "Office Phone", false, Nostr, Waiting, true),
            false,
        ),
        (
            "st-4",
            mk_signer(4, "Vault Key", true, Usb, Signed, true),
            false,
        ),
    ]
}

pub fn signer_tiles_scene() -> App {
    let mut ids = NodeIdMap::new();
    let mut root = Column::new().padding(Padding::all(6.0)).gap(5.0);
    for (k, info, qr) in signer_tile_specs() {
        root = root.push(tile_card(&mut ids, k, info, qr));
    }
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids).with_title("Signers");
    app.resize(Size::new(680.0, 300.0), 1.0);
    let _ = app.set_focus(None);
    app
}

fn tx_in(outpoint: &str, value_sats: Option<u64>, addr: &str, label: Option<&str>) -> TxInput {
    TxInput {
        outpoint: outpoint.into(),
        value_sats,
        address_or_script: addr.into(),
        label: label.map(str::to_string),
        sequence: 0xFFFF_FFFD,
        sighash_type: Some("DEFAULT".into()),
    }
}

fn tx_out(
    index: usize,
    value_sats: u64,
    addr: &str,
    change: bool,
    label: Option<&str>,
) -> TxOutput {
    TxOutput {
        index,
        value_sats,
        address: Some(addr.into()),
        script_hex: format!("51200{index}"),
        is_inferred_change: change,
        label: label.map(str::to_string),
    }
}

fn base_tx_model(known_all: bool) -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(560),
        inputs: vec![
            tx_in("abcd0000:0", Some(100_000), "tb1pinput0", Some("Treasury")),
            tx_in(
                "abcd0000:1",
                known_all.then_some(50_000),
                "tb1pinput1",
                None,
            ),
        ],
        outputs: vec![
            tx_out(0, 120_000, "tb1precipient", false, Some("Supplier")),
            tx_out(1, 28_600, "tb1pchange", true, None),
        ],
        warnings: Vec::new(),
    }
}

pub fn tx_flow_scene() -> App {
    let mut ids = NodeIdMap::new();
    let diag = TxDiagram::new(base_tx_model(true)).with_id(id(&mut ids, "tx-flow"));
    let root = Column::new().padding(Padding::all(10.0)).push(diag);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids).with_title("Tx Flow");
    app.resize(Size::new(760.0, 260.0), 1.0);
    app
}

pub fn tx_linear_unknown_scene() -> App {
    let mut ids = NodeIdMap::new();
    let diag = TxDiagram::new(base_tx_model(false)).with_id(id(&mut ids, "tx-lin"));
    let root = Column::new().padding(Padding::all(8.0)).push(diag);
    let theme = Theme::light().with_text_scale(2.0);
    let mut app = App::with_id_map(Box::new(root), theme, ids).with_title("Tx Linear");
    app.resize(Size::new(460.0, 620.0), 1.0);
    app
}

pub fn dialog_modal_scene() -> App {
    let mut ids = NodeIdMap::new();
    let (bg_id, dlg_id) = (id(&mut ids, "d-bg"), id(&mut ids, "d-host"));
    let (sh_id, hd_id) = (id(&mut ids, "d-sheet"), id(&mut ids, "d-head"));
    let (ok_id, cx_id) = (id(&mut ids, "d-ok"), id(&mut ids, "d-cancel"));
    let bg = Column::new()
        .padding(Padding::all(20.0))
        .push(Button::new("Review send").with_id(bg_id));
    let ask = Button::new("Ask selected signers to sign")
        .with_id(ok_id)
        .primary();
    let body = Row::new()
        .gap(8.0)
        .push(Button::new("Cancel").with_id(cx_id))
        .push(ask);
    let mut dlg = Dialog::new(bg, body)
        .with_id(dlg_id)
        .sheet_id(sh_id)
        .heading_id(hd_id)
        .kind(DialogKind::Alert)
        .title("Review transaction request")
        .description("Compare every output, the network and the fee with the signer screen.")
        .focus_heading_first(true);
    let _ = dlg.open_from(Some(bg_id));
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids).with_title("Review Dialog");
    app.resize(Size::new(640.0, 360.0), 1.0);
    app
}

pub fn menu_open_scene() -> App {
    let mut ids = NodeIdMap::new();
    let mid = id(&mut ids, "g-menu");
    let menu = Menu::new("Coin actions", sample_menu_spec()).with_id(mid);
    let root = Column::new().padding(Padding::all(12.0)).push(menu);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids).with_title("Open Menu");
    app.resize(Size::new(420.0, 280.0), 1.0);
    let _ = app.set_focus(Some(mid));
    app.handle(key(Key::End, Mods::NONE));
    app.handle(key(Key::Right, Mods::NONE));
    app
}
