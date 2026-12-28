mod commands;
mod names;
pub(crate) use names::Names;
mod width;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, Column, Dialog, Event, EventCx, Handled,
    LayoutCx, NodeId, PaintCx, Point, Rect, Size, Widget,
};

pub(crate) struct Shell {
    id: NodeId,
    dialog: Dialog,
    size: Size,
    pub names: Names,
    resume: Option<NodeId>,
    widths: width::Widths,
}

impl Shell {
    pub fn new(window: impl Widget + 'static, names: Names) -> Self {
        Self {
            id: NodeId::next(),
            names,
            dialog: Dialog::new(window, Column::new()),
            size: Size::ZERO,
            resume: None,
            widths: Default::default(),
        }
    }
    fn bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }
}

impl Widget for Shell {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inspect();
        self.names.run(&mut self.dialog);
        self.widths.run(&mut self.dialog);
        self.size = self.dialog.layout(cx, max);
        if self.update_chrome() {
            self.size = self.dialog.layout(cx, max);
        }
        self.widths.bind(self.dialog.background_mut());
        self.size
    }
    fn take_effects(&mut self) -> Vec<ofw_ui::AppEffect> {
        use crate::workspace::{child, Workspace};
        let opener = self.dialog.opener();
        opener
            .and_then(|id| child::<Workspace>(self.dialog.background_mut())?.copy_address(id))
            .into_iter()
            .collect()
    }

    fn root_focus_changed(&mut self, focused: Option<NodeId>) {
        use crate::workspace::{child, stops, Workspace};
        if let Some(page) = child::<Workspace>(self.dialog.background_mut()) {
            page.receive.focused = focused;
            if let Some(id) = focused.filter(|id| stops(page).contains(id)) {
                self.resume = Some(id);
            }
        }
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(self.bounds(), &self.dialog);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.command(cx, ev) {
            return Handled::Yes;
        }
        cx.dispatch_child(self.bounds(), &mut self.dialog, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.dialog)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.dialog]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.dialog]
    }
}

impl Shell {
    fn inspect(&mut self) {
        let Some(body) =
            crate::workspace::child::<crate::workspace::Workspace>(self.dialog.background_mut())
        else {
            return;
        };
        if let Some(sheet) = body.settings_sheet() {
            sheet.apply(&mut self.dialog, &mut self.names);
            return;
        }
        if let Some(sheet) = body.signers.sheet() {
            sheet.apply(&mut self.dialog);
            return;
        }
        if let Some(sheet) = body.address_sheet() {
            sheet.apply(&mut self.dialog);
            return;
        }
        if let Some((id, title, text, address)) = body.read_label() {
            self.names.inspect_reader(id, title, text, address);
            return;
        }
        let Some((opener, raw)) = body.inspection() else {
            return;
        };
        self.names.inspect(opener, raw);
    }
}

impl Shell {
    pub fn refresh_signers(
        &mut self,
        mut w: crate::WalletSnapshot,
        focus: Option<NodeId>,
    ) -> Option<NodeId> {
        use crate::workspace::{child, Workspace};
        let opener = self.dialog.opener();
        let root = self.dialog.background_mut();
        let rail = child::<ofw_ui::SideRail>(root)?.id();
        let old = &child::<Workspace>(root)?.signers;
        let mut names = Names::new(&w, Some(&self.names));
        let next = old.refreshed(std::mem::take(&mut w.signers));
        let fallback = old.fallback(&next, opener.or(focus));
        let close = opener.is_some_and(|id| {
            !old.keeps_dialog(&next, id) && !names.retain_dialog(&self.names, id)
        });
        // Retain the actual modal controls, focus and scroll for an unchanged
        // signer. A changed record must never leave old evidence on screen.
        let mut row = crate::window::content(w, &names, next, rail, crate::window::Page::Signers);
        child::<Workspace>(&mut row)?.carry_drafts(child::<Workspace>(root)?);
        Workspace::install(root, row)?;
        self.names = names;
        if close {
            self.dialog.close();
        }
        fallback
    }
}

impl Shell {
    fn update_chrome(&mut self) -> bool {
        use crate::workspace::{child, Workspace};
        let root = self.dialog.background_mut();
        let Some(w) = child::<Workspace>(root) else {
            return false;
        };
        let notice = w.send_notice();
        let posted = w.take_post();
        if let Some((balance, missing)) = posted {
            if let Some(header) = child::<ofw_ui::Header>(root) {
                header.set_balance_sats(Some(crate::window::display_balance(balance)));
            }
            if let Some(rail) = child::<ofw_ui::SideRail>(root) {
                crate::window::update_badge(rail, missing);
            }
        }
        child::<ofw_ui::StatusBar>(root).is_some_and(|bar| bar.set_notice(notice))
            || posted.is_some()
    }
}

impl Shell {
    pub fn refresh_send(
        &mut self,
        mut w: crate::WalletSnapshot,
        focus: Option<NodeId>,
    ) -> Option<NodeId> {
        use crate::workspace::{child, Workspace};
        let opener = self.dialog.opener();
        let root = self.dialog.background_mut();
        let rail = child::<ofw_ui::SideRail>(root)?.id();
        let mut names = Names::new(&w, Some(&self.names));
        let status = opener.is_some_and(|id| names.retain_dialog(&self.names, id));
        let reading = opener.is_some_and(|id| names.retain_reader(&self.names, id));
        let signers = crate::signers::Directory::new(std::mem::take(&mut w.signers));
        let mut row = crate::window::content(w, &names, signers, rail, crate::window::Page::Send);
        let previous = child::<Workspace>(root)?;
        let retained = child::<Workspace>(&mut row)?.adopt_send(previous, opener.or(focus));
        let close = opener.is_some() && !(status || retained && reading);
        Workspace::install(root, row)?;
        self.names = names;
        if close {
            self.dialog.close();
        }
        None
    }
}

impl Shell {
    pub fn refresh_settings(
        &mut self,
        mut w: crate::WalletSnapshot,
        focus: Option<NodeId>,
    ) -> Option<NodeId> {
        use crate::workspace::{child, Workspace};
        let opener = self.dialog.opener();
        let root = self.dialog.background_mut();
        let rail = child::<ofw_ui::SideRail>(root)?.id();
        let mut names = Names::new(&w, Some(&self.names));
        let chrome = opener.is_some_and(|id| names.retain_dialog(&self.names, id));
        // The header and status callbacks must capture the retained queue.
        if let Some(id) = opener {
            names.retain_reader(&self.names, id);
        }
        let signers = crate::signers::Directory::new(std::mem::take(&mut w.signers));
        let mut row =
            crate::window::content(w, &names, signers, rail, crate::window::Page::Settings);
        let previous = child::<Workspace>(root)?;
        let (keep, replacement) =
            child::<Workspace>(&mut row)?.adopt_settings(previous, opener.or(focus));
        Workspace::install(root, row)?;
        self.names = names;
        if opener.is_some() && !chrome && !keep {
            self.dialog.close();
            // Closing queues focus on the old opener. Restore its successor after layout.
            return replacement;
        }
        None
    }
}

impl Shell {
    pub fn close_send_reader(&mut self) {
        if self
            .dialog
            .opener()
            .is_some_and(|id| self.names.reading(id))
        {
            self.dialog.close();
        }
    }
}
