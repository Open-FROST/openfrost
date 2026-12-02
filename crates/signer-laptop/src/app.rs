//! The window asks for the device password, then shows the running signer. Locking, by hand or
//! after [`IDLE_LOCK`] without use, stops the signer and asks for the device password again.

mod running;

use crate::engine::Ended;
use crate::ports::Ports;
use crate::screens::forget_all_text;
use crate::screens::password::{self, PasswordForm};
use crate::state::{self, Job, Opened};
use eframe::egui::{self, Context, Ui};
use running::{Running, Stop};
use signer_core::transport::Transport;
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::Zeroizing;

/// This is the window's title.
pub const TITLE: &str = "OpenFROST Signer";
/// This is how long the signer runs without input in the window before it locks itself.
pub const IDLE_LOCK: Duration = Duration::from_secs(10 * 60);
const MARGIN: f32 = 16.0;
const ERASED: &str =
    "The signer is erased. Choose a device password for the new signer that takes its place.";
const LOCKED_IDLE: &str = "The signer locked itself after a while without use.";

/// `App` is the laptop signer's window. It holds the password forms or the running signer.
pub struct App<P: Ports> {
    ports: P,
    state_dir: PathBuf,
    phase: Phase<P::Port>,
    idle_lock: Duration,
}

enum Phase<T: Transport + Send + 'static> {
    Gate(Gate),
    Running(Box<Running<T>>),
}

/// The `Gate` asks for the device password. It asks for a new one when there's no signer, and for
/// the one that unlocks it otherwise.
struct Gate {
    creating: bool,
    form: PasswordForm,
    notice: Option<String>,
    job: Option<Job<Result<Opened, String>>>,
}

impl<P: Ports> App<P> {
    /// `new` opens on the setup form when there is no signer at `state_dir`, and on the unlock
    /// form when a signer exists. It takes serial ports from `ports`.
    pub fn new(ports: P, state_dir: PathBuf) -> Self {
        let phase = Phase::Gate(Gate::new(!state_dir.exists(), None));
        App {
            ports,
            state_dir,
            phase,
            idle_lock: IDLE_LOCK,
        }
    }

    /// `with_idle_lock` makes the window lock after `idle` without use, in place of
    /// [`IDLE_LOCK`].
    pub fn with_idle_lock(mut self, idle: Duration) -> Self {
        self.idle_lock = idle;
        self
    }

    /// `tick` moves the window on after a signer is unlocked, a session ends, or a signer is left
    /// idle. It runs before every frame, and while the window is hidden.
    pub fn tick(&mut self, ctx: &Context) {
        if let Some(opened) = self.finished_job() {
            return self.opened(opened, ctx);
        }
        let stop = match &mut self.phase {
            Phase::Running(running) => running.tick(self.idle_lock, ctx),
            Phase::Gate(_) => None,
        };
        match stop {
            Some(Stop::Ended) => self.ended(ctx),
            Some(Stop::Idle) => self.lock(Some(LOCKED_IDLE.into()), ctx),
            None => {}
        }
    }

    /// `show` draws the window's current screen into `ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::central_panel(ui.style()).inner_margin(MARGIN);
        let lock = frame.show(ui, |ui| match &mut self.phase {
            Phase::Gate(gate) => {
                gate.show(ui, &self.state_dir);
                false
            }
            Phase::Running(running) => running.show(ui, &self.ports, &self.state_dir),
        });
        if lock.inner {
            self.lock(None, ui.ctx());
        }
    }

    /// `shut_down` stops the signer, if it is running. Its session ends and its port closes.
    pub fn shut_down(&mut self) {
        self.phase = Phase::Gate(self.gate(None));
    }

    fn finished_job(&mut self) -> Option<Result<Opened, String>> {
        let Phase::Gate(gate) = &mut self.phase else {
            return None;
        };
        let opened = gate.job.as_mut()?.take()?;
        gate.job = None;
        Some(opened)
    }

    fn opened(&mut self, opened: Result<Opened, String>, ctx: &Context) {
        match opened {
            Ok(opened) => {
                let running = Running::start(opened, &self.ports, &self.state_dir, ctx);
                self.phase = Phase::Running(Box::new(running));
            }
            Err(why) => {
                if let Phase::Gate(gate) = &mut self.phase {
                    gate.form.problem = Some(why);
                }
            }
        }
    }

    /// `ended` handles a session that ended by itself, because the user erased the signer from the
    /// app or the session failed.
    fn ended(&mut self, ctx: &Context) {
        forget_all_text(ctx);
        let gate = Phase::Gate(self.gate(None));
        let Phase::Running(running) = std::mem::replace(&mut self.phase, gate) else {
            return;
        };
        let gate = match running.finish() {
            Ok(Ended::Erased) => Gate::new(true, Some(ERASED.into())),
            Ok(Ended::Stopped) => self.gate(None),
            Err(e) => self.gate(Some(format!(
                "The signer stopped ({e}). Unlock it to start it again."
            ))),
        };
        self.phase = Phase::Gate(gate);
    }

    fn lock(&mut self, notice: Option<String>, ctx: &Context) {
        if let Phase::Running(_) = self.phase {
            // Dropping the running signer stops its session and closes its port.
            self.phase = Phase::Gate(self.gate(notice));
            forget_all_text(ctx);
        }
    }

    fn gate(&self, notice: Option<String>) -> Gate {
        Gate::new(!self.state_dir.exists(), notice)
    }
}

impl Gate {
    fn new(creating: bool, notice: Option<String>) -> Self {
        Gate {
            creating,
            form: PasswordForm::default(),
            notice,
            job: None,
        }
    }

    /// `show` draws the password screen. Once the user submits a password, it creates or unlocks
    /// the signer.
    fn show(&mut self, ui: &mut Ui, state_dir: &Path) {
        let busy = self.job.is_some();
        let notice = self.notice.as_deref();
        let submitted = match self.creating {
            true => password::setup(ui, &mut self.form, busy, notice),
            false => password::unlock(ui, &mut self.form, busy, notice),
        };
        if let Some(password) = submitted {
            self.job = Some(open(ui.ctx(), state_dir, self.creating, password));
        }
    }
}

/// `open` creates or unlocks the signer at `path` on a thread of its own.
fn open(
    ctx: &Context,
    path: &Path,
    creating: bool,
    password: Zeroizing<String>,
) -> Job<Result<Opened, String>> {
    let path = path.to_path_buf();
    let work = move || match creating {
        true => state::create(&path, &password),
        false => state::unlock(&path, &password),
    };
    Job::spawn(work, waker(ctx))
}

/// `waker` lets any thread make the window draw again.
fn waker(ctx: &Context) -> impl Fn() + Send + Sync + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

impl<P: Ports> eframe::App for App<P> {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shut_down();
    }
}
