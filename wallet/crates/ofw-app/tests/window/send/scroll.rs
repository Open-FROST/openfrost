use super::*;

fn shown(n: &A11yNode) -> bool {
    let clip = n.clip.unwrap();
    !n.bounds.is_empty() && n.bounds.y >= clip.y && n.bounds.bottom() <= clip.bottom()
}
fn publish(app: &mut App) {
    app.handle(Event::MouseMove {
        at: ofw_ui::Point::ZERO,
        mods: Mods::NONE,
    });
    check(app);
}
#[test]
fn change_amount_is_wholly_paintable_on_a_keyboard_page() {
    for scale in [2., 1.] {
        let mut app = prepared();
        app.set_theme(Theme::light().with_text_scale(scale));
        open(&mut app, "Sign as 1");
        let group = node(&app, Role::Group, "Output 2").id;
        let mut visible = false;
        for _ in 0..12 {
            let snapshot = app.a11y_snapshot();
            let amount = snapshot
                .nodes
                .iter()
                .find(|n| n.name == "Amount" && n.parent == Some(group))
                .unwrap();
            visible |= shown(amount);
            press(&mut app, Key::PageUp);
        }
        assert!(visible, "Skipped change amount at {scale}");
    }
}
#[test]
fn review_sections_and_outputs_scroll_without_stealing_focus() {
    let mut app = example();
    let focus = app.focus();
    for name in ["Outputs", "Output 2", "Output 1", "Transaction", "Inputs"] {
        let n = node(&app, Role::Group, name);
        assert!(n.actions.scroll_to, "{name}");
        act(&mut app, n.id, A11yAction::ScrollTo);
        publish(&mut app);
        assert!(shown(&node(&app, Role::Group, name)), "{name}");
        assert_eq!(app.focus(), focus);
    }
}
#[test]
fn explicit_table_scroll_survives_the_next_publish() {
    for action in [A11yAction::ScrollTo, A11yAction::ScrollToRow(0)] {
        let mut app = start(2.);
        open(&mut app, "Receive");
        let field = node(&app, Role::TextField, "Payment label").id;
        act(&mut app, field, A11yAction::Focus);
        let row = node(&app, Role::Row, "Row 1").id;
        let table = node(&app, Role::Table, "Open requests").id;
        let id = if matches!(action, A11yAction::ScrollTo) {
            row
        } else {
            table
        };
        act(&mut app, id, action);
        let before = node(&app, Role::Row, "Row 1").bounds;
        publish(&mut app);
        assert_eq!(before, node(&app, Role::Row, "Row 1").bounds);
        assert_eq!(app.focus(), Some(field));
    }
}
