//! Timer state. Lives for the whole app, independent of the popup window, so
//! the countdown keeps running (and the menu bar title keeps updating) while
//! the popup is closed.
//!
//! Focus deadlines use `Instant`, which on macOS is `CLOCK_UPTIME_RAW` and
//! stops while the machine sleeps. Breaks use wall-clock time so they keep
//! counting while the user is away.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::{Context, EventEmitter, Task};

pub const SESSIONS_PER_CYCLE: u32 = 4;

const TICK: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rhythm {
    Standard,
    Long,
}

impl Rhythm {
    pub fn focus_mins(self) -> u32 {
        match self {
            Rhythm::Standard => 25,
            Rhythm::Long => 50,
        }
    }

    fn short_break_mins(self) -> u32 {
        match self {
            Rhythm::Standard => 5,
            Rhythm::Long => 10,
        }
    }

    fn long_break_mins(self) -> u32 {
        match self {
            Rhythm::Standard => 15,
            Rhythm::Long => 20,
        }
    }

    fn stored(self) -> &'static str {
        match self {
            Rhythm::Standard => "standard",
            Rhythm::Long => "long",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "standard" => Some(Rhythm::Standard),
            "long" => Some(Rhythm::Long),
            _ => None,
        }
    }
}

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

    fn is_break(self) -> bool {
        !matches!(self, Phase::Focus)
    }
}

pub enum TimerEvent {
    /// A phase ran to zero on its own (not skipped).
    Finished(Phase),
}

/// A running phase's deadline. Focus is measured on the monotonic clock so a
/// sleep can't expire it; breaks use wall-clock time so being away counts.
enum End {
    Monotonic(Instant),
    Wall(SystemTime),
}

pub struct Timer {
    rhythm: Rhythm,
    phase: Phase,
    total: Duration,
    /// Authoritative while paused.
    remaining: Duration,
    /// Authoritative while running.
    ends_at: Option<End>,
    /// Focus sessions finished in the current cycle (0..=SESSIONS_PER_CYCLE).
    completed: u32,
    /// Dropping the task cancels it, so there is never more than one ticker.
    ticker: Option<Task<()>>,
}

impl EventEmitter<TimerEvent> for Timer {}

impl Timer {
    pub fn new() -> Self {
        let rhythm = load_rhythm();
        let total = focus_duration(rhythm);
        Self {
            rhythm,
            phase: Phase::Focus,
            total,
            remaining: total,
            ends_at: None,
            completed: 0,
            ticker: None,
        }
    }

    pub fn rhythm(&self) -> Rhythm {
        self.rhythm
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
            Some(End::Monotonic(end)) => end.saturating_duration_since(Instant::now()),
            Some(End::Wall(end)) => end.duration_since(SystemTime::now()).unwrap_or_default(),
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

    /// True only when the cycle is at its very start: nothing has run yet.
    pub fn at_cycle_start(&self) -> bool {
        self.phase == Phase::Focus && self.completed == 0 && self.is_pristine()
    }

    /// Text next to the menu bar icon, in whole minutes.
    pub fn tray_title(&self) -> Option<String> {
        let mins = self.remaining().as_secs().div_ceil(60);
        match self.phase {
            Phase::Focus if self.at_cycle_start() => None,
            Phase::Focus if self.is_pristine() => Some("Ready".into()),
            Phase::Focus => Some(format!("{mins}m")),
            _ => Some(format!("Break {mins}m")),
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
        self.ends_at = Some(match self.phase {
            Phase::Focus => End::Monotonic(Instant::now() + self.remaining),
            _ => End::Wall(SystemTime::now() + self.remaining),
        });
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
        if self.ends_at.is_some() {
            // Read the deadline before dropping it: `remaining()` falls back to
            // the stored value once `ends_at` is gone, which would restore the
            // phase's full length instead of freezing the time left.
            self.remaining = self.remaining();
            self.ends_at = None;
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

    /// Move to the next phase without counting the current one. Skipping into
    /// a break starts it, exactly like finishing a focus session.
    pub fn skip(&mut self, cx: &mut Context<Self>) {
        self.advance(false, cx);
        cx.notify();
    }

    /// A running phase is never cut short or stretched: the new rhythm applies
    /// from the next phase, unless the current one hasn't started yet.
    pub fn set_rhythm(&mut self, rhythm: Rhythm, cx: &mut Context<Self>) {
        if self.rhythm == rhythm {
            return;
        }
        self.rhythm = rhythm;
        save_rhythm(rhythm);
        if self.is_pristine() {
            self.set_phase(self.phase);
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
            self.advance(true, cx);
            cx.emit(TimerEvent::Finished(finished));
            cx.notify();
            return false;
        }
        cx.notify();
        true
    }

    fn advance(&mut self, counted: bool, cx: &mut Context<Self>) {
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
        if self.phase.is_break() {
            // Focus hands over to the break by itself; focus always waits to be
            // started by hand.
            self.start(cx);
        }
    }

    fn set_phase(&mut self, phase: Phase) {
        self.phase = phase;
        self.total = match phase {
            Phase::Focus => focus_duration(self.rhythm),
            Phase::ShortBreak => mins(self.rhythm.short_break_mins()),
            Phase::LongBreak => mins(self.rhythm.long_break_mins()),
        };
        self.remaining = self.total;
    }
}

fn focus_duration(rhythm: Rhythm) -> Duration {
    mins(rhythm.focus_mins())
}

fn mins(m: u32) -> Duration {
    Duration::from_secs(m as u64 * 60)
}

fn rhythm_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/Application Support/Pomo")
            .join("rhythm"),
    )
}

fn load_rhythm() -> Rhythm {
    rhythm_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|value| Rhythm::parse(&value))
        .unwrap_or(Rhythm::Standard)
}

fn save_rhythm(rhythm: Rhythm) {
    let Some(path) = rhythm_file() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, rhythm.stored());
}
