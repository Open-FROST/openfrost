#![forbid(unsafe_code)]

pub mod focus_support;
use focus_support::*;
use ofw_ui::A11yEvent::*;
use ofw_ui::*;

#[test]
fn no_opener_close_yields_to_replacement() {
    let [old, title, approve, new, heading, ok] = ids();
    let next = dialog(Button::new("Open"), new, heading, &[ok]);
    let mut current = dialog(next, old, title, &[approve]);
    let _ = current.open_from(None);
    let mut app = screen(current);
    update(&mut app, |d: &mut Dialog| {
        let _ = d.close();
        let _ = cast::<Dialog>(d.background_mut()).open_from(None);
    });
    let mut events = vec![Destroyed(old), Destroyed(title), Destroyed(approve)];
    events.extend([
        Created(new),
        Created(heading),
        Created(ok),
        FocusChanged(ok),
    ]);
    check(&mut app, Some(ok), &events);
}

#[test]
fn covered_close_preserves_upper_focus() {
    let [lower, heading, ok, upper, title, approve] = ids();
    let mut under = dialog(Button::new("Open"), lower, heading, &[ok]);
    let _ = under.open_from(None);
    let mut top = dialog(under, upper, title, &[approve]);
    let _ = top.open_from(None);
    let mut app = screen(top);
    update(&mut app, |d: &mut Dialog| {
        let _ = cast::<Dialog>(d.background_mut()).close();
    });
    check(
        &mut app,
        Some(approve),
        &[Destroyed(lower), Destroyed(heading), Destroyed(ok)],
    );
}

#[path = "focus_support/locking.rs"]
mod locking;
use locking::*;

/// S-002. Closing on unlock uses the last unlocked return stop.
#[test]
fn unlock_restores_last_published_target() {
    for release in [false, true] {
        lock_popup(release);
        lock_dialog(release, false);
    }
}

/// S-003. A close during the lock has already spent its intent.
#[test]
fn locked_close_does_not_replay() {
    lock_dialog(false, true);
}

/// S-007. The structural top traps Tab, including an empty or disabled host.
#[test]
fn tab_stays_inside_the_top_modal() {
    let [child] = ids();
    for stops in [&[child][..], &[]] {
        let mut app = screen(
            Column::new()
                .push(Button::new("Open"))
                .push(Host::modal(stops, true)),
        );
        let target = stops.first().copied();
        let _ = app.set_focus(target);
        let _ = app.take_a11y_events();
        assert_eq!(tab(&mut app, false), Handled::Yes);
        check(&mut app, target, &[]);
    }
}

/// S-008. The structural top cuts off restores even when ineligible for entry.
#[test]
fn lower_named_clear_cannot_cross_disabled_modal() {
    let [op, child] = ids();
    let p = popup(buttons(&[op]), Some(op), None);
    let menu = p.menu().id();
    let mut app = screen(Host::new(vec![Box::new(p)]));
    let item = named(&app, "Run");
    update(&mut app, |h: &mut Host| {
        h.children.push(Box::new(Host::modal(&[child], true)))
    });
    assert!(app.set_focus(Some(child)).0);
    let _ = app.take_a11y_events();
    update(&mut app, |h: &mut Host| {
        let _ = h.child::<MenuLayer>(0).close();
    });
    check(&mut app, Some(child), &[Destroyed(menu), Destroyed(item)]);
}

#[path = "focus_support/reviews.rs"]
mod reviews;
use reviews::*;

/// S-004. Fresh instances can reuse every published id.
#[test]
fn reconstructed_review_rejects_stale_approval() {
    review(Review::Rebuilt);
}

/// S-005. A retained sheet has a new opening after a close.
#[test]
fn reopened_review_rejects_stale_approval() {
    review(Review::Reopened);
}

/// S-006. A popup must remember which review supplied its stop.
#[test]
fn covered_content_replacement_invalidates_later_restore() {
    review(Review::Replaced);
}

/// S-021. A new password prompt breaks a key batch even on the same id.
#[test]
fn secure_prompt_replacement_counts_as_a_focus_change() {
    password(false);
    password(true);
}

#[path = "focus_support/requests.rs"]
mod requests;
use requests::*;

/// S-009. Invalid requests yield to earlier candidates and new dialogs.
#[test]
fn rejected_requests_fall_through_in_order() {
    tiers();
    cancel_opens_next();
}

/// S-010. Action callbacks keep their pre-layout authority.
#[test]
fn closing_or_removed_action_source_can_request_focus() {
    cancel_callback();
    button_callback(true);
}

/// S-011. Preserve the callback's earlier valid request on every activation path.
#[test]
fn callback_keeps_all_requests() {
    for path in [Activation::Action, Activation::Enter, Activation::Click] {
        command_callback(path);
    }
    button_callback(false);
}

/// S-012. Only the action's publisher can supply a direct focus target.
#[test]
fn sibling_cannot_redirect_composite_focus() {
    direct_composite();
}

