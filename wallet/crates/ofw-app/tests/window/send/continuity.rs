use super::*;
use ofw_app::replace_snapshot;

#[test]
fn health_dates_keep_partial_signatures() {
    let mut app = prepared();
    open(&mut app, "Sign as 1");
    let next = node(&app, Role::Button, "Sign as 3").id;
    let mut w = fixtures::normal();
    for i in [1, 0, 2] {
        w.signers[i].last_health_check = Some("21 Dec 2026".into());
        let _ = replace_snapshot(&mut app, w.clone());
        check(&app);
        assert!(text(&app, "Signed"));
        assert_eq!(node(&app, Role::Button, "Sign as 3").id, next);
    }
    open(&mut app, "Sign as 3");
    assert!(present(&app, "Broadcast"));
}

#[test]
fn matching_nicknames_show_the_slot_device_and_check_at_both_sizes() {
    for scale in [1., 2.] {
        let mut w = fixtures::normal();
        w.signers[1].name = w.signers[0].name.clone();
        w.signers[1].kind = w.signers[0].kind;
        let mut app = wallet(w);
        app.set_theme(Theme::light().with_text_scale(scale));
        app.resize(MIN_SIZE, 1.);
        for step in ["Send", "Fill example", "Review"] {
            open(&mut app, step);
        }
        fill(&mut app, "Transaction label", "Lunch");
        open(&mut app, "Choose signers");
        for label in [
            "Signer 1",
            "Signer 2",
            "Frostsnap Gen 1",
            "Acme S1",
            "Checked",
            "Not checked",
        ] {
            assert!(text(&app, label), "missing {label} at {scale}");
        }
    }
}
