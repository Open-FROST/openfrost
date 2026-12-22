//! Keep the deliberately accepted mark outside other concurrent allocation scans.
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

use ofw_ui::{A11yAction, App, Event, TextField, Theme, Widget};
use wipe_scan::{frees_unwiped_secret, secret_string};

#[test]
fn checking_a_composed_replacement_wipes_the_temporary_base() {
    let input = TextField::new().with_validator(|s| {
        if s.ends_with('!') {
            Err("Refused.")
        } else {
            Ok(())
        }
    });
    let id = input.id();
    let mut app = App::new(Box::new(input), Theme::light());
    let _ = app.set_focus(Some(id));
    let text = secret_string();
    let end = text.chars().count();
    app.handle(Event::ImePreedit { text, caret: end });
    let _ = app.update_root(|root, _| {
        let field = (root as &mut dyn std::any::Any)
            .downcast_mut::<TextField>()
            .unwrap();
        let replace = A11yAction::InsertText {
            at: end,
            text: "!".into(),
        };
        assert!(!frees_unwiped_secret(|| {
            let extra = Some(ofw_ui::A11yValue::Text(secret_string().into()));
            field.perform_a11y(id, replace, extra);
            assert!(!wipe_scan::secret_is_live());
        }));
        assert!(!field.has_preedit());
    });
}
