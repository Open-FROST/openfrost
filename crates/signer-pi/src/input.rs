//! The bonnet's two buttons and 5-way joystick: what is pressed, debounced into presses and
//! releases, with the joystick repeating while held.

use std::io;
use std::time::{Duration, Instant};

/// How long a button must stay put before a change counts: contacts bounce for a few ms.
pub const DEBOUNCE: Duration = Duration::from_millis(20);
/// How long the joystick is held before it starts repeating, and how often it repeats.
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);
pub const REPEAT_EVERY: Duration = Duration::from_millis(120);

/// A button, or the joystick pushed one way or pressed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Yes: held to confirm.
    A,
    /// No, or back.
    B,
    Up,
    Down,
    Left,
    Right,
    /// The joystick pressed in: pick.
    Press,
}

impl Button {
    pub const ALL: [Button; 7] = [
        Button::A,
        Button::B,
        Button::Up,
        Button::Down,
        Button::Left,
        Button::Right,
        Button::Press,
    ];

    fn bit(self) -> u8 {
        1 << self as u8
    }

    fn repeats(self) -> bool {
        matches!(
            self,
            Button::Up | Button::Down | Button::Left | Button::Right
        )
    }
}

/// The buttons down at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pressed(u8);

impl Pressed {
    pub const NONE: Pressed = Pressed(0);

    pub fn of(buttons: &[Button]) -> Self {
        Pressed(buttons.iter().fold(0, |bits, button| bits | button.bit()))
    }

    pub fn contains(self, button: Button) -> bool {
        self.0 & button.bit() != 0
    }

    /// The buttons down in both.
    pub fn and(self, other: Pressed) -> Self {
        Pressed(self.0 & other.0)
    }

    pub fn with(self, button: Button, down: bool) -> Self {
        match down {
            true => Pressed(self.0 | button.bit()),
            false => Pressed(self.0 & !button.bit()),
        }
    }
}

/// The hardware: which buttons are down right now.
pub trait Buttons {
    fn read(&mut self) -> io::Result<Pressed>;
}

/// Time since start, and a way to wait. Tests use a clock they move by hand.
pub trait Clock {
    fn now(&self) -> Duration;
    fn sleep(&self, duration: Duration);
}

/// The system's monotonic clock.
pub struct SystemClock(Instant);

impl Default for SystemClock {
    fn default() -> Self {
        SystemClock(Instant::now())
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Pressed, or, for the joystick, still held and repeating.
    Down(Button),
    Up(Button),
}

/// Turns readings of the buttons into presses and releases.
#[derive(Default)]
pub struct Keypad {
    /// What counts as down: each button as it was when it last settled.
    settled: Pressed,
    raw: Pressed,
    /// When each button's raw reading last changed.
    raw_since: [Duration; Button::ALL.len()],
    /// When each held joystick direction repeats next.
    next_repeat: [Option<Duration>; Button::ALL.len()],
}

impl Keypad {
    /// Takes a reading made at `now`, and returns what it changed.
    pub fn update(&mut self, raw: Pressed, now: Duration) -> Vec<Event> {
        Button::ALL
            .into_iter()
            .filter_map(|button| self.update_one(button, raw.contains(button), now))
            .collect()
    }

    /// What is down, as of the last update.
    pub fn held(&self) -> Pressed {
        self.settled
    }

    /// What is down or on its way down: settled, or read down and not settled yet.
    pub fn down(&self) -> Pressed {
        Pressed(self.settled.0 | self.raw.0)
    }

    fn update_one(&mut self, button: Button, down: bool, now: Duration) -> Option<Event> {
        let i = button as usize;
        if self.raw.contains(button) != down {
            self.raw = self.raw.with(button, down);
            self.raw_since[i] = now;
        }
        if self.settled.contains(button) != down {
            if now.saturating_sub(self.raw_since[i]) < DEBOUNCE {
                return None;
            }
            self.settled = self.settled.with(button, down);
            self.next_repeat[i] = (down && button.repeats()).then(|| now + REPEAT_DELAY);
            return Some(match down {
                true => Event::Down(button),
                false => Event::Up(button),
            });
        }
        let due = self.next_repeat[i].filter(|at| now >= *at)?;
        self.next_repeat[i] = Some(due.max(now) + REPEAT_EVERY);
        Some(Event::Down(button))
    }
}
