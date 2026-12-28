use super::*;
use ofw_app::replace_snapshot;

const CHANGED: &str = "Payment changed. Review it again.";
const FINISH: &str = "Finish editing the field first.";

fn changed() -> (App, WalletSnapshot) {
    let mut app = example();
    let mut w = fixtures::normal();
    w.coins.clear();
    let _ = replace_snapshot(&mut app, w.clone());
    assert!(text(&app, CHANGED));
    (app, w)
}

#[test]
fn a_changed_payment_still_says_so_after_leaving_send() {
    for page in ["Settings", "Transactions", "Signers"] {
        for refresh in [false, true] {
            let (mut app, w) = changed();
            open(&mut app, page);
            if refresh {
                let _ = replace_snapshot(&mut app, w);
            }
            open(&mut app, "Send");
            assert!(text(&app, CHANGED), "{page}, refresh {refresh}");
            fill(&mut app, "Amount 1 in sats", "1");
            assert!(!text(&app, CHANGED));
        }
    }
}

#[test]
fn an_exhausted_address_pool_still_says_so_after_leaving_send() {
    let message = "No fresh demo addresses remain.";
    let w = super::warnings::exhausted();
    let mut app = wallet(w.clone());
    for name in ["Send", "Fill example", "Review", "Settings"] {
        open(&mut app, name);
    }
    let _ = replace_snapshot(&mut app, w);
    open(&mut app, "Send");
    assert!(text(&app, message));
    open(&mut app, "Add recipient");
    assert!(!text(&app, message));
}

#[test]
fn finish_goes_with_the_fields_that_held_the_mark() {
    let mut app = start(1.);
    super::composition::mark(&mut app, "Amount 1 in sats");
    open(&mut app, "Review");
    assert!(text(&app, FINISH));
    open(&mut app, "Settings");
    open(&mut app, "Send");
    assert!(!text(&app, FINISH));
}
