use super::*;
use ofw_ui::{Rect, Theme};

const NOTE: &str = "Use this address for one payment.";
fn request(scale: f32, backing: f32) -> App {
    let mut app = receive(fixtures::normal());
    app.set_theme(Theme::light().with_text_scale(scale));
    app.resize(MIN_SIZE, backing);
    let row = node(&app, Role::Row, "Row 1").id;
    act(&mut app, row, A11yAction::Press);
    app
}
fn visible(app: &App, r: Rect) {
    let area = node(app, Role::Main, "Receive").bounds;
    assert!(
        !r.is_empty()
            && r.y >= area.y - 0.01
            && r.bottom() <= area.bottom() + 0.01
            && r.right() <= area.right() + 0.01,
        "{r:?} vs {area:?}"
    );
}
#[test]
fn detail_height_follows_the_actual_controls() {
    for backing in [1.0, 2.0] {
        for scale in [1.25, 1.4, 1.5, 2.0] {
            let mut app = request(scale, backing);
            let addr = node(&app, Role::Text, "Receiving address");
            assert_eq!(addr.text.unwrap().char_bounds.len(), 62);
            for name in [COPY, GROUPS, "New request"] {
                let target = node(&app, Role::Button, name);
                assert!(target.bounds.h >= 24.0, "{name} {:?}", target.bounds);
                act(&mut app, target.id, A11yAction::Focus);
                visible(&app, node(&app, Role::Button, name).bounds);
            }
        }
    }
}
#[test]
fn copy_explains_single_use() {
    assert_eq!(
        node(&request(1.0, 1.0), Role::Button, COPY)
            .description
            .as_deref(),
        Some(NOTE)
    );
}
#[test]
fn opening_shows_single_use_with_a_scannable_code() {
    for backing in [1.0, 2.0] {
        for scale in [2.0, 1.5, 1.4, 1.25, 1.2, 1.0] {
            let mut app = request(scale, backing);
            let note = app
                .a11y_snapshot()
                .nodes
                .into_iter()
                .find(|n| n.value == Some(A11yValue::Text(NOTE.into())))
                .unwrap();
            visible(&app, note.bounds);
            visible(&app, node(&app, Role::Button, COPY).bounds);
            let address = node(&app, Role::Text, "Receiving address")
                .text
                .unwrap()
                .value;
            visible(&app, image(&app, &address).bounds);
            scan(&mut app, &address, backing);
        }
    }
}
fn reflow(app: &mut App, name: &str) {
    let id = node(app, Role::Button, name).id;
    act(app, id, A11yAction::Focus);
    let _ = app.take_a11y_events();
    for scale in [2.0, 1.1, 1.5, 1.0] {
        app.set_theme(Theme::light().with_text_scale(scale));
        assert!(app.take_a11y_events().iter().all(
            |e| !matches!(e,ofw_ui::A11yEvent::Announcement(a) if a.text.starts_with("Payment "))
        ));
        assert_eq!(app.focus(), Some(id), "{name}");
        visible(app, node(app, Role::Button, name).bounds);
    }
}
#[test]
fn every_request_control_retains_focus_across_reflow() {
    let mut app = request(1.0, 1.0);
    for name in [COPY, GROUPS, "New request"] {
        reflow(&mut app, name);
    }
}
#[test]
fn each_receipt_is_announced_only_on_transition() {
    let mut app = request(1.0, 1.0);
    let index = fixtures::normal()
        .issuance
        .highest_issued(Chain::Receive)
        .unwrap();
    let _ = ofw_app::mark_paid(&mut app, index);
    assert!(text(&app, "Payment detected"));
    reflow(&mut app, "New request");
    let _ = ofw_app::confirm_payment(&mut app, index);
    assert!(text(&app, "Payment received"));
    reflow(&mut app, "New request");
}
