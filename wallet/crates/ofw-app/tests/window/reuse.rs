use super::*;
use ofw_app::Reuse;

const AMBER: u32 = 0xFF8A5200;
const WARNING: &str = "Address reused";
const REASON: &str = "This address received more than one payment.";

fn status(app: &App, row: &str) -> A11yNode {
    let cell = *node(app, Role::Row, row).children.last().unwrap();
    app.a11y_snapshot().node(cell).unwrap().clone()
}

fn amber_pixels(app: &mut App, cell: &A11yNode) -> usize {
    let bounds = cell.bounds.to_device(app.scale());
    let canvas = app.render();
    let mut count = 0;
    for y in bounds.y as u32..(bounds.y + bounds.h) as u32 {
        for x in bounds.x as u32..(bounds.x + bounds.w) as u32 {
            count += usize::from(canvas.pixel(x, y) == AMBER);
        }
    }
    count
}

fn warning_count(app: &mut App, row: &str, size: ofw_ui::Size) -> usize {
    // At 1x the glyphs can consist entirely of antialiased edge pixels.
    app.resize(size, 2.0);
    let cell = status(app, row);
    amber_pixels(app, &cell)
}

#[test]
fn minimum_width_preserves_the_full_reuse_warning_and_the_freeze_state() {
    let mut w = fixtures::normal();
    w.coins[0].reuse = Some(Reuse::RepeatPayments);
    let mut app = on_coins(w);
    press(&mut app, Key::Space);
    for _ in 0..2 {
        let normal = warning_count(&mut app, "Row 1", ofw_app::WINDOW_SIZE);
        let narrow = warning_count(&mut app, "Row 1", ofw_app::MIN_SIZE);
        assert!(normal > 0);
        assert_eq!(narrow, normal);
        press(&mut app, Key::Tab);
        press(&mut app, Key::Enter);
    }
}

#[test]
fn exactly_one_normal_coin_warns_and_explains_why() {
    let w = fixtures::normal();
    let reused: Vec<_> = w
        .coins
        .iter()
        .enumerate()
        .filter(|(_, c)| c.reuse.is_some())
        .collect();
    assert_eq!(reused.len(), 1);
    let row = format!("Row {}", reused[0].0 + 1);
    let mut app = on_coins(w);
    let cell = status(&app, &row);
    assert_eq!(cell.value, Some(A11yValue::Text(WARNING.into())));
    assert_eq!(cell.description.as_deref(), Some(REASON));
    assert!(warning_count(&mut app, &row, ofw_app::WINDOW_SIZE) > 0);
}

#[test]
fn the_second_payment_triggers_the_warning_even_on_an_unlabeled_coin() {
    let mut w = fixtures::normal();
    for (coin, n) in w.coins.iter_mut().zip([0, 1, 1, 2, u32::MAX]) {
        coin.reuse = (n > 1).then_some(Reuse::RepeatPayments);
    }
    let mut app = on_coins(w);
    for name in ["Row 1", "Row 2", "Row 3"] {
        let cell = status(&app, name);
        assert!(cell.description.is_none());
        assert_eq!(warning_count(&mut app, name, ofw_app::WINDOW_SIZE), 0);
    }
    assert!(row_has(&app, "Row 4", "Needs a label"));
    for name in ["Row 4", "Row 5"] {
        assert!(row_has(&app, name, WARNING));
        assert_eq!(status(&app, name).description.as_deref(), Some(REASON));
    }
}

#[test]
fn a_reuse_warning_survives_freezing_sorting_and_unfreezing() {
    for (reason, expected) in [
        (Reuse::RepeatPayments, REASON),
        (
            Reuse::MultipleOutputs,
            "One transaction sent several outputs to this address.",
        ),
    ] {
        sorted_reuse(reason, expected);
    }
}

fn sorted_reuse(reason: Reuse, expected: &str) {
    let mut w = fixtures::normal();
    w.coins[0].reuse = Some(reason);
    let mut app = on_coins(w);
    press(&mut app, Key::Space);
    let cell = status(&app, "Row 1");
    press(&mut app, Key::Tab);
    press(&mut app, Key::Enter);
    let head = node(&app, Role::ColumnHeader, "Status").id;
    act(&mut app, head, A11yAction::Press);
    let frozen = app.a11y_snapshot().node(cell.id).unwrap().clone();
    assert_eq!(frozen.description.as_deref(), Some(expected));
    assert!(
        matches!(&frozen.value, Some(A11yValue::Text(s)) if s.contains(WARNING) && s.contains("frozen"))
    );
    assert!(amber_pixels(&mut app, &frozen) > 0);
    let button = node(&app, Role::Button, "Unfreeze").id;
    act(&mut app, button, A11yAction::Press);
    let snap = app.a11y_snapshot();
    let thawed = snap.node(cell.id).unwrap();
    assert_eq!(thawed.description.as_deref(), Some(expected));
    assert_eq!(thawed.value, Some(A11yValue::Text(WARNING.into())));
}
