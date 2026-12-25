use super::*;

/// S-015. The command cannot clear the initialized dialog beneath the popup.
#[test]
fn command_clear_stays_in_the_popup() {
    for keyboard in [true, false] {
        let [sheet, heading, ok] = ids();
        let mut d = dialog(Column::new(), sheet, heading, &[ok]).focus_heading_first(true);
        let _ = d.open_from(None);
        let mut app = screen(MenuLayer::new(d));
        check(&mut app, Some(heading), &[]);
        update(&mut app, |p: &mut MenuLayer| {
            *p.menu_mut() =
                Menu::new("Ctx", command()).on_command(|m, _, cx| cx.request_focus(m, None));
            let _ = p.open_at("Ctx", command(), Point::ZERO, None);
        });
        let item = named(&app, "Run");
        let menu = app.focus().unwrap();
        let _ = app.take_a11y_events();
        if keyboard {
            let _ = press(&mut app, Key::Enter);
        } else {
            action(&mut app, item, A11yAction::Press);
        }
        let events = closed(menu, item, &[sheet, heading, ok], heading);
        check(&mut app, Some(heading), &events);
    }
}
