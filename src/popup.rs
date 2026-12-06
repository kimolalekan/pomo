//! The window that drops down from the menu bar item.

use std::f32::consts::TAU;

use chrono::Local;
use gpui_kit::{
    App, Bounds, ClickEvent, Context, Entity, FocusHandle, FontFeatures, FontWeight, Hsla,
    KeyDownEvent, MouseButton, PathBuilder, Pixels, Point, SharedString, Subscription,
    WeakEntity, Window, WindowAppearance, assets::IconName, canvas, deferred, div, point,
    prelude::*, px, rgb, svg,
};

use crate::Controller;
use crate::timer::{FOCUS_CHOICES, Phase, SESSIONS_PER_CYCLE, Timer};

pub const WIDTH: f32 = 340.0;
pub const HEIGHT: f32 = 460.0;
const RING: f32 = 228.0;
const RING_STROKE: f32 = 12.0;

pub struct Popup {
    timer: Entity<Timer>,
    controller: WeakEntity<Controller>,
    focus: FocusHandle,
    menu_open: bool,
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl Popup {
    pub fn new(
        timer: Entity<Timer>,
        controller: WeakEntity<Controller>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        let subscriptions = vec![
            cx.observe(&timer, |_, _, cx| cx.notify()),
            // Clicking anywhere else dismisses the popup, like a native menu bar extra.
            cx.observe_window_activation(window, |this, window, cx| {
                let active = window.is_window_active();
                if this.was_active && !active {
                    this.dismiss(true, window, cx);
                }
                this.was_active = active;
            }),
        ];

        Self {
            timer,
            controller,
            focus,
            menu_open: false,
            was_active: window.is_window_active(),
            _subscriptions: subscriptions,
        }
    }

    fn dismiss(&mut self, by_blur: bool, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self
            .controller
            .update(cx, |controller, _| controller.popup_dismissed(by_blur));
        window.remove_window();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "space" => self.timer.update(cx, |t, cx| t.toggle(cx)),
            "r" => self.timer.update(cx, |t, cx| t.reset(cx)),
            "s" | "right" => self.timer.update(cx, |t, cx| t.skip(cx)),
            "escape" if self.menu_open => {
                self.menu_open = false;
                cx.notify();
            }
            "escape" => self.dismiss(false, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_appearance(window.appearance());
        let t = self.timer.read(cx);
        let running = t.is_running();
        let fraction = t.fraction_left();
        let time = t.display();
        let phase = t.phase();
        let completed = t.completed();
        let focus_mins = t.focus_mins();
        let hint = hint(t);

        let timer = self.timer.clone();
        let on_reset = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            timer.update(cx, |t, cx| t.reset(cx))
        };
        let timer = self.timer.clone();
        let on_toggle = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            timer.update(cx, |t, cx| t.toggle(cx))
        };
        let timer = self.timer.clone();
        let on_skip = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            timer.update(cx, |t, cx| t.skip(cx))
        };

        div()
            .id("popup")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(28.))
            .pb(px(22.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .rounded(px(28.))
            // --- ring + time ---
            .child(
                div()
                    .relative()
                    .size(px(RING))
                    .child(ring(fraction, p.track, p.accent))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_size(px(if time.len() > 5 { 46. } else { 60. }))
                                    .font_weight(FontWeight::LIGHT)
                                    .font_features(tabular_numbers())
                                    .text_color(p.fg)
                                    .child(time),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .child(letterspaced(phase.label())),
                            ),
                    ),
            )
            // --- controls ---
            .child(
                div()
                    .mt(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(22.))
                    .child(round_button(
                        "reset",
                        IconName::RotateCcw,
                        48.,
                        18.,
                        p.btn,
                        p.btn_hover,
                        p.fg,
                        on_reset,
                    ))
                    .child(
                        round_button(
                            "play-pause",
                            if running { IconName::Pause } else { IconName::Play },
                            68.,
                            24.,
                            p.accent,
                            p.accent_hover,
                            p.accent_fg,
                            on_toggle,
                        )
                        .shadow_lg(),
                    )
                    .child(round_button(
                        "skip",
                        IconName::SkipForward,
                        48.,
                        18.,
                        p.btn,
                        p.btn_hover,
                        p.fg,
                        on_skip,
                    )),
            )
            // --- cycle dots + focus length ---
            .child(
                div()
                    .mt(px(22.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div().flex().gap(px(6.)).children((0..SESSIONS_PER_CYCLE).map(|i| {
                            div()
                                .size(px(8.))
                                .rounded_full()
                                .bg(if i < completed { p.dot_on } else { p.dot_off })
                        })),
                    )
                    .child(div().w(px(1.)).h(px(16.)).bg(p.border))
                    .child(
                        div()
                            .id("focus-chip")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(15.))
                            .text_color(p.muted)
                            .cursor_pointer()
                            .hover(|s| s.text_color(p.fg))
                            .child(format!("{} focus", focus_label(focus_mins)))
                            .child(
                                svg()
                                    .path(IconName::ChevronDown.path())
                                    .size(px(14.))
                                    .text_color(p.muted),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu_open = !this.menu_open;
                                cx.notify();
                            })),
                    ),
            )
            // --- hint ---
            .child(
                div()
                    .mt(px(18.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(hint),
            )
            .when(self.menu_open, |root| root.child(self.focus_menu(focus_mins, &p, cx)))
    }
}

