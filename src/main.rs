//! Pomo: a Pomodoro timer that lives in the macOS menu bar.
//!
//! Left-click the menu bar item to open the timer, right-click for a menu
//! with Start/Pause, Reset, Skip and Quit. While a session runs, the
//! countdown is shown next to the icon.

mod popup;
mod timer;
mod tray;

use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::{
    ActivationPolicy, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Global, QuitMode,
    Subscription, Task, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    assets::AllAssets, point, px, size,
};

use popup::Popup;
use timer::{Phase, Timer, TimerEvent};
use tray::{Anchor, Tray, TrayMsg};

/// A tray click that lands this soon after the popup closed itself on blur is
/// the same click that caused the blur, so it shouldn't reopen the popup.
const BLUR_DEBOUNCE: Duration = Duration::from_millis(300);

pub struct Controller {
    timer: Entity<Timer>,
    tray: Tray,
    popup: Option<AnyWindowHandle>,
    last_anchor: Option<Anchor>,
    closed_by_blur_at: Option<Instant>,
    _subscriptions: Vec<Subscription>,
    _tray_events: Task<()>,
}

impl Controller {
    fn new(cx: &mut Context<Self>) -> Self {
        let timer = cx.new(|_| Timer::new());
        let (tray, mut rx) = Tray::new();

        let subscriptions = vec![
            cx.observe(&timer, |this, timer, cx| {
                let t = timer.read(cx);
                let title = (t.is_running() || !t.is_pristine()).then(|| t.display());
                this.tray.set_title(title);
                this.tray.set_running(t.is_running());
            }),
            cx.subscribe(&timer, |this, _, event, cx| match event {
                TimerEvent::Finished(phase) => {
                    play_chime(*phase);
                    if this.popup.is_none() {
                        this.open_popup(this.last_anchor, cx);
                    }
                }
            }),
        ];

        let tray_events = cx.spawn(async move |this, cx| {
            while let Some(msg) = rx.next().await {
                if this.update(cx, |this, cx| this.handle(msg, cx)).is_err() {
                    break;
                }
            }
        });

        Self {
            timer,
            tray,
            popup: None,
            last_anchor: None,
            closed_by_blur_at: None,
            _subscriptions: subscriptions,
            _tray_events: tray_events,
        }
    }

    fn handle(&mut self, msg: TrayMsg, cx: &mut Context<Self>) {
        match msg {
            TrayMsg::Clicked(anchor) => {
                self.last_anchor = Some(anchor);
                self.toggle_popup(cx);
            }
            TrayMsg::Menu(id) => {
                if id == *self.tray.start_pause.id() {
                    self.timer.update(cx, |t, cx| t.toggle(cx));
                } else if id == *self.tray.reset.id() {
                    self.timer.update(cx, |t, cx| t.reset(cx));
                } else if id == *self.tray.skip.id() {
                    self.timer.update(cx, |t, cx| t.skip(cx));
                } else if id == *self.tray.quit.id() {
                    cx.quit();
                }
            }
        }
    }

    fn toggle_popup(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.popup.take() {
            if handle
                .update(cx, |_, window, _| window.remove_window())
                .is_ok()
            {
                return;
            }
        }
        if self
            .closed_by_blur_at
            .is_some_and(|at| at.elapsed() < BLUR_DEBOUNCE)
        {
            return;
        }
        self.open_popup(self.last_anchor, cx);
    }

    fn open_popup(&mut self, anchor: Option<Anchor>, cx: &mut Context<Self>) {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                popup_origin(anchor, cx),
                size(px(popup::WIDTH), px(popup::HEIGHT)),
            ))),
            titlebar: None,
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            is_resizable: false,
            is_movable: false,
            is_minimizable: false,
            focus: true,
            show: true,
            ..Default::default()
        };

        let timer = self.timer.clone();
        let controller = cx.weak_entity();
        match cx.open_window(options, move |window, cx| {
            cx.new(|cx| Popup::new(timer, controller, window, cx))
        }) {
            Ok(handle) => {
                self.popup = Some(handle.into());
                // An accessory app isn't frontmost by default; without this the
                // popup never becomes key, so it can't take keys or detect blur.
                cx.activate(true);
            }
            Err(err) => eprintln!("pomo: failed to open popup: {err:#}"),
        }
    }

    /// Called by the popup when it closes itself (Esc, or losing focus).
    pub fn popup_dismissed(&mut self, by_blur: bool) {
        self.popup = None;
        if by_blur {
            self.closed_by_blur_at = Some(Instant::now());
        }
    }
}

/// Centre the popup under the menu bar item. Coordinates are logical pixels
/// relative to the primary display, which is where the menu bar item reports
/// its position from.
fn popup_origin(anchor: Option<Anchor>, cx: &App) -> gpui_kit::Point<gpui_kit::Pixels> {
    let screen_w = cx
        .primary_display()
        .map(|d| d.bounds().size.width.as_f32())
        .unwrap_or(1440.0);
    let margin = 8.0;
    let (x, y) = match anchor {
        Some(a) => {
            let scale = primary_scale_factor();
            let mid_x = (a.x + a.width / 2.0) / scale;
            let bottom = (a.y + a.height) / scale;
            (mid_x as f32 - popup::WIDTH / 2.0, bottom as f32 + 6.0)
        }
        // Opened by a finished session before the icon was ever clicked.
        None => (screen_w - popup::WIDTH - margin, 32.0),
    };
    let x = x.clamp(margin, (screen_w - popup::WIDTH - margin).max(margin));
    point(px(x), px(y))
}

#[cfg(target_os = "macos")]
fn primary_scale_factor() -> f64 {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;
    MainThreadMarker::new()
        .and_then(|mtm| NSScreen::screens(mtm).firstObject())
        .map(|screen| screen.backingScaleFactor())
        .unwrap_or(2.0)
}

#[cfg(not(target_os = "macos"))]
fn primary_scale_factor() -> f64 {
    1.0
}

fn play_chime(finished: Phase) {
    #[cfg(target_os = "macos")]
    {
        let sound = match finished {
            Phase::Focus => "/System/Library/Sounds/Glass.aiff",
            Phase::ShortBreak | Phase::LongBreak => "/System/Library/Sounds/Hero.aiff",
        };
        let _ = std::process::Command::new("afplay").arg(sound).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = finished;
}

struct AppState(#[allow(dead_code)] Entity<Controller>);
impl Global for AppState {}

fn main() {
    gpui_kit::application()
        .with_assets(AllAssets)
        .with_quit_mode(QuitMode::Explicit) // closing the popup must not quit
        .run(|cx| {
            gpui_kit::init(cx);
            // Menu bar utility: no Dock icon, no app menu, but can still show windows.
            cx.set_activation_policy(ActivationPolicy::Accessory);

            let controller = cx.new(Controller::new);
            cx.set_global(AppState(controller));
        });
}