/// S-013. A covered or unplaced widget has no authority to clear.
#[test]
fn widget_request_needs_placement_and_modal_reach() {
    covered_request(false);
    covered_request(true);
    unbuilt_request();
}

/// S-014. A plain screen accepts both drains from placed widgets.
#[test]
fn plain_widget_requests_survive_action_and_update() {
    let [sign] = ids();
    let mut source = Host::new(vec![]);
    let id = source.id;
    source.press = Some(sign);
    let root = Host::new(vec![Box::new(source), Box::new(buttons(&[sign]))]);
    let mut app = screen(root);
    let (_, fx) = app.perform_a11y(id, A11yAction::Press, None);
    assert!(fx.contains(&AppEffect::Redraw));
    check(&mut app, Some(sign), &[FocusChanged(sign)]);
    assert!(app.set_focus(None).0);
    let _ = app.take_a11y_events();
    update(&mut app, |h: &mut Host| h.request.set(Some(Some(sign))));
    check(&mut app, Some(sign), &[FocusChanged(sign)]);
}

#[path = "focus_support/traversal.rs"]
mod traversal;
use traversal::*;

/// S-015. A trigger cannot clear a newly opened dialog.
#[test]
fn trigger_clear_stops_at_new_modal() {
    new_dialog(Trigger::Press);
    new_dialog(Trigger::Enter);
}

/// S-016. A pre-layout drain sees the scope before dismissal.
#[test]
fn covered_sibling_cannot_interrupt_escape() {
    let [sheet, heading, b] = ids();
    let q = Host::new(vec![]);
    let request = q.request.clone();
    let mut d = Dialog::new(Button::new("Open"), buttons(&[b]).push(q))
        .sheet_id(sheet)
        .heading_id(heading);
    let _ = d.open_from(None);
    let mut p = MenuLayer::new(d);
    let menu = p.open_at("Ctx", command(), Point::ZERO, Some(b));
    let mut app = screen(p);
    let item = named(&app, "Run");
    request.set(Some(None));
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check(
        &mut app,
        Some(b),
        &closed(menu, item, &[sheet, heading, b], b),
    );
}

/// S-017. Composition cancel reaches the background without giving it focus authority.
#[test]
fn covered_composition_cancel_cannot_change_focus() {
    cancel_composition(true);
    cancel_composition(false);
}

/// S-018. A disabled successor drops out before traversal.
#[test]
fn tab_uses_the_order_after_layout() {
    let [a, b, c] = ids();
    let flag = std::rc::Rc::new(std::cell::Cell::new(false));
    let disable = flag.clone();
    let first = on_tab(a, move |_, _| disable.set(true));
    let mut root = change_on_layout(first, flag, |h| h.child::<Button>(1).set_disabled(true));
    root.children.push(Box::new(Button::new("B").with_id(b)));
    root.children.push(Box::new(buttons(&[c])));
    let mut app = screen(root);
    assert!(app.set_focus(Some(a)).0);
    let before = app.focus_changes();
    let _ = app.take_a11y_events();
    assert_eq!(tab(&mut app, false), Handled::Yes);
    check(
        &mut app,
        Some(c),
        &[StateChanged(b), StateChanged(a), FocusChanged(c)],
    );
    assert_eq!(app.focus_changes(), before + 1);
}

/// S-019. Use directional survivors and respect a new review's heading.
#[test]
fn traversal_handles_disappearance_clear_and_new_modal() {
    for shift in [false, true] {
        for replace in [false, true] {
            vanished(shift, replace);
        }
    }
    cleared();
    new_dialog(Trigger::BackTab);
}

/// S-020. An empty order defers entry and immediately relinquishes the background.
#[test]
fn empty_entry_waits_for_the_first_stop() {
    let [bg, sheet, heading, ok] = ids();
    let b = Button::new("OK").with_id(ok).disabled(true);
    let d = Dialog::new(buttons(&[bg]), b)
        .sheet_id(sheet)
        .heading_id(heading);
    let mut h = Host::new(vec![Box::new(d)]);
    h.stops.push(heading);
    let mut app = screen(h);
    assert!(app.set_focus(Some(bg)).0);
    let _ = app.take_a11y_events();
    let root = app.a11y_snapshot().root;
    update(&mut app, |h: &mut Host| {
        let _ = h.child::<Dialog>(0).open_from(Some(bg));
    });
    let events = opening(sheet, heading, ok, bg, root);
    check(&mut app, None, &events);
    let host = get::<Host>(app.root());
    assert_eq!(get::<Dialog>(&*host.children[0]).scroll_offset(), 0.0);
    update(&mut app, |h: &mut Host| {
        cast::<Button>(h.child::<Dialog>(0).content_mut()).set_disabled(false);
    });
    check(
        &mut app,
        Some(ok),
        &[StateChanged(heading), StateChanged(ok), FocusChanged(ok)],
    );
}