impl Popup {
    /// The focus-length picker, drawn over a backdrop that swallows the click
    /// that closes it (so that click can't also land on a button underneath).
    fn focus_menu(&self, current: u32, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let items = FOCUS_CHOICES.iter().enumerate().map(|(i, &(mins, label))| {
            let selected = mins == current;
            let timer = self.timer.clone();
            div()
                .id(("focus-option", i))
                .w_full()
                .h(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .text_size(px(15.))
                .cursor_pointer()
                .map(|el| {
                    if selected {
                        el.bg(p.accent).text_color(p.accent_fg).font_weight(FontWeight::SEMIBOLD)
                    } else {
                        el.text_color(p.fg).hover(|s| s.bg(p.btn))
                    }
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    timer.update(cx, |t, cx| t.set_focus_mins(mins, cx));
                    this.menu_open = false;
                    cx.notify();
                }))
        });

        deferred(
            div()
                .id("focus-menu-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(74.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .id("focus-menu")
                                .w(px(176.))
                                .p(px(8.))
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .rounded(px(18.))
                                .shadow_xl()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .children(items),
                        ),
                ),
        )
        .with_priority(1)
    }
}

fn round_button(
    id: &'static str,
    icon: IconName,
    diameter: f32,
    icon_size: f32,
    bg: Hsla,
    hover_bg: Hsla,
    fg: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .size(px(diameter))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .child(svg().path(icon.path()).size(px(icon_size)).text_color(fg))
        .on_click(on_click)
}

/// Track circle plus an arc for the time that's left, starting at 12 o'clock
/// and running clockwise.
fn ring(fraction_left: f32, track: Hsla, fill: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            let stroke = px(RING_STROKE);
            let center = bounds.center();
            let radius = (bounds.size.width.min(bounds.size.height) - stroke) / 2.0;
            paint_arc(window, center, radius, stroke, 0.0, 1.0, track);
            if fraction_left > 0.0 {
                paint_arc(window, center, radius, stroke, 0.0, fraction_left, fill);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// `from`/`to` are in turns (0.0 = top). Arcs are emitted in half-turn pieces,
/// since a single SVG-style arc can't describe a full circle.
fn paint_arc(
    window: &mut Window,
    center: Point<Pixels>,
    radius: Pixels,
    stroke: Pixels,
    from: f32,
    to: f32,
    color: Hsla,
) {
    let at = |turn: f32| {
        let a = turn * TAU;
        point(center.x + radius * a.sin(), center.y - radius * a.cos())
    };
    let mut path = PathBuilder::stroke(stroke);
    path.move_to(at(from));
    let mut cur = from;
    while cur < to - 1e-4 {
        let next = (cur + 0.5).min(to);
        path.arc_to(point(radius, radius), px(0.), false, true, at(next));
        cur = next;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn hint(t: &Timer) -> SharedString {
    if t.is_running() {
        let end = Local::now()
            + chrono::Duration::from_std(t.remaining()).unwrap_or_default();
        let what = if t.phase() == Phase::Focus { "focus" } else { "break" };
        format!("{what} until {}", end.format("%-I:%M %p")).into()
    } else if !t.is_pristine() {
        "paused · reset to restart this session".into()
    } else if t.phase() == Phase::Focus && t.completed() == 0 {
        "space to start · esc to hide".into()
    } else {
        "press reset to start a fresh cycle".into()
    }
}

fn focus_label(mins: u32) -> String {
    if mins >= 60 && mins % 60 == 0 {
        let h = mins / 60;
        format!("{h} hr{}", if h == 1 { "" } else { "s" })
    } else {
        format!("{mins} min")
    }
}

/// GPUI has no letter-spacing style; thin spaces between glyphs give the
/// same tracked-out caps look.
fn letterspaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 4);
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

fn tabular_numbers() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

#[derive(Clone, Copy)]
struct Palette {
    card: Hsla,
    border: Hsla,
    fg: Hsla,
    muted: Hsla,
    faint: Hsla,
    track: Hsla,
    btn: Hsla,
    btn_hover: Hsla,
    accent: Hsla,
    accent_hover: Hsla,
    accent_fg: Hsla,
    dot_on: Hsla,
    dot_off: Hsla,
}

impl Palette {
    fn for_appearance(appearance: WindowAppearance) -> Self {
        let c = |hex: u32| -> Hsla { rgb(hex).into() };
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                card: c(0x1C1B1A),
                border: c(0x2E2C2A),
                fg: c(0xF2F0ED),
                muted: c(0x9C978F),
                faint: c(0x6E6A64),
                track: c(0x2E2C2A),
                btn: c(0x2A2826),
                btn_hover: c(0x363431),
                accent: c(0xF2F0ED),
                accent_hover: c(0xFFFFFF),
                accent_fg: c(0x1C1B1A),
                dot_on: c(0xF2F0ED),
                dot_off: c(0x403D3A),
            },
            _ => Self {
                card: c(0xFFFFFF),
                border: c(0xE8E5E0),
                fg: c(0x1F1F1F),
                muted: c(0x8C8781),
                faint: c(0xB0ABA5),
                track: c(0xEDEAE6),
                btn: c(0xF0EEEA),
                btn_hover: c(0xE6E3DE),
                accent: c(0x1F1F1F),
                accent_hover: c(0x383838),
                accent_fg: c(0xFFFFFF),
                dot_on: c(0x1F1F1F),
                dot_off: c(0xDAD6D1),
            },
        }
    }
}
