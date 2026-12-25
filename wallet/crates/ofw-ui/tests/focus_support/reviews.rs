use super::*;

pub enum Review {
    Rebuilt,
    Reopened,
    Replaced,
}

pub fn review(case: Review) {
    let [bg, sheet, heading, approve] = ids();
    let make = || dialog(Button::new("Open").with_id(bg), sheet, heading, &[approve]);
    let first = !matches!(case, Review::Rebuilt);
    let mut lower = make().title("First").focus_heading_first(first);
    let _ = lower.open_from(None);
    let mut app = screen(MenuLayer::new(lower));
    if first {
        assert_eq!(tab(&mut app, false), Handled::Yes);
    }
    assert_eq!(app.focus(), Some(approve));
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at_with_focus("Ctx", command(), Point::ZERO, Some(approve), Some(approve));
    });
    let menu = app.focus().unwrap();
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    update(&mut app, |p: &mut MenuLayer| {
        if !matches!(case, Review::Replaced) {
            let _ = p.close();
        }
        change_review(&case, cast(p.background_mut()), make);
    });
    verify_review(&mut app, case, [menu, item, sheet, heading, approve]);
}

fn change_review(case: &Review, d: &mut Dialog, make: impl FnOnce() -> Dialog) {
    match case {
        Review::Rebuilt => {
            *d = make().title("Review 2").focus_heading_first(true);
            let _ = d.open_from(None);
        }
        Review::Reopened => {
            let _ = d.close();
            d.set_header(DialogKind::Alert, "Second review", "Verify outputs", true);
            let _ = d.open_from(None);
        }
        Review::Replaced => {
            let id = d.content().children()[0].id();
            d.set_header(DialogKind::Alert, "New spend", "Check fee", true);
            d.set_content(Button::new("Choice 0").with_id(id));
        }
    }
}

fn verify_review(app: &mut App, case: Review, [menu, item, sheet, heading, approve]: [NodeId; 5]) {
    let mut events = vec![Destroyed(menu), Destroyed(item)];
    let snap = app.a11y_snapshot();
    let desc = &snap.node(sheet).unwrap().relations.described_by;
    let names = [NameChanged(sheet), NameChanged(heading)];
    if matches!(case, Review::Replaced) {
        check(
            app,
            Some(menu),
            &[Created(desc[0]), names[0].clone(), names[1].clone()],
        );
        assert_eq!(press(app, Key::Escape), Handled::Yes);
        events.extend([sheet, heading, desc[0], approve].map(StateChanged));
    } else {
        events.extend(desc.iter().copied().map(Created));
        events.extend([
            NameChanged(sheet),
            StateChanged(sheet),
            NameChanged(heading),
        ]);
        events.extend([StateChanged(heading), StateChanged(approve)]);
    }
    events.push(FocusChanged(heading));
    check(app, Some(heading), &events);
    assert_eq!(
        get::<Dialog>(get::<MenuLayer>(app.root()).background()).scroll_offset(),
        0.0
    );
}

pub fn password(reopen: bool) {
    let mut map = NodeIdMap::new();
    let pin = map.id_for_key(A11yKey::widget("pin"));
    let field = || SecureTextField::new(32).with_id(pin);
    let [sheet, heading] = ids();
    let mut d = Dialog::new(Button::new("Open"), field())
        .title("Current password")
        .sheet_id(sheet)
        .heading_id(heading);
    let _ = d.open_from(None);
    let mut app = App::with_id_map(Box::new(d), Theme::light(), map);
    check(&mut app, Some(pin), &[]);
    assert!(app.a11y_snapshot().is_secure_focus());
    let count = app.focus_changes();
    update(&mut app, |d: &mut Dialog| {
        if reopen {
            let _ = d.close();
        }
        d.set_header(DialogKind::Standard, "New password", "", false);
        d.set_content(field());
        if reopen {
            let _ = d.open_from(None);
        }
    });
    let names = [NameChanged(sheet), NameChanged(heading)];
    check(&mut app, Some(pin), &names);
    assert_eq!(app.focus_changes(), count + 1);
    assert_eq!(get::<Dialog>(app.root()).scroll_offset(), 0.0);
}

fn secure_modal_transition(open: bool) {
    let field = SecureTextField::new(32);
    let pin = field.id();
    let mut host = Host::new(vec![Box::new(field)]);
    let modal = host.id;
    host.modal = (!open).then_some(false);
    let mut app = screen(host);
    assert!(app.set_focus(Some(pin)).0);
    check(&mut app, Some(pin), &[FocusChanged(pin)]);
    let before = app.focus_changes();
    let root = app.a11y_snapshot().root;
    update(&mut app, |h: &mut Host| h.modal = open.then_some(false));
    let event = if open {
        Created(modal)
    } else {
        Destroyed(modal)
    };
    check(&mut app, Some(pin), &[event, Reordered(root)]);
    assert!(app.a11y_snapshot().is_secure_focus());
    assert_eq!(app.focus_changes(), before + 1);
    update(&mut app, |_: &mut Host| {});
    check(&mut app, Some(pin), &[]);
    assert_eq!(app.focus_changes(), before + 1);
}

#[test]
fn opening_a_modal_around_secure_focus_counts_once() {
    secure_modal_transition(true);
}

#[test]
fn closing_a_modal_around_secure_focus_counts_once() {
    secure_modal_transition(false);
}

#[test]
fn moving_focus_into_and_out_of_a_secure_prompt_counts_once_each() {
    let [op, sheet, heading, pin] = ids();
    let d = Dialog::new(buttons(&[op]), SecureTextField::new(32).with_id(pin))
        .sheet_id(sheet)
        .heading_id(heading);
    let mut app = screen(d);
    assert!(app.set_focus(Some(op)).0);
    check(&mut app, Some(op), &[FocusChanged(op)]);
    let before = app.focus_changes();
    update(&mut app, |d: &mut Dialog| {
        let _ = d.open_from(Some(op));
    });
    check(&mut app, Some(pin), &opening(sheet, heading, pin, op, pin));
    let opened = app.focus_changes();
    update(&mut app, |d: &mut Dialog| {
        let _ = d.close();
    });
    let mut events = vec![Destroyed(sheet), Destroyed(heading), Destroyed(pin)];
    events.extend([StateChanged(op), FocusChanged(op)]);
    check(&mut app, Some(op), &events);
    assert_eq!([opened, app.focus_changes()], [before + 1, before + 2]);
}
