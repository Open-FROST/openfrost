use super::Shell;
use crate::workspace::{child, stops, Workspace};
use ofw_ui::{Event, EventCx, Key, NodeId, SideRail, StatusBar, Widget};

impl Shell {
    pub(super) fn command(&mut self, cx: &mut EventCx, ev: &Event) -> bool {
        if self.dialog.is_open() {
            return false;
        }
        let root = self.dialog.background_mut();
        let Some(page) = child::<Workspace>(root) else {
            return false;
        };
        if let Event::MouseDown { at, .. } = ev {
            if page.dismiss(*at) {
                cx.request_layout(self);
                return true;
            }
        }
        let Event::Key {
            key,
            mods,
            down: true,
        } = *ev
        else {
            return false;
        };
        self.key(cx, key, mods)
    }
    fn key(&mut self, cx: &mut EventCx, key: Key, mods: ofw_ui::Mods) -> bool {
        let root = self.dialog.background_mut();
        let Some(page) = child::<Workspace>(root) else {
            return false;
        };
        if page.overlay() || mods.ctrl || mods.alt {
            return false;
        }
        if key == Key::F6 && !mods.cmd {
            let content = stops(page);
            return self.cycle(cx, content, mods.shift);
        }
        if key == Key::Char(',') && mods.cmd && !mods.shift {
            page.settings();
            if let Some(rail) = child::<SideRail>(root) {
                let id = rail.id();
                crate::window::settings(rail);
                cx.request_focus(self, Some(id));
                cx.request_layout(self);
                return true;
            }
        }
        false
    }

    fn cycle(&mut self, cx: &mut EventCx, content: Vec<NodeId>, reverse: bool) -> bool {
        let root = self.dialog.background_mut();
        let Some(rail) = child::<SideRail>(root).map(|r| r.id()) else {
            return false;
        };
        let Some(status) = child::<StatusBar>(root).map(|s| s.id()) else {
            return false;
        };
        if let Some(&id) = content.iter().find(|&&id| cx.is_focused(self, id)) {
            self.resume = Some(id);
        }
        let Some(stop) = self
            .resume
            .filter(|id| content.contains(id))
            .or_else(|| content.first().copied())
        else {
            return false;
        };
        let zones = [rail, self.names.opener, stop, status];
        let current = zones
            .iter()
            .position(|&id| cx.is_focused(self, id))
            .unwrap_or_default();
        let step = if reverse { zones.len() - 1 } else { 1 };
        cx.request_focus(self, Some(zones[(current + step) % zones.len()]));
        true
    }
}
