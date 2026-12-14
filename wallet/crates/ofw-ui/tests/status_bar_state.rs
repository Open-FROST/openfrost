#![forbid(unsafe_code)]

//! The status bar keeps the backend state in view and gives each signer slot one identity. The
//! state's first word shares the first line with the backend name however long the name is, the
//! painted text is the measured text, and a slot keeps its node across removal and reorder.

use std::any::Any;

use ofw_ui::{
    A11yKey, App, BackendStatus, NodeId, NodeIdMap, SignerPresence, SignerStatusDot, Size,
    StatusBar, Theme,
};

const WIDTH: f32 = 280.0;
const TALL: f32 = 220.0;

fn frame(backend: BackendStatus, size: Size) -> Vec<u32> {
    let bar = StatusBar::new(backend);
    let mut app = App::new(Box::new(bar), Theme::light().with_text_scale(2.0));
    app.resize(size, 1.0);
    app.render().pixels().to_vec()
}

fn offline(name: &str) -> BackendStatus {
    BackendStatus::Offline { name: name.into() }
}

#[test]
fn status_bar_paints_the_measured_text_of_a_name_with_runs_of_spaces() {
    let size = Size::new(WIDTH, TALL);
    let padded = format!("Core{}", " ".repeat(120));
    let same = frame(offline(&padded), size) == frame(offline("Core"), size);
    assert!(same, "a run of spaces hid the backend state");
}

/// `one_row_height` is the height of a status bar whose summary fits one line.
fn one_row_height() -> f32 {
    let bar = StatusBar::new(offline("Core"));
    let mut app = App::new(Box::new(bar), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(WIDTH, TALL), 1.0);
    let snap = app.a11y_snapshot();
    snap.nodes[0].bounds.h
}

/// `TEXT_X` lies right of the backend icon, whose shape differs by state, so text pixels alone
/// are compared from there.
const TEXT_X: usize = 32;

fn text_pixels(px: &[u32]) -> Vec<u32> {
    let w = WIDTH as usize;
    px.chunks(w)
        .flat_map(|row| row[TEXT_X..].to_vec())
        .collect()
}

#[test]
fn status_bar_keeps_the_state_on_the_first_line_beside_a_long_name() {
    let name = "Long backend ".repeat(12);
    let size = Size::new(WIDTH, one_row_height());
    let connected = BackendStatus::Connected {
        name: name.clone(),
        block_height: 890_000,
    };
    let syncing = BackendStatus::Syncing {
        name,
        current_height: 890_000,
        target_height: 890_123,
    };
    let (a, b) = (frame(connected, size), frame(syncing, size));
    assert!(
        text_pixels(&a) != text_pixels(&b),
        "a long name pushed the state below the bar"
    );
}

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn dot(slot: u16, name: &str) -> SignerStatusDot {
    SignerStatusDot {
        slot,
        name: name.into(),
        presence: SignerPresence::Here,
    }
}

fn slot_nodes(app: &App, slot: u16) -> Vec<(NodeId, String)> {
    let prefix = format!("Signer {slot}, ");
    let snap = app.a11y_snapshot();
    let nodes = snap.nodes.iter().filter(|n| n.name.starts_with(&prefix));
    nodes.map(|n| (n.id, n.name.clone())).collect()
}

#[test]
fn status_bar_gives_each_slot_one_identity_across_removal_and_reorder() {
    let mut ids = NodeIdMap::new();
    let bar = StatusBar::new(offline("Core"))
        .with_id(id(&mut ids, "sb"))
        .signers(vec![dot(1, "Desk"), dot(1, "Desk copy"), dot(2, "Vault")]);
    let mut app = App::with_id_map(Box::new(bar), Theme::light(), ids);
    app.resize(Size::new(600.0, TALL), 1.0);
    let one = slot_nodes(&app, 1);
    assert_eq!(one.len(), 1, "a slot listed twice published twice");
    assert_eq!(one[0].1, "Signer 1, Desk");
    let two = slot_nodes(&app, 2)[0].0;
    let _ = app.update_root(|r, _| {
        let sb = (r as &mut dyn Any).downcast_mut::<StatusBar>().unwrap();
        sb.set_signers(vec![dot(2, "Vault"), dot(1, "Desk copy"), dot(1, "Desk")]);
    });
    assert_eq!(
        slot_nodes(&app, 1),
        vec![(one[0].0, "Signer 1, Desk copy".into())]
    );
    assert_eq!(slot_nodes(&app, 2)[0].0, two);
    app.a11y_snapshot().validate().expect("slots validate");
}
