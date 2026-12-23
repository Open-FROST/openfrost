#![forbid(unsafe_code)]

//! The status bar keeps the backend state in view and gives each signer slot one identity. The
//! whole state shares the first line with the backend name when it fits there, and its first word
//! does however long the name is. The painted text is the measured text, and a slot keeps its node
//! across removal and reorder.

use std::any::Any;

use ofw_ui::{
    A11yKey, App, BackendStatus, NodeId, NodeIdMap, Role, SignerPresence, SignerStatusDot, Size,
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

/// `one_row_height` is the height of the status bar's row, by its role, when its summary fits one
/// line at `width`.
fn one_row_height(width: f32) -> f32 {
    let bar = StatusBar::new(offline("Core"));
    let mut app = App::new(Box::new(bar), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(width, TALL), 1.0);
    let snap = app.a11y_snapshot();
    let row = snap.nodes.iter().find(|n| n.role == Role::StatusBar);
    let h = row.expect("status bar node").bounds.h;
    assert!(h < TALL * 0.5, "the status row filled the window");
    h
}

/// `TEXT_X` lies right of the backend icon, whose shape differs by state, so text pixels alone
/// are compared from there.
const TEXT_X: usize = 32;

/// `first_line_rows` counts the pixel rows down to the last ink of a summary that fits one line,
/// with descenders, so a comparison over them sees the first line alone.
fn first_line_rows(width: f32) -> usize {
    let size = Size::new(width, one_row_height(width));
    let px = frame(offline("Typography"), size);
    let ink = |row: &[u32]| row[TEXT_X..].iter().any(|&p| p != row[TEXT_X]);
    let last = px.chunks(width as usize).rposition(ink);
    last.expect("the summary painted no ink") + 1
}

/// `first_line_change` gives the leftmost and rightmost columns where two backend states paint
/// differently on the status bar's first line at `width`, or `None` when they paint alike.
fn first_line_change(a: BackendStatus, b: BackendStatus, width: f32) -> Option<(usize, usize)> {
    let size = Size::new(width, one_row_height(width));
    let (w, rows) = (width as usize, first_line_rows(width));
    let (a, b) = (frame(a, size), frame(b, size));
    let differs = |x: usize| (0..rows).any(|y| a[y * w + x] != b[y * w + x]);
    let cols: Vec<usize> = (TEXT_X..w).filter(|&x| differs(x)).collect();
    Some((*cols.first()?, *cols.last()?))
}

#[test]
fn status_bar_keeps_the_state_on_the_first_line_beside_a_long_name() {
    let name = "Long backend ".repeat(12);
    let connected = BackendStatus::Connected {
        name: name.clone(),
        block_height: 890_000,
    };
    let syncing = BackendStatus::Syncing {
        name,
        current_height: 890_000,
        target_height: 890_123,
    };
    let change = first_line_change(connected, syncing, WIDTH);
    assert!(
        change.is_some(),
        "a long name pushed the state below the bar"
    );
}

/// `HEIGHT_DIGITS_W` bounds the width of the two digits the heights below swap, at 200% text
/// scale. A name cut short by another amount would move the whole state, a far wider change.
const HEIGHT_DIGITS_W: usize = 48;

#[test]
fn status_bar_shows_a_block_height_change_beside_a_long_name() {
    // The heights swap two digits, so both states take the same room and the name the same cut.
    // Only the painted height can then change the line, and only over those two digits. At 318
    // points the state alone fits the line, with no room left for a space and a cut name. At 315
    // it fits with less than half a point to spare.
    let at = |block_height| BackendStatus::Connected {
        name: "W".repeat(160),
        block_height,
    };
    for width in [600.0, 318.0, 315.0] {
        let change = first_line_change(at(890_000), at(980_000), width);
        let (left, right) =
            change.unwrap_or_else(|| panic!("width {width}: the block height left the line"));
        assert!(
            right - left <= HEIGHT_DIGITS_W,
            "width {width}: more than the height changed, columns {left} to {right}"
        );
    }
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
    nodes.map(|n| (n.id, n.name.to_string())).collect()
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

#[test]
fn width_fit_keeps_an_overwide_backend_accent_on_the_first_line() {
    // The backend name has one point after padding and the icon.
    const NARROW: Size = Size::new(42.0, 400.0);
    let plain = frame(offline("e"), NARROW);
    let accent = frame(offline("e\u{301}"), NARROW);
    let first = first_line_rows(WIDTH) * NARROW.w as usize;
    assert!(plain[..first] != accent[..first]);
    assert!(plain[first..] == accent[first..]);
}
