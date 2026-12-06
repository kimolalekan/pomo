//! Menu bar item. GPUI has no status-item API, so this uses the `tray-icon`
//! crate, which attaches an NSStatusItem to the NSApplication GPUI already runs.
//! Its callbacks fire on the main thread but outside any GPUI context, so they
//! only forward messages over a channel that a GPUI task drains.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::sync::Arc;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};

/// Where the status item sits on screen, in physical pixels with the origin
/// at the top-left of the primary display.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub enum TrayMsg {
    Clicked(Anchor),
    Menu(MenuId),
}

pub struct Tray {
    icon: TrayIcon,
    pub start_pause: MenuItem,
    pub reset: MenuItem,
    pub skip: MenuItem,
    pub quit: MenuItem,
    title: Option<String>,
}

impl Tray {
    pub fn new() -> (Self, UnboundedReceiver<TrayMsg>) {
        let (tx, rx) = unbounded();

        let click_tx = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
                rect,
                ..
            } = event
            {
                let _ = click_tx.unbounded_send(TrayMsg::Clicked(Anchor {
                    x: rect.position.x,
                    y: rect.position.y,
                    width: rect.size.width as f64,
                    height: rect.size.height as f64,
                }));
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let _ = tx.unbounded_send(TrayMsg::Menu(event.id));
        })));

        let start_pause = MenuItem::new("Start", true, None);
        let reset = MenuItem::new("Reset", true, None);
        let skip = MenuItem::new("Skip", true, None);
        let quit = MenuItem::new("Quit Pomo", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &start_pause,
            &reset,
            &skip,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .expect("build tray menu");

        let builder = TrayIconBuilder::new();
        // As a template image macOS tints it for light/dark menu bars.
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(timer_glyph());
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(timer_glyph());
        let icon = builder
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false) // left click opens the popup, right click the menu
            .with_tooltip("Pomo")
            .build()
            .expect("create menu bar item");

        let tray = Self {
            icon,
            start_pause,
            reset,
            skip,
            quit,
            title: None,
        };
        (tray, rx)
    }

    /// Text next to the icon. Only touches AppKit when it actually changes.
    pub fn set_title(&mut self, title: Option<String>) {
        if self.title != title {
            self.icon.set_title(title.as_deref());
            self.title = title;
        }
    }

    pub fn set_running(&self, running: bool) {
        self.start_pause.set_text(if running { "Pause" } else { "Start" });
    }
}

/// A stopwatch drawn into an RGBA buffer, so the app ships with no image files.
/// Black on transparent; as a template image macOS recolors it.
fn timer_glyph() -> Icon {
    const S: usize = 36; // 18pt at 2x
    const SS: usize = 4; // supersampling per axis
    let (cx, cy) = (S as f32 / 2.0, S as f32 / 2.0 + 2.0);
    let ring_r = 12.5;
    let ring_w = 3.0;

    let inside = |x: f32, y: f32| -> bool {
        let (dx, dy) = (x - cx, y - cy);
        let d = (dx * dx + dy * dy).sqrt();
        let ring = (d - ring_r).abs() <= ring_w / 2.0;
        // hand: from centre towards one o'clock
        let (hx, hy) = (0.5f32, -0.866f32);
        let along = dx * hx + dy * hy;
        let across = (dx * -hy + dy * hx).abs();
        let hand = (0.0..=8.0).contains(&along) && across <= 1.4;
        let hub = d <= 2.4;
        // crown on top
        let crown = (x - cx).abs() <= 3.0 && y >= 1.5 && y <= 4.5;
        let stem = (x - cx).abs() <= 1.3 && y > 4.5 && y <= cy - ring_r;
        ring || hand || hub || crown || stem
    };

    let mut rgba = vec![0u8; S * S * 4];
    for py in 0..S {
        for px in 0..S {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    hits += inside(x, y) as u32;
                }
            }
            let a = (hits * 255 / (SS * SS) as u32) as u8;
            let i = (py * S + px) * 4;
            rgba[i + 3] = a;
        }
    }
    Icon::from_rgba(rgba, S as u32, S as u32).expect("valid icon buffer")
}
