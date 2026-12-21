use super::*;

/// `EchoingPassword` hides a secure field's contents but echoes them into a text node, the way a
/// careless widget could. The echo sits below the field, or beside the field as a node the field
/// owns and names as its active descendant. A visible label names the field.
struct EchoingPassword {
    id: NodeId,
    echo: NodeId,
    label: NodeId,
    owned: bool,
    text: String,
}

impl EchoingPassword {
    fn new(owned: bool) -> EchoingPassword {
        EchoingPassword {
            id: NodeId::next(),
            echo: NodeId::next(),
            label: NodeId::next(),
            owned,
            text: String::new(),
        }
    }
}

impl Widget for EchoingPassword {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let (Event::Text(typed) | Event::Paste(typed)) = ev else {
            return Handled::No;
        };
        self.text.push_str(typed);
        cx.emit_a11y(
            self,
            A11yEvent::TextChanged {
                id: self.echo,
                range: (0, 0),
                inserted: typed.clone(),
            },
        );
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(160.0, 32.0));
        b.add_leaf(A11yNode::new(
            self.label,
            Role::Text,
            "Device password",
            bounds,
        ));
        let mut field = A11yNode::new(self.id, Role::SecureTextField, "Device password", bounds);
        field.relations.labelled_by.push(self.label);
        let mut echo = A11yNode::new(self.echo, Role::Text, self.text.clone(), bounds);
        echo.text = Some(TextInfo {
            value: self.text.clone(),
            ..TextInfo::default()
        });
        if !self.owned {
            return Some(b.with_node(field, |b| {
                b.add_leaf(echo);
            }));
        }
        field.relations.owns.push(self.echo);
        field.relations.active_descendant = Some(self.echo);
        let id = b.add_leaf(field);
        b.add_leaf(echo);
        Some(id)
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `assert_echo_sealed` types the secret into an `EchoingPassword`. It checks that the echo, its
/// text and its text event never reach the bridge, and that the field keeps its label.
fn assert_echo_sealed(owned: bool) {
    let field = EchoingPassword::new(owned);
    let (id, echo, label) = (field.id, field.echo, field.label);
    let mut app = App::new(Box::new(field), Theme::light());
    app.handle(Event::Text(SECRET.into()));
    let snap = app.a11y_snapshot();
    let node = snap.node(id).expect("the field stays in the tree");
    assert!(
        node.children.is_empty(),
        "the field kept {:?}",
        node.children
    );
    let labelled = Relations {
        labelled_by: vec![label],
        ..Relations::default()
    };
    assert_eq!(node.relations, labelled, "the field kept the wrong links");
    assert!(snap.node(echo).is_none(), "the echo stayed in the tree");
    assert!(!leaks(&snap), "plaintext reached the snapshot");
    snap.validate().expect("published snapshot validates");
    let events = app.take_a11y_events();
    let echoed = |ev: &A11yEvent| matches!(ev, A11yEvent::TextChanged { .. });
    assert!(!events.iter().any(echoed), "the echo's text event stayed");
}

#[test]
fn a_secure_field_publishes_as_a_leaf_without_the_children_that_echo_it() {
    assert_echo_sealed(false);
}

#[test]
fn a_secure_field_drops_the_nodes_it_owns_and_its_links_to_them() {
    assert_echo_sealed(true);
}

#[test]
fn validation_rejects_a_secure_field_with_children() {
    let id = NodeId::next();
    let mut snap = secure_field_snapshot(id);
    let mut echo = A11yNode::new(NodeId::next(), Role::Text, "", snap.nodes[1].bounds);
    echo.parent = Some(id);
    snap.nodes[1].children.push(echo.id);
    snap.nodes.push(echo);
    assert!(
        snap.validate().is_err(),
        "a secure field with a child passed"
    );
}

/// `TangledPassword` puts its secure field in one group and a hint the field owns in another. The
/// hint owns the field's group and its own group in turn, as a careless widget could.
struct TangledPassword {
    field: NodeId,
    field_group: NodeId,
    hint: NodeId,
    hint_group: NodeId,
}

impl Widget for TangledPassword {
    fn id(&self) -> NodeId {
        self.field
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(160.0, 32.0));
        let mut field = A11yNode::new(self.field, Role::SecureTextField, "Device password", bounds);
        field.relations.owns.push(self.hint);
        let mut hint = A11yNode::new(self.hint, Role::Text, "Hint", bounds);
        hint.relations.owns = vec![self.field_group, self.hint_group];
        let group = |id, name| A11yNode::new(id, Role::Group, name, bounds);
        b.with_node(group(self.field_group, "Password"), |b| {
            b.add_leaf(field);
        });
        b.with_node(group(self.hint_group, "Hints"), |b| {
            b.add_leaf(hint);
        });
        None
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn a_secure_field_hides_only_what_it_owns_and_never_its_own_ancestors() {
    let [field, field_group, hint, hint_group] = [(); 4].map(|_| NodeId::next());
    let widget = TangledPassword {
        field,
        field_group,
        hint,
        hint_group,
    };
    let snap = App::new(Box::new(widget), Theme::light()).a11y_snapshot();
    let kept = [field, field_group, hint_group].map(|id| snap.node(id).is_some());
    assert_eq!(kept, [true; 3], "sealing hid a node the field doesn't own");
    assert!(
        snap.node(hint).is_none(),
        "the owned hint stayed in the tree"
    );
    snap.validate().expect("published snapshot validates");
}

#[test]
fn validation_rejects_a_secure_field_that_owns_a_node() {
    let id = NodeId::next();
    let mut snap = secure_field_snapshot(id);
    let mut echo = A11yNode::new(NodeId::next(), Role::Text, "", snap.nodes[1].bounds);
    echo.parent = Some(snap.root);
    snap.nodes[0].children.push(echo.id);
    let echo_id = echo.id;
    snap.nodes.push(echo);
    snap.validate()
        .expect("a field beside a text node is valid");
    snap.nodes[1].relations.owns.push(echo_id);
    assert!(
        snap.validate().is_err(),
        "a secure field that owns a node passed"
    );
}

/// `ReadOnlyPassword` shows a stored password it never lets anyone edit, and records each action
/// that reaches it.
struct ReadOnlyPassword {
    id: NodeId,
    seen: std::rc::Rc<std::cell::RefCell<Vec<A11yAction>>>,
}

impl Widget for ReadOnlyPassword {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(160.0, 32.0));
        let mut node = A11yNode::new(self.id, Role::SecureTextField, "Device password", bounds);
        node.states = States::READ_ONLY;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        self.seen.borrow_mut().push(a);
        A11yResult::Handled
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn a_read_only_secure_field_takes_caret_and_selection_moves_but_no_text() {
    let id = NodeId::next();
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let field = ReadOnlyPassword {
        id,
        seen: seen.clone(),
    };
    let mut app = App::new(Box::new(field), Theme::light());
    let mut perform = |action| app.perform_a11y(id, action, None).0;
    let caret = perform(A11yAction::SetCaret(1));
    let selection = perform(A11yAction::SetSelection(0, 1));
    let insert = perform(A11yAction::InsertText {
        at: 0,
        text: "x".into(),
    });
    assert_eq!(
        (caret, selection, insert),
        (
            A11yResult::Handled,
            A11yResult::Handled,
            A11yResult::Rejected
        )
    );
    let moves = [A11yAction::SetCaret(1), A11yAction::SetSelection(0, 1)];
    assert_eq!(*seen.borrow(), moves, "the widget got the wrong actions");
}
