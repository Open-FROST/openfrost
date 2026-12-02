//! This module runs the unlocked signer, with its session, the cable's port, and the home screen
//! or the prompt on top.

use super::waker;
use crate::cable::{Cable, Socket};
use crate::engine::{Ended, Engine};
use crate::ports::{self, PortInfo, Ports};
use crate::prompts::Prompts;
use crate::screens::home::{self, HomeAction, HomeView};
use crate::screens::prompt::PromptView;
use crate::state::Opened;
use crate::text::{grouped, inert};
use eframe::egui::{Context, RichText, Ui};
use frostsnap_core::DeviceId;
use signer_core::transport::Transport;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// These are the bytes of the device id shown as its short id. The first byte is only the key's
/// parity.
const SHORT_ID: std::ops::Range<usize> = 1..5;

/// `Stop` says why the signer stopped running.
pub(super) enum Stop {
    /// The session ended without a request from the window.
    Ended,
    /// Nobody used the signer for a while.
    Idle,
}

pub(super) struct Running<T: Transport + Send + 'static> {
    engine: Engine,
    prompts: Prompts,
    socket: Socket<T>,
    home: HomeView,
    prompt: PromptView,
    /// This is when the user last used the window. Only the user counts, because the app sending
    /// prompts must not keep an unattended signer unlocked.
    last_used: Instant,
}

impl<T: Transport + Send + 'static> Running<T> {
    /// `start` starts the signer on a new cable, plugged into the port it used last if that port
    /// is present.
    pub(super) fn start<P>(opened: Opened, ports: &P, state_dir: &Path, ctx: &Context) -> Self
    where
        P: Ports<Port = T>,
    {
        let (cable, socket) = Cable::new(waker(ctx));
        let prompts = Prompts::new(waker(ctx));
        let engine = Engine::start(cable, opened.signer, prompts.clone(), waker(ctx));
        let home = HomeView {
            warning: opened.warning,
            ..HomeView::default()
        };
        let mut running = Running {
            engine,
            prompts,
            socket,
            home,
            prompt: PromptView::default(),
            last_used: Instant::now(),
        };
        running.plug_remembered(ports, state_dir);
        running
    }

    pub(super) fn tick(&mut self, idle_lock: Duration, ctx: &Context) -> Option<Stop> {
        if self.engine.has_ended() {
            return Some(Stop::Ended);
        }
        let idle = self.last_used.elapsed();
        if idle >= idle_lock {
            return Some(Stop::Idle);
        }
        ctx.request_repaint_after(idle_lock - idle);
        None
    }

    /// `show` draws the signer, and returns whether the user asked to lock the signer.
    pub(super) fn show<P: Ports<Port = T>>(
        &mut self,
        ui: &mut Ui,
        ports: &P,
        state_dir: &Path,
    ) -> bool {
        if ui.input(|input| !input.events.is_empty()) {
            self.last_used = Instant::now();
        }
        let status = self.engine.status();
        let lock = self.top_bar(ui, status.name.as_deref());
        ui.separator();
        if !self.prompt.show(ui, &self.prompts, status.name.as_deref()) {
            let failure = self.socket.failure();
            let shown = home::Status {
                connected: status.connected,
                cable_failure: failure.as_deref(),
            };
            if let Some(action) = home::show(ui, &self.home, &shown) {
                self.act(action, ports, state_dir);
            }
        }
        lock
    }

    /// `finish` stops the session, and says how it ended.
    pub(super) fn finish(self) -> io::Result<Ended> {
        self.engine.stop()
    }

    fn top_bar(&self, ui: &mut Ui, name: Option<&str>) -> bool {
        let short_id = short_id(self.engine.device_id());
        ui.horizontal(|ui| {
            let name = name.map_or("This signer has no name yet.".into(), inert);
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(format!("Signer {short_id}")).weak());
            ui.button("Lock").clicked()
        })
        .inner
    }

    fn act<P: Ports<Port = T>>(&mut self, action: HomeAction, ports: &P, state_dir: &Path) {
        match action {
            HomeAction::Use(port) => self.plug(ports, state_dir, port),
            HomeAction::Choose => {
                self.home.choosing = true;
                self.home.ports = ports.list();
            }
            HomeAction::Refresh => self.home.ports = ports.list(),
        }
    }

    /// `plug_remembered` plugs in the port this signer used last, if that port is present.
    fn plug_remembered<P: Ports<Port = T>>(&mut self, ports: &P, state_dir: &Path) {
        self.home.ports = ports.list();
        let remembered = ports::remembered(state_dir);
        let found = self
            .home
            .ports
            .iter()
            .find(|port| Some(&port.path) == remembered.as_ref());
        if let Some(port) = found.cloned() {
            self.plug(ports, state_dir, port);
        }
    }

    /// `plug` opens `port`, plugs it into the cable, and remembers it for next time.
    fn plug<P: Ports<Port = T>>(&mut self, ports: &P, state_dir: &Path, port: PortInfo) {
        match ports.open(&port.path) {
            Ok(opened) => {
                self.socket.plug(opened);
                // Forgetting it costs the user a click next time, nothing more.
                let _ = ports::remember(state_dir, &port.path);
                self.home.plugged = Some(port);
                self.home.choosing = false;
                self.home.problem = None;
            }
            Err(e) => {
                self.home.problem = Some(format!("The port {} didn't open ({e}).", port.path))
            }
        }
    }
}

/// `short_id` shows four bytes of the device id, in hex, in two groups, which is enough to
/// distinguish signers.
fn short_id(id: DeviceId) -> String {
    grouped(&frostsnap_core::hex::encode(&id.0[SHORT_ID]))
}
