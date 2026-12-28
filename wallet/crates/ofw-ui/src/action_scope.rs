//! This module lends live [`crate::App`] state to accessibility actions that run widget callbacks.

use std::cell::RefCell;
use std::sync::OnceLock;

use crate::access::{NodeId, NodeIdMap};
use crate::app_a11y::BuildRecord;
use crate::app_focus::Explicit;
use crate::event::AppEffect;
use crate::event_cx::Entry;
use crate::geometry::Point;
use crate::pointer_capture::PointerCapture;
use crate::render::Fonts;
use crate::theme::Theme;
use crate::widget::{EventCx, EventOutcome};

static ACTION_FONTS: OnceLock<Fonts> = OnceLock::new();
static ACTION_BUILD: OnceLock<BuildRecord> = OnceLock::new();

/// `ActionMeta` holds the copyable application state lent to an accessibility action callback.
#[derive(Clone, Copy)]
pub(crate) struct ActionMeta {
    pub(crate) theme: Theme,
    pub(crate) focused: Option<NodeId>,
    pub(crate) capture: Option<PointerCapture>,
    pub(crate) record: usize,
    pub(crate) origin: Point,
}

struct ActionScope {
    meta: ActionMeta,
    id_map: NodeIdMap,
    build: BuildRecord,
    callbacks: Vec<Explicit>,
}

thread_local! {
    static ACTIVE_SCOPE: RefCell<Option<ActionScope>> = const { RefCell::new(None) };
}

/// `ActionScopeGuard` installs a live action scope and restores `id_map` on return or unwind.
pub(crate) struct ActionScopeGuard<'a> {
    id_map_slot: &'a mut NodeIdMap,
    prev: Option<ActionScope>,
}

impl<'a> ActionScopeGuard<'a> {
    pub(crate) fn take_focus(&self) -> Vec<Explicit> {
        ACTIVE_SCOPE.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .map_or_else(Vec::new, |scope| std::mem::take(&mut scope.callbacks))
        })
    }

    pub(crate) fn enter(
        id_map: &'a mut NodeIdMap,
        build: BuildRecord,
        meta: ActionMeta,
    ) -> ActionScopeGuard<'a> {
        let scope = ActionScope {
            meta,
            id_map: std::mem::take(id_map),
            build,
            callbacks: Vec::new(),
        };
        let prev = ACTIVE_SCOPE.with(|cell| cell.borrow_mut().replace(scope));
        ActionScopeGuard {
            id_map_slot: id_map,
            prev,
        }
    }
}

impl Drop for ActionScopeGuard<'_> {
    fn drop(&mut self) {
        let cur = ACTIVE_SCOPE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let cur = slot.take();
            *slot = self.prev.take();
            cur
        });
        if let Some(scope) = cur {
            *self.id_map_slot = scope.id_map;
        }
    }
}

/// `run_with_action_cx` runs `f` inside the active [`crate::App::perform_a11y`] scope when one is
/// installed, or inside a standalone context when a widget runs directly in a test.
pub(crate) fn run_with_action_cx(
    entry: Entry,
    fallback_theme: Theme,
    f: impl FnOnce(&mut EventCx<'_>),
) -> EventOutcome {
    let scope = ACTIVE_SCOPE.with(|cell| cell.borrow_mut().take());
    match scope {
        Some(scope) => run_scoped(entry, scope, f),
        None => run_standalone(entry, fallback_theme, f),
    }
}

struct RestoreScope(Option<ActionScope>);

impl Drop for RestoreScope {
    fn drop(&mut self) {
        if let Some(scope) = self.0.take() {
            ACTIVE_SCOPE.with(|cell| *cell.borrow_mut() = Some(scope));
        }
    }
}

fn run_scoped(entry: Entry, scope: ActionScope, f: impl FnOnce(&mut EventCx<'_>)) -> EventOutcome {
    let mut restore = RestoreScope(Some(scope));
    let s = restore.0.as_mut().expect("scope present");
    let fonts = ACTION_FONTS.get_or_init(Fonts::bundled);
    let rec = s
        .build
        .records
        .find_live(entry.raw, &s.id_map)
        .unwrap_or(s.meta.record);
    let mut cx = EventCx::new(
        &s.meta.theme,
        fonts,
        &mut s.id_map,
        s.meta.focused,
        s.meta.capture,
        &s.build,
    );
    let origin = s.meta.origin;
    cx.enter(entry.with_record(rec), origin, f);
    let mut out = cx.into_outcome();
    // Layout may unmount the source before a widget queue could be drained.
    s.callbacks.append(&mut out.callbacks);
    // `App::prepare_a11y_layout` offsets queued menus by `origin`, so remove it once here.
    untranslate_menus(&mut out, origin);
    out
}

fn run_standalone(entry: Entry, theme: Theme, f: impl FnOnce(&mut EventCx<'_>)) -> EventOutcome {
    let fonts = ACTION_FONTS.get_or_init(Fonts::bundled);
    let build = ACTION_BUILD.get_or_init(BuildRecord::default);
    let mut ids = NodeIdMap::new();
    let mut cx = EventCx::new(&theme, fonts, &mut ids, None, None, build);
    cx.enter(entry, Point::ZERO, f);
    cx.into_outcome()
}

fn untranslate_menus(out: &mut EventOutcome, origin: Point) {
    for item in &mut out.effects {
        if let AppEffect::ShowMenu { at, .. } = &mut item.effect {
            *at = at.offset(-origin.x, -origin.y);
        }
    }
}
