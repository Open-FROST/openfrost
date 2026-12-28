use super::*;

const SHORT: Size = Size::new(220.0, 60.0);
const TALL: Size = Size::new(220.0, 380.0);

fn hidden(bg: impl Widget, opener: NodeId) -> (App, Rc<Cell<bool>>, [NodeId; 3]) {
    let nodes @ [sheet, heading, ok] = ids();
    let mut d = dialog(Column::new(), sheet, heading, &[ok]);
    let _ = d.open_from(Some(opener));
    let close = Rc::new(Cell::new(false));
    let signal = Rc::clone(&close);
    let mut action = Host::new(vec![Box::new(d)]);
    action.layout = Some(Box::new(move |h| {
        if signal.take() {
            let _ = h.child::<Dialog>(0).close();
        }
    }));
    let header = Header::new("Vault", (2, 3)).with_action(slot::Slot::new(48.0, action));
    let mut app = screen(Host::new(vec![Box::new(bg), Box::new(header)]));
    app.resize(TALL, 1.0);
    assert_eq!(app.focus(), Some(ok));
    app.resize(SHORT, 1.0);
    assert!(app.a11y_snapshot().node(sheet).is_none());
    let _ = app.take_a11y_events();
    (app, close, nodes)
}

#[test]
fn a_dialog_closed_while_clipped_returns_to_its_visible_opener() {
    let [opener] = ids();
    let (mut app, close, _) = hidden(buttons(&[opener]), opener);
    check(&mut app, None, &[]);
    close.set(true);
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(opener), &[FocusChanged(opener)]);
    app.resize(TALL, 1.0);
    check(&mut app, Some(opener), &[]);
}

#[test]
fn a_clipped_dialog_takes_entry_when_it_reappears() {
    let [opener] = ids();
    let (mut app, _, gone) = hidden(buttons(&[opener]), opener);
    check(&mut app, None, &[]);
    let mut events = gone.map(Created).to_vec();
    events.extend(
        app.a11y_snapshot()
            .nodes
            .iter()
            .skip(1)
            .filter(|n| n.role != Role::Header)
            .map(|n| StateChanged(n.id)),
    );
    events.push(FocusChanged(gone[2]));
    app.release_destroyed_a11y(&gone);
    app.resize(TALL, 1.0);
    check(&mut app, Some(gone[2]), &events);
}

#[test]
fn a_hidden_close_cannot_reach_into_the_current_review() {
    let [sheet, heading, approve] = ids();
    let mut review = dialog(Column::new(), sheet, heading, &[approve]).focus_heading_first(true);
    let _ = review.open_from(None);
    let (mut app, close, _) = hidden(review, approve);
    check(&mut app, Some(heading), &[]);
    close.set(true);
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(heading), &[]);
}
