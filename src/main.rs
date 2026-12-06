//! Pomo: a Pomodoro timer that lives in the macOS menu bar.
//!
//! Left-click the menu bar item to open the timer, right-click for a menu with
//! Start/Pause, Skip, the long-focus option and Quit. While a session runs, the
//! time left is shown next to the icon.

mod alerts;
mod popup;
mod system;
mod timer;
mod tray;

use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::{
    ActivationPolicy, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Global,
    QuitMode, Subscription, Task, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, assets::AllAssets, point, px, size,
};

use popup::Popup;
use system::SystemEvent;
use timer::{Phase, Rhythm, Timer, TimerEvent};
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
    asked_for_notifications: bool,
    _subscriptions: Vec<Subscription>,
    _tray_events: Task<()>,
    _system_events: Task<()>,
}

impl Controller {
    fn new(cx: &mut Context<Self>) -> Self {
        let timer = cx.new(|_| Timer::new());
        let (tray, mut rx) = Tray::new();
        tray.set_long_focus(timer.read(cx).rhythm() == Rhythm::Long);

        let subscriptions = vec![
            cx.observe(&timer, |this, timer, cx| {
                let t = timer.read(cx);
                this.tray.set_title(t.tray_title());
                this.tray.set_running(t.is_running());
                this.tray.set_long_focus(t.rhythm() == Rhythm::Long);
                let height = popup::height(t.at_cycle_start());
                if let Some(handle) = this.popup {
                    let _ = handle.update(cx, |_, window, _| {
                        let target = size(px(popup::WIDTH), px(height));
                        if window.bounds().size != target {
                            window.resize(target);
                        }
                    });
                }
            }),
            cx.subscribe(&timer, |_, _, event, _| {
                let TimerEvent::Finished(phase) = event;
                let body = match phase {
                    Phase::Focus => "Focus done. Break started.",
                    _ => "Break over. Ready to focus.",
                };
                alerts::notify(body, *phase);
            }),
        ];

        let tray_events = cx.spawn(async move |this, cx| {
            while let Some(msg) = rx.next().await {
                if this.update(cx, |this, cx| this.handle(msg, cx)).is_err() {
                    break;
                }
            }
        });

        let mut system_rx = system::observe();
        let system_events = cx.spawn(async move |this, cx| {
            while let Some(event) = system_rx.next().await {
                if this
                    .update(cx, |this, cx| this.handle_system(event, cx))
                    .is_err()
                {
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
            asked_for_notifications: false,
            _subscriptions: subscriptions,
            _tray_events: tray_events,
            _system_events: system_events,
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
                    self.user_toggle(cx);
                } else if id == *self.tray.skip.id() {
                    self.timer.update(cx, |t, cx| t.skip(cx));
                } else if id == *self.tray.long_focus.id() {
                    let rhythm = if self.tray.long_focus.is_checked() {
                        Rhythm::Long
                    } else {
                        Rhythm::Standard
                    };
                    self.timer.update(cx, |t, cx| t.set_rhythm(rhythm, cx));
                } else if id == *self.tray.quit.id() {
                    cx.quit();
                }
            }
        }
    }

    fn handle_system(&mut self, event: SystemEvent, cx: &mut Context<Self>) {
        match event {
            SystemEvent::Sleep | SystemEvent::Lock => {
                self.timer.update(cx, |timer, cx| {
                    if timer.phase() == Phase::Focus {
                        timer.pause(cx);
                    }
                });
            }
        }
    }

    /// Play/pause from the user: the only place that may ask for notification
    /// permission, and only the first time.
    pub fn user_toggle(&mut self, cx: &mut Context<Self>) {
        if !self.asked_for_notifications {
            self.asked_for_notifications = true;
            // The system's permission alert is a Notification Center window at
            // a lower level than our PopUp panel, so it would appear behind the
            // popup. Close the popup for this one request.
            if let Some(handle) = self.popup.take() {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
            alerts::request_permission();
        }
        self.timer.update(cx, |t, cx| t.toggle(cx));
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
        let height = popup::height(self.timer.read(cx).at_cycle_start());
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                popup_origin(anchor, cx),
                size(px(popup::WIDTH), px(height)),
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
                let handle = AnyWindowHandle::from(handle);
                self.popup = Some(handle);
                // An accessory app isn't frontmost by default; without this the
                // popup never becomes key, so it can't take keys or detect blur.
                cx.activate(true);
                // A non-activating panel doesn't become key just because the
                // app activated. Ask for the keyboard explicitly, or Space and
                // Esc only work after the panel has been clicked.
                let _ = handle.update(cx, |_, window, _| window.activate_window());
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
        // Opened by the icon before its position was ever reported.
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
