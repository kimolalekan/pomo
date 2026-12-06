//! Timer state. Lives for the whole app, independent of the popup window,
//! so the countdown keeps running (and the menu bar title keeps updating)
//! while the popup is closed.

use std::time::{Duration, Instant};

use gpui_kit::{Context, EventEmitter, Task};

pub const SESSIONS_PER_CYCLE: u32 = 4;
pub const SHORT_BREAK_MINS: u32 = 5;
pub const LONG_BREAK_MINS: u32 = 15;

/// (minutes, label) shown in the focus-length menu.
pub const FOCUS_CHOICES: &[(u32, &str)] = &[
    (5, "5 min"),
    (10, "10 min"),
    (15, "15 min"),
    (25, "25 min"),
    (30, "30 min"),
    (45, "45 min"),
    (60, "60 min"),
    (120, "2 hrs"),
    (240, "4 hrs"),
];

const TICK: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Focus => "FOCUS",
            Phase::ShortBreak => "SHORT BREAK",
            Phase::LongBreak => "LONG BREAK",
        }
    }
}

pub enum TimerEvent {
    /// A phase ran to zero on its own (not skipped).
    Finished(Phase),
}

pub struct Timer {
    focus_mins: u32,
    phase: Phase,
    total: Duration,
    /// Authoritative while paused.
    remaining: Duration,
    /// Authoritative while running. Deadline-based so the countdown can't drift
    /// the way decrementing a counter once per timer wake does.
    ends_at: Option<Instant>,
    /// Focus sessions finished in the current cycle (0..=SESSIONS_PER_CYCLE).
    completed: u32,
    /// Dropping the task cancels it, so there is never more than one ticker.
    ticker: Option<Task<()>>,
}

impl EventEmitter<TimerEvent> for Timer {}

impl Timer {
    pub fn new() -> Self {
        let focus_mins = 25;
        let total = mins(focus_mins);
        Self {
            focus_mins,
            phase: Phase::Focus,
            total,
            remaining: total,
            ends_at: None,
            completed: 0,
            ticker: None,
        }
    }

    pub fn focus_mins(&self) -> u32 {
        self.focus_mins
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn completed(&self) -> u32 {
        self.completed
    }

    pub fn is_running(&self) -> bool {
        self.ends_at.is_some()
    }

    pub fn remaining(&self) -> Duration {
        match self.ends_at {
            Some(end) => end.saturating_duration_since(Instant::now()),
            None => self.remaining,
        }
    }

    /// Fraction of the phase still left, 1.0 at the start.
    pub fn fraction_left(&self) -> f32 {
        if self.total.is_zero() {
            return 0.0;
        }
        (self.remaining().as_secs_f32() / self.total.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// True when nothing has happened yet in this phase.
    pub fn is_pristine(&self) -> bool {
        !self.is_running() && self.remaining == self.total
    }

    /// "24:59", or "3:59:59" for phases of an hour or more.
    pub fn display(&self) -> String {
        // Round up so the display reads 25:00 for the whole first second.
        let secs = self.remaining().as_millis().div_ceil(1000) as u64;
        let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
        if self.total >= Duration::from_secs(3600) {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{:02}:{s:02}", h * 60 + m)
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.is_running() {
            self.pause(cx);
        } else {
            self.start(cx);
        }
    }

    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.is_running() {
            return;
        }
        if self.remaining.is_zero() {
            self.remaining = self.total;
        }
        self.ends_at = Some(Instant::now() + self.remaining);
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                match this.update(cx, |timer, cx| timer.tick(cx)) {
                    Ok(true) => continue,
                    _ => break,
                }
            }
        }));
        cx.notify();
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(end) = self.ends_at.take() {
            self.remaining = end.saturating_duration_since(Instant::now());
        }
        self.ticker = None;
        cx.notify();
    }

    /// First press restarts the current phase. Pressing again on an untouched
    /// phase clears the whole cycle and goes back to the first focus session.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        let was_pristine = self.is_pristine();
        self.pause(cx);
        if was_pristine {
            self.completed = 0;
            self.set_phase(Phase::Focus);
        } else {
            self.remaining = self.total;
        }
        cx.notify();
    }

    /// Move to the next phase without counting the current one as done.
    pub fn skip(&mut self, cx: &mut Context<Self>) {
        self.advance(false);
        cx.notify();
    }

    pub fn set_focus_mins(&mut self, focus_mins: u32, cx: &mut Context<Self>) {
        self.focus_mins = focus_mins;
        if self.phase == Phase::Focus {
            self.pause(cx);
            self.set_phase(Phase::Focus);
        }
        cx.notify();
    }

    /// Returns whether the ticker should keep going.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_running() {
            return false;
        }
        if self.remaining().is_zero() {
            let finished = self.phase;
            self.advance(true);
            cx.emit(TimerEvent::Finished(finished));
            cx.notify();
            return false;
        }
        cx.notify();
        true
    }

    fn advance(&mut self, counted: bool) {
        self.ends_at = None;
        self.ticker = None;
        let next = match self.phase {
            Phase::Focus => {
                if counted {
                    self.completed = (self.completed + 1).min(SESSIONS_PER_CYCLE);
                }
                if self.completed >= SESSIONS_PER_CYCLE {
                    Phase::LongBreak
                } else {
                    Phase::ShortBreak
                }
            }
            Phase::ShortBreak => Phase::Focus,
            Phase::LongBreak => {
                self.completed = 0;
                Phase::Focus
            }
        };
        self.set_phase(next);
    }

    fn set_phase(&mut self, phase: Phase) {
        self.phase = phase;
        self.total = mins(match phase {
            Phase::Focus => self.focus_mins,
            Phase::ShortBreak => SHORT_BREAK_MINS,
            Phase::LongBreak => LONG_BREAK_MINS,
        });
        self.remaining = self.total;
    }
}

fn mins(m: u32) -> Duration {
    Duration::from_secs(m as u64 * 60)
}
