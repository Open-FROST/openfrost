use super::*;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, EventCx, Handled, LayoutCx, PaintCx, Size,
    Widget,
};

struct PanicOnMotion(NodeId, bool);

impl Widget for PanicOnMotion {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        assert_ne!(cx.theme().reduced_motion, self.1, "first motion refresh");
        max
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, _: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}

pub(super) fn initial_refresh_unwind() {
    // SAFETY: NSWorkspace is an AppKit class with a sharedWorkspace class method.
    let class = unsafe { objc_getClass(c"NSWorkspace".as_ptr()) };
    let workspace = msg_id(class, c"sharedWorkspace");
    let reduced = msg_bool(workspace, c"accessibilityDisplayShouldReduceMotion");
    let theme = Theme::light().with_reduced_motion(!reduced);
    let result = std::panic::catch_unwind(|| {
        let widget = PanicOnMotion(NodeId::next(), reduced);
        HeadlessA11y::new_with_workspace_motion(App::new(Box::new(widget), theme))
    });
    assert!(result.is_err());
    let app = App::new(Box::new(Button::new("OK")), theme);
    let mut host = HeadlessA11y::new(app);
    post_display_options(workspace);
    assert_eq!(host.with_app(|a| *a.theme()), theme);
}
