//! Menu bar item. GPUI has no status-item API, so this uses the `tray-icon`
//! crate, which attaches an NSStatusItem to the NSApplication GPUI already runs.
//! Its callbacks fire on the main thread but outside any GPUI context, so they
//! only forward messages over a channel that a GPUI task drains.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::sync::Arc;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};

/// The menu bar logo, embedded so the app ships with no runtime files.
/// 36px at 2x, black on transparent; as a template image macOS recolors it.
const MENU_ICON_PNG: &[u8] = include_bytes!("../assets/pomoTemplate@2x.png");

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
    pub skip: MenuItem,
    pub long_focus: CheckMenuItem,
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
        let skip = MenuItem::new("Skip", true, None);
        let long_focus = CheckMenuItem::new("Long focus (50/10)", true, false, None);
        let quit = MenuItem::new("Quit Pomo", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &start_pause,
            &skip,
            &PredefinedMenuItem::separator(),
            &long_focus,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .expect("build tray menu");

        let builder = TrayIconBuilder::new();
        // As a template image macOS tints it for light/dark menu bars.
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(menu_bar_icon());
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(menu_bar_icon());
        let icon = builder
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false) // left click opens the popup, right click the menu
            .with_tooltip("Pomo")
            .build()
            .expect("create menu bar item");

        let tray = Self {
            icon,
            start_pause,
            skip,
            long_focus,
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
        self.start_pause
            .set_text(if running { "Pause" } else { "Start" });
    }

    pub fn set_long_focus(&self, long: bool) {
        if self.long_focus.is_checked() != long {
            self.long_focus.set_checked(long);
        }
    }
}

/// Decode the embedded logo into an RGBA icon. The asset is 2x, so it is drawn
/// at 16x18 points and stays sharp on Retina displays.
fn menu_bar_icon() -> Icon {
    let image = image::load_from_memory(MENU_ICON_PNG)
        .expect("decode menu bar icon")
        .to_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba_with_scale(image.into_raw(), width, height, 2.0).expect("valid icon buffer")
}
