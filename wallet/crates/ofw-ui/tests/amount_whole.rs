#![forbid(unsafe_code)]

//! An amount is drawn whole or not at all. A window that cuts through an amount hides all of it,
//! and a line too narrow for an amount's digits shows a note in place of part of the number.

use ofw_ui::{App, Canvas, Header, Rect, Size, Theme, TxDiagram, TxInput, TxModel, TxOutput};

/// `NARROW` leaves less room than the digits of one satoshi need, `ROOMY` enough for them.
const NARROW: f32 = 90.0;
const ROOMY: f32 = 220.0;
const TALL: f32 = 420.0;

fn header_app(sats: u64) -> App {
    let hdr = Header::new("Treasury", (2, 3)).balance_sats(Some(sats));
    App::new(Box::new(hdr), Theme::light())
}

fn bounds_of(app: &App, name: &str) -> Rect {
    let snap = app.a11y_snapshot();
    snap.nodes.iter().find(|n| n.name == name).unwrap().bounds
}

/// `pixels_in` copies the canvas pixels of `r` that lie above row `rows`.
fn pixels_in(canvas: &Canvas, r: Rect, rows: u32) -> Vec<u32> {
    let (x0, x1) = (r.x.ceil() as u32, r.right().floor() as u32);
    let (y0, y1) = (r.y.ceil() as u32, (r.bottom().floor() as u32).min(rows));
    let cols = x0..x1.min(canvas.width());
    (y0..y1)
        .flat_map(|y| cols.clone().map(move |x| (x, y)))
        .map(|(x, y)| canvas.pixel(x, y))
        .collect()
}

fn uniform(px: &[u32]) -> bool {
    px.windows(2).all(|w| w[0] == w[1])
}

#[test]
fn header_balance_cut_by_the_window_is_not_drawn_at_any_width() {
    for width in [NARROW, ROOMY] {
        let mut app = header_app(1);
        app.resize(Size::new(width, TALL), 1.0);
        let bal = bounds_of(&app, "Wallet balance");
        assert!(
            !uniform(&pixels_in(app.render(), bal, TALL as u32)),
            "{width}"
        );
        for h in (bal.y.ceil() as u32 + 1)..(bal.bottom().ceil() as u32) {
            app.resize(Size::new(width, h as f32), 1.0);
            // The header's bottom rule takes the last row, so the check stops above it.
            let shown = pixels_in(app.render(), bal, h - 1);
            assert!(
                uniform(&shown),
                "width {width}, height {h} drew part of the balance"
            );
        }
    }
}

fn input(sats: u64) -> TxInput {
    TxInput {
        outpoint: "ab:0".into(),
        value_sats: Some(sats),
        address_or_script: "tb1pin".into(),
        label: None,
        sequence: 0xFFFF_FFFD,
        sighash_type: None,
    }
}

/// `model` spends `sats` and pays `sats - 500` back, so the fee and every other line stay the
/// same whatever `sats` is.
fn model(sats: u64) -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(400),
        inputs: vec![input(sats)],
        outputs: vec![TxOutput {
            index: 0,
            value_sats: sats - 500,
            address: Some("tb1pout".into()),
            script_hex: "5120aa".into(),
            is_inferred_change: false,
            label: None,
        }],
        warnings: Vec::new(),
    }
}

fn diagram_frame(sats: u64, size: Size) -> Vec<u32> {
    let mut app = App::new(Box::new(TxDiagram::new(model(sats))), Theme::light());
    app.resize(size, 1.0);
    app.render().pixels().to_vec()
}

#[test]
fn diagram_amounts_too_wide_for_their_line_draw_no_digits() {
    let narrow = Size::new(NARROW, TALL);
    let hidden = diagram_frame(1_000, narrow) == diagram_frame(2_000, narrow);
    assert!(hidden, "a narrow diagram drew digits");
    let roomy = Size::new(ROOMY, TALL);
    let shown = diagram_frame(1_000, roomy) != diagram_frame(2_000, roomy);
    assert!(shown, "a roomy diagram hid its amounts");
}

/// `differing_rows` lists the rows above `below` where two frames of width `w` differ.
fn differing_rows(a: &[u32], b: &[u32], w: usize, below: usize) -> Vec<usize> {
    (0..below)
        .filter(|&y| a[y * w..(y + 1) * w] != b[y * w..(y + 1) * w])
        .collect()
}

#[test]
fn diagram_amount_cut_by_the_window_is_not_drawn() {
    let mut app = App::new(Box::new(TxDiagram::new(model(1_000))), Theme::light());
    app.resize(Size::new(ROOMY, TALL), 1.0);
    let first = bounds_of(&app, "Input 1").bottom() as usize;
    let tall = Size::new(ROOMY, TALL);
    let (a, b) = (diagram_frame(1_000, tall), diagram_frame(2_000, tall));
    // Inside the first box only its amount differs, so these rows are the amount's glyph rows.
    let rows = differing_rows(&a, &b, ROOMY as usize, first);
    let (top, bottom) = (rows[0], *rows.last().unwrap());
    for h in (top + 1)..=bottom {
        let size = Size::new(ROOMY, h as f32);
        let same = diagram_frame(1_000, size) == diagram_frame(2_000, size);
        assert!(
            same,
            "height {h} drew part of the amount in rows {top}..={bottom}"
        );
    }
}
