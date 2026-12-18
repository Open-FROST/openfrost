//! Regression test proving that the `NSTextInputClient` substring query lends the focused text
//! from the snapshot, so it frees no unwiped copy of it.

/// `PREFIX` and `SUFFIX` surround the marker in the field, so the query asks for exactly the
/// marker at a nonzero offset, and any copy of the requested slice holds the whole marker the
/// scan looks for.
const PREFIX: &str = "pre-";
const SUFFIX: &str = "-post";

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
    let mut text = format!("{PREFIX}{secret}{SUFFIX}");
    let (field, handle) = Probe::new(Role::TextField, &text);
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(handle.id)).0);
    let snap = app.a11y_snapshot();
    let marker = Utf16Range::new(PREFIX.len(), secret.len());
    ofw_ui::wipe_string(&mut secret);
    ofw_ui::wipe_string(&mut text);
    let info = snap.node(handle.id).and_then(|n| n.text.as_ref());
    let source = &info.expect("the field publishes its text").value[PREFIX.len()..];
    let leaked = frees_unwiped_secret(|| {
        let lent = with_substring(&snap, marker, |text, got| (text.as_ptr(), text.len(), got));
        // The slice must be the snapshot's own bytes, not a copy that a later wipe would hide.
        assert_eq!(lent, Some((source.as_ptr(), marker.length, marker)));
        assert!(!secret_is_live(), "the query registers no secret");
    });
    assert!(!leaked, "the substring query freed an unwiped copy");
}
