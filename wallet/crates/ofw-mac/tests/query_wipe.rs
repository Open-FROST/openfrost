//! Regression test proving that the `NSTextInputClient` substring query lends the focused text
//! from the snapshot, so it frees no unwiped copy of it.

use common::probe::Probe;
use ofw_mac::text_input::{with_substring, Utf16Range};
use ofw_ui::{App, Column, Role, Theme};
use wipe_scan::{frees_unwiped_secret, secret_is_live, secret_string};

mod common;
#[path = "common/wipe_scan.rs"]
mod wipe_scan;

#[test]
fn substring_query_lends_the_text_and_frees_no_copy() {
    let mut secret = secret_string();
    let (field, handle) = Probe::new(Role::TextField, &secret);
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(handle.id)).0);
    let snap = app.a11y_snapshot();
    let whole = Utf16Range::new(0, secret.len());
    ofw_ui::wipe_string(&mut secret);
    let leaked = frees_unwiped_secret(|| {
        let lent = with_substring(&snap, whole, |text, got| (text.len(), got));
        assert_eq!(lent, Some((whole.length, whole)));
        assert!(!secret_is_live(), "the query registers no secret");
    });
    assert!(!leaked, "the substring query freed an unwiped copy");
}
