// SPDX-License-Identifier: MPL-2.0

//! Draws the window: top bar, the screen for one job, status bar. Also the parts several screens share, and the
//! Receive screen without its controls.

use gpui::accesskit::ActionData;
use gpui::{
    AccessibleAction, AnyElement, Bounds, ClickEvent, Context, CursorStyle, Div, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Role, ScrollEvent,
    SharedString, Stateful, Window, canvas, div, fill, point, px, relative, rgb, size,
};

use crate::borders::{Border, Part};
use crate::choice::At;
use crate::help;
use crate::phone::is_phone;
use crate::reader;
use crate::sample;
use crate::scope::Look;
use crate::station::*;
use crate::tablet::{fits_ipad, is_tablet, rounded_off};
use crate::theme::*;
use crate::themes::Frame;
use crate::windows::{Module, screen_key};
use crate::words::prelude::*;

/// How much an arrow key moves a slider, in percent.
const SLIDER_STEP: f32 = 2.0;

pub fn khz(hz: f64) -> String {
    if hz >= 1e6 {
        // Three digits at most, and none that says nothing.
        format!("{} MHz", (hz / 1e3).round() / 1e3)
    } else {
        format!("{} kHz", (hz / 1e3).round())
    }
}

pub fn mhz(hz: f64) -> String {
    format!("{:.4}", hz / 1e6)
}

impl Render for Station {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_locked_window(window) {
            return self.at(At::Main, |s| s.locked_window(window, cx));
        }
        self.at(At::Main, |s| s.main_window(window, cx))
    }
}

impl Station {
    fn main_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let size = window.viewport_size();
        let mut insets = window.insets().safe_area;
        let (phone, tablet) = (is_phone(size), is_tablet(size));
        self.phone.on = phone;
        self.tablet.on = tablet;
        set_phone(phone);
        set_tablet(tablet);
        set_desk(!fits_ipad());
        // The mark at the bottom of an iPad would cover the messages in the status bar, that of a phone the screens.
        // The buttons of Android need all their room.
        let mark = match cfg!(target_os = "android") {
            true => insets.bottom,
            false => insets.bottom.min(px(either(22.0, 12.0))),
        };
        let keyboard = window.insets().ime.bottom;
        self.typing.covered = keyboard > mark;
        // Behind what covers the screen nothing has to move.
        self.renew_functions(cx);
        let covered = self.dialog.is_some() || self.search.is_open() || self.tablet.covers();
        insets.bottom = if covered { mark } else { keyboard.max(mark) };
        let wood = if theme().frame == Frame::Wood {
            RAIL * 2.0
        } else {
            0.0
        };
        self.window = (
            f32::from(size.width) - wood,
            f32::from(size.height - insets.top - insets.bottom),
        );
        self.tablet.edges = insets;
        self.tablet.keyboard = f32::from(keyboard);
        self.take_picture(None);
        self.note_main_window(window, cx);
        if phone {
            self.window.0 -= f32::from(insets.left + insets.right);
        }
        let menus = self.front.is_none();
        reader::begin(window, cx);
        let (focus, open) = (self.focus.clone(), self.open_over());
        self.follow_focus(&focus, open, window, cx);
        let below = |this: u8| reader::behind(reader::is_below(this, open));
        let screen = reader::behind(open & !reader::SHEET != 0);
        let typing = keyboard > mark && !covered;
        self.follow_radio_screen(window);
        let content: Vec<AnyElement> = match phone {
            _ if self.radio_screen.open => vec![self.large_radio(window, cx)],
            _ if self.welcome.is_open() => {
                vec![self.welcome_screen((insets.left, insets.right), cx)]
            }
            _ if self.cards.open => self.card_editor(cx),
            true => vec![self.phone_screen(insets, typing, cx)],
            false => self.tablet_screen(cx),
        };
        drop(screen);
        let search = self.search_window(menus, window, cx);
        div()
            .id("station")
            .part(Role::Group, "Perfect SDR")
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                // The keyboard stays with the whole window, so that its keys do what they always do.
                window.prevent_default();
                window.focus(&this.focus, cx);
                this.touched(None)
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let focus = this.focus.clone();
                if this.steer(&focus, event, window, cx) {
                    return;
                }
                // Escape closes what is open first.
                let open = this.dialog.is_some() || this.menu.is_some() || this.popup.is_some();
                let open = open || this.search.is_open() || this.records_key();
                let busy = open || this.hint.is_some() || this.editing.is_some();
                let number = crate::macros::key_number(&event.keystroke);
                let is_macro = this.has_memory_keys() && number.is_some_and(|n| this.has_macro(n));
                if is_macro || (busy && event.keystroke.key != "f11") || !screen_key(event, window)
                {
                    this.at(At::Main, |s| s.key(event, cx));
                    this.steered();
                    // Android would hand the letter over once more, as text.
                    if cfg!(target_os = "android") {
                        cx.stop_propagation();
                    }
                }
            }))
            .capture_key_up(cx.listener(|this, event, _, _| this.key_up(event)))
            .on_modifiers_changed(
                cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, _| {
                    this.modifiers_changed(&event.modifiers)
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.moved(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.released()),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(hue().background))
            .when(theme().frame == Frame::Wood, |d| d.px(px(RAIL)))
            .text_color(rgb(hue().text))
            .font_family(theme().font.clone())
            .text_size(px(normal()))
            .line_height(px(if touch() { 20.0 } else { 18.0 }))
            .children(grain())
            .child(self.touches(cx))
            // The clock and the battery of an iPad lie over the window, and so does its keyboard.
            .pt(insets.top)
            .pb(insets.bottom)
            .children(content)
            .children(rails())
            .children(self.popup.filter(|_| menus).map(|popup| {
                let _below = below(reader::POPUP);
                self.list(popup, window, cx)
            }))
            .children(self.menu.filter(|_| menus).map(|menu| {
                let _below = below(reader::MENU);
                match tablet {
                    true => self.signal_menu(menu, cx),
                    false => self.context_menu(menu, window, cx),
                }
            }))
            .children(menus.then(|| self.spot_menu(window, cx)).flatten())
            .children(self.dialog.map(|dialog| {
                let _below = below(reader::DIALOG);
                let window = self.dialog_window(dialog, cx);
                match phone {
                    false => window
                        .pb(keyboard)
                        .when(keyboard > mark, |d| d.pt(insets.top)),
                    true => window
                        .pt(insets.top)
                        .pb(keyboard.max(mark))
                        .pl(insets.left)
                        .pr(insets.right),
                }
            }))
            .children(self.hint.filter(|_| menus).map(|hint| {
                let _below = below(reader::HINT);
                self.explanation(hint, window, cx)
            }))
            .children(search)
            .children(behind_system_bars(insets.top, mark).into_iter().flatten())
    }
}

/// The signs in the bars of Android are always light, so a bright theme gets something dark behind them.
pub fn behind_system_bars(top: Pixels, bottom: Pixels) -> Option<[Div; 2]> {
    let strip = || div().absolute().left_0().w_full().bg(rgb(0x1e1e1e));
    (cfg!(target_os = "android") && is_bright())
        .then(|| [strip().top_0().h(top), strip().bottom_0().h(bottom)])
}

/// Draws a slider that stands at this part of its way.
pub fn paint_slider(bounds: Bounds<Pixels>, value: f32, window: &mut Window) {
    let (x, y, w) = (bounds.origin.x, bounds.origin.y, bounds.size.width);
    let bar = |from: Pixels, top: f32, width: Pixels, height: f32| Bounds {
        origin: point(from, y + px(top)),
        size: size(width, px(height)),
    };
    let whole = f32::from(bounds.size.height);
    if tablet() {
        let (thick, thumb) = (sized(5.0, 4.0), sized(24.0, 14.0));
        let line = (whole - thick) / 2.0;
        let left = x + (w - px(thumb)) * value;
        let round = |width, color| {
            let bar = bar(x, line, width, thick);
            fill(bar, rgb(color)).corner_radii(px(thick / 2.0))
        };
        window.paint_quad(round(w, hue().button_lit));
        window.paint_quad(round(left - x + px(thumb / 2.0), hue().thumb));
        let knob = bar(left, (whole - thumb) / 2.0, px(thumb), thumb);
        let color = if is_bright() { hue().thumb } else { 0xffffff };
        let knob = fill(knob, rgb(color)).corner_radii(px(thumb / 2.0));
        window.paint_quad(knob);
        return;
    }
    let line = (whole - 3.0) / 2.0;
    window.paint_quad(fill(bar(x, line, w, 3.0), rgb(hue().well)));
    window.paint_quad(fill(bar(x, line, w * value, 3.0), rgb(hue().slider)));
    let (wide, high) = either((14.0, 26.0), (9.0, 15.0));
    let left = x + (w - px(wide)) * value;
    let thumb = bar(left, (whole - high) / 2.0, px(wide), high);
    window.paint_quad(fill(thumb, rgb(hue().thumb)).corner_radii(px(1.0)));
}

impl Station {
    /// The small "i" beside a control, if they are switched on.
    pub fn info(&self, key: &'static str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.config.help.then(|| {
            div()
                .id(SharedString::from(format!("info {key}")))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(15.0))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(hue().text_dim))
                        .bg(rgb(hue().panel))
                        .text_size(px(11.0))
                        .line_height(px(13.0))
                        .font_weight(MEDIUM)
                        .text_color(rgb(hue().text_soft))
                        .hover(|d| d.bg(rgb(hue().text_soft)).text_color(rgb(hue().panel)))
                        .silent("i"),
                )
                .named(format!("About {}", help::title(key)))
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.hint = Some((key, event.position()));
                    cx.notify();
                }))
        })
    }

    /// A text with its info button.
    pub fn label(
        &self,
        text: impl Into<SharedString>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .gap(px(3.0))
            .whitespace_nowrap()
            .child(text.into())
            .children(self.info(key, cx))
    }

    /// A headline with its info button.
    pub fn title(
        &self,
        text: impl Into<SharedString>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        self.label(text, key, cx).font_weight(BOLD)
    }

    /// What a slider is set to, in words.
    pub fn slider_words(&self, slider: Slider) -> String {
        match slider {
            Slider::Width => {
                let width = self.receiver().map_or(0.0, |r| r.width);
                format!("{width} kHz")
            }
            Slider::Squelch => self.squelch_words(),
            Slider::Gain => self.gain_words(),
            Slider::Morse | Slider::MorseHere => self.morse_speed_words(),
            _ => (self.waterfall_words(slider))
                .unwrap_or_else(|| format!("{:.0} %", self.value(slider))),
        }
    }

    pub fn slider(&self, slider: Slider, cx: &mut Context<Self>) -> Stateful<Div> {
        let percent = self.value(slider).clamp(0.0, 100.0);
        let value = percent / 100.0;
        let places = self.places.clone();
        let step = move |s: &mut Self, by: f32| {
            let now = s.value(slider);
            s.set_value(slider, (now + by).clamp(0.0, 100.0));
        };
        let change = |by: f32| {
            cx.listener(move |this, _: &(), _, cx| {
                step(this, by);
                cx.notify();
            })
        };
        let (less, more) = (change(-SLIDER_STEP), change(SLIDER_STEP));
        let set = cx.listener(move |this, to: &f64, _, cx| {
            this.set_value(slider, to.clamp(0.0, 100.0) as f32);
            cx.notify();
        });
        div()
            .id(SharedString::from(format!("slide {slider:?}")))
            .control(Role::Slider)
            .named(slider.name())
            .valued(self.slider_words(slider))
            .percent(percent, SLIDER_STEP)
            .on_reader(AccessibleAction::Decrement, move |_, window, cx| {
                less(&(), window, cx)
            })
            .on_reader(AccessibleAction::Increment, move |_, window, cx| {
                more(&(), window, cx)
            })
            .on_reader(AccessibleAction::SetValue, move |data, window, cx| {
                if let Some(ActionData::NumericValue(value)) = &data {
                    set(value, window, cx)
                }
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "left" | "down" => -SLIDER_STEP,
                    "right" | "up" => SLIDER_STEP,
                    "pagedown" => -5.0 * SLIDER_STEP,
                    "pageup" => 5.0 * SLIDER_STEP,
                    "home" => -100.0,
                    "end" => 100.0,
                    _ => return,
                };
                step(this, by);
                cx.stop_propagation();
                cx.notify();
            }))
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(if tablet() {
                sized(44.0, 26.0)
            } else {
                either(39.0, 18.0)
            }))
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Slider(slider), bounds);
                    },
                    move |bounds, (), window, _| paint_slider(bounds, value, window),
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.grab(slider, event.position);
                    cx.notify();
                }),
            )
            .child(Self::finger(cx, move |s, position| {
                s.grab(slider, position);
                true
            }))
    }

    /// One line of controls: name, slider, value.
    pub fn slider_row(
        &self,
        name: &'static str,
        slider: Slider,
        value: String,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .h(px(either(39.0, 26.0)))
            .gap(px(10.0))
            .child(
                div()
                    // Some languages need more room.
                    .min_w(px(either(104.0, 92.0)))
                    .flex_none()
                    .whitespace_nowrap()
                    .child(self.label(name, name, cx)),
            )
            .child(self.slider(slider, cx))
            .child(
                row()
                    .justify_end()
                    .w(px(either(76.0, 62.0)))
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(rgb(hue().text_soft))
                    .child(value),
            )
    }

    /// A bar for a level between 0 and 1, with a mark at the recent peak.
    pub fn meter(&self, level: f32, peak: f32, color: u32, height: f32) -> Div {
        div()
            .relative()
            .w_full()
            .h(px(height))
            .bg(rgb(hue().well))
            .child(
                div()
                    .h_full()
                    .w(relative(level.clamp(0.0, 1.0)))
                    .bg(rgb(color)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(px(2.0))
                    .left(relative(peak.clamp(0.0, 0.995)))
                    .bg(rgb(hue().text_strong)),
            )
    }

    // Radios

    pub fn panes(&self, cx: &mut Context<Self>) -> Div {
        let (radios, columns) = self.arrangement();
        let area = column().flex_1().min_w_0().min_h_0();
        if radios.is_empty() && !self.radios.is_empty() {
            let out = self.radios.iter().map(|r| Module::Radio(r.device));
            return self.away(out.filter(|m| self.is_out(*m)).collect(), cx);
        }
        if radios.is_empty() {
            return area.child(self.start_page(cx));
        }
        // Notes the size, which is needed when the border beside it is dragged.
        let note = |column: bool, index: usize| {
            let places = self.places.clone();
            canvas(
                move |bounds, _, _| {
                    places
                        .borrow_mut()
                        .insert(Place::Pane(column, index), bounds);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        };
        let mut area = area;
        let heights = self.shares(Border::Rows, radios.len().div_ceil(columns));
        for (r, line) in radios.chunks(columns).enumerate() {
            let widths = self.shares(Border::Columns, line.len());
            let mut cells = row()
                .relative()
                .items_stretch()
                .flex_1()
                .flex_grow(heights[r])
                .min_h_0()
                .child(note(false, r));
            for (c, radio) in line.iter().enumerate() {
                if c > 0 {
                    // Rows have the same borders, but every element needs its own name.
                    cells = cells.child(
                        div()
                            .id(("line", r))
                            .flex()
                            .child(self.border(Border::Columns(c - 1), cx)),
                    );
                }
                let pane = self
                    .pane(radio, columns == 1, cx)
                    .relative()
                    .flex_grow(widths[c]);
                cells = cells.child(pane.child(note(true, c)));
            }
            if r > 0 {
                area = area.child(self.border(Border::Rows(r - 1), cx));
            }
            area = area.child(cells);
        }
        area
    }

    pub fn pane(&self, radio: &Radio, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let device = radio.device;
        let here = At::On(self.place());
        let current = self.receiver().is_some_and(|r| r.device == device);
        let own = self.inside.is_some();
        let bare = self.inside.is_some_and(|i| i.bare);
        let receive = own || self.screen == Screen::Receive;
        let maximized = receive && self.maximized == Some(device);
        // The small one below the satellite map has no room for the bars.
        let small = !own && !tablet() && self.screen == Screen::Satellites && !self.shows_qo100();
        // Narrow panes only name what must be known: that the signals are made up.
        let info = if wide {
            radio.info()
        } else if radio.is_sample() {
            "Sample".into()
        } else {
            String::new()
        };
        let head = row()
            .flex_none()
            .h(px(26.0))
            .pl(px(8.0))
            .pr(px(2.0))
            .bg(rgb(if current {
                hue().row_selected
            } else {
                hue().header
            }))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                row()
                    .id("name")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .child(square(radio.color(), 10.0).flex_none())
                    // Without room it is cut off, not drawn over the buttons.
                    .child(bold(self.radio_title(radio)).min_w_0().truncate())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(hue().text_soft))
                            .child(info),
                    )
                    .on_click(Self::act(cx, move |s| {
                        if s.receiver().is_none_or(|r| r.device != device)
                            && let Some(index) = s.receivers.iter().position(|r| r.device == device)
                        {
                            s.select(index);
                        }
                    })),
            )
            .children(self.past_label(radio, cx))
            .children(self.info("Spectrum window", cx))
            .child(
                flat("wider", "\u{2212}")
                    .named("Zoom out")
                    .on_click(Self::act(cx, move |s| s.zoom(device, 1))),
            )
            .child(
                row()
                    .justify_center()
                    .min_w(px(58.0))
                    .child(khz(radio.span)),
            )
            .child(
                flat("narrower", "+")
                    .named("Zoom in")
                    .on_click(Self::act(cx, move |s| s.zoom(device, -1))),
            )
            .child(
                flat("run", if radio.running { "Stop" } else { "Start" })
                    .on_click(Self::act(cx, move |s| {
                        s.set_running(device, !s.radio(device).is_some_and(|r| r.running))
                    })),
            )
            .when(!own, |d| {
                d.child(
                    flat("size", if maximized { "Restore" } else { "Maximize" }).on_click(
                        Self::act(cx, move |s| {
                            s.show(Screen::Receive);
                            s.maximized = (!maximized).then_some(device);
                        }),
                    ),
                )
                .children(self.out_button(Module::Radio(device), cx))
                .child(
                    close("disconnect")
                        .named("Disconnect")
                        .on_click(Self::act(cx, move |s| s.disconnect(device))),
                )
            });

        let head = match tablet() {
            true if desk() => self.desk_pane_head(radio, cx),
            true => self.pane_head(radio, cx),
            false => head,
        };
        let mut look = self.look(radio, radio.center, radio.span, small);
        let pointer = radio.scope.borrow().pointer;
        look.aim = pointer.and_then(|p| self.aim(device, p));
        let cursor = match pointer {
            Some(p) if radio.scope.borrow().on_level_scale(p) => CursorStyle::ResizeUpDown,
            Some(p) if radio.scope.borrow().on_axis(p) => CursorStyle::ResizeUpDown,
            Some(p) if radio.scope.borrow().on_time_scale(p) => CursorStyle::ResizeUpDown,
            Some(p) if let Some(cursor) = self.box_cursor(device, p) => cursor,
            _ if self.held_band().is_some_and(|h| h.moved) => CursorStyle::ClosedHand,
            Some(p) if self.on_edge(device, p) => CursorStyle::ResizeLeftRight,
            Some(p) if self.on_channel(device, p) => CursorStyle::OpenHand,
            _ => CursorStyle::Crosshair,
        };
        let scope = radio.scope.clone();
        let hovered = radio.scope.clone();
        let own = self.own_mark(device);
        let spectrum = div()
            .id("spectrum")
            .picture(format!(
                "Spectrum and waterfall, {} to {} MHz",
                mhz(radio.center - radio.span / 2.0 + self.lift()),
                mhz(radio.center + radio.span / 2.0 + self.lift())
            ))
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .cursor(cursor)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        let mut scope = scope.borrow_mut();
                        scope.paint(bounds, &look, window, cx);
                        if let Some((hz, width)) = own {
                            scope.paint_place(hz, width, window, cx);
                        }
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.press(device, event.position, event.click_count);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_menu(device, event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if let Some(radio) = this.radio(device) {
                    radio.scope.borrow_mut().pointer = Some(event.position);
                    cx.notify();
                }
            }))
            .on_hover(move |inside, window, _| {
                if !inside {
                    hovered.borrow_mut().pointer = None;
                    window.refresh();
                }
            })
            .child(Self::finger(cx, move |s, position| {
                s.touch_scope(device, position)
            }))
            .child(Self::long_press(cx, move |s, position| {
                s.open_menu(device, position)
            }))
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                if this.swipe(device, event) {
                    cx.notify();
                    return;
                }
                if this.wheel_rewinds(device, event.position, event.modifiers.shift) {
                    let steps = this.scroll_steps(&event.delta);
                    if steps != 0.0 {
                        this.wheel(device, steps);
                        cx.notify();
                    }
                    return;
                }
                let steps = this.tuning_steps(event);
                // The wheel also works in a window that was not clicked before.
                this.at(here, |s| {
                    if steps != 0.0 && s.receiver().is_some_and(|r| r.device == device) {
                        s.nudge(steps);
                        cx.notify();
                    }
                });
            }));
        div()
            .id(("radio", device))
            .part(Role::Group, crate::words::raw(radio.name()))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .when(!bare, |d| d.child(head))
            .children(self.tuning_row(device, cx))
            .child(
                column()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(spectrum)
                    .children(self.measured(radio, cx))
                    .children(self.left_behind(device, cx)),
            )
            .when(receive && !bare && self.is_on("Navigator"), |d| {
                d.child(self.navigator(radio, cx))
            })
            .when(tablet(), |d| {
                let several = self.radios.len() > 1 && receive;
                let outline = (current && several).then(|| radio.color());
                d.relative().child(rounded_off(tight(12.0), outline))
            })
    }

    /// How this part of what a radio receives is drawn. A `small` picture has no room for the bars.
    pub fn look(&self, radio: &Radio, center: f64, span: f64, small: bool) -> Look {
        let device = radio.device;
        let air = self.air(radio);
        let names = match self.config.names && radio.is_sample() {
            true => sample::names()
                .into_iter()
                .map(|(hz, name)| (hz, name.into()))
                .collect(),
            false => self.names_on_air(air.as_ref()),
        };
        Look {
            center,
            span,
            color: radio.color(),
            palette: self.config.palette,
            floor: self.value(Slider::Floor),
            contrast: self.value(Slider::Contrast),
            peak_hold: self.config.peak_hold,
            transmitting: self.is_testing()
                && (self.place() == Screen::Transmit
                    || self.has_columns() && self.place() == Screen::Receive)
                && self.receiver().is_some_and(|r| r.device == device),
            marks: self.marks(device),
            aim: None,
            names,
            flags: match small {
                true => Vec::new(),
                false => [self.flags(center, span), self.broadcast_flags(center, span)].concat(),
            },
            saved: match small {
                true => Vec::new(),
                false => self.scope_marks(center, span),
            },
            plan: self.band_parts(center - span / 2.0, center + span / 2.0),
            unit: if radio.is_sample() { "dBm" } else { "dB" },
            band_plan: self.has_band_plan() && !small && self.if_offset(device).is_none(),
            level_scale: self.is_on("Level scale") && !small,
            range: match self.option("Level range") {
                "60 dB" => 60.0,
                "120 dB" => 120.0,
                _ => 90.0,
            },
            part: self.part(),
            style: self.signal_style(),
            persistence: self.is_on("Persistence"),
            relief: self.is_on("3D view"),
            follow: match self.option("Smoothing") {
                "Off" => (1.0, 1.0),
                "Low" => (0.7, 0.5),
                "High" => (0.2, 0.08),
                _ => (0.5, 0.28),
            },
            ages: None,
            air,
            treat: self.treat(),
            writing: self.writing(),
            grid: self.is_on(crate::waterfall::GRID),
            shifted: (self.lift(), self.transverter()),
            wave: self.wave(radio).filter(|_| !small),
        }
    }

    /// Above the spectrum in its own window: the frequency in large digits that tune, mode, width and level.
    fn tuning_row(&self, device: usize, cx: &mut Context<Self>) -> Option<Div> {
        self.inside
            .filter(|_| self.window.0 > 760.0 && self.window.1 > 420.0)?;
        let on = |r: &Receiver| r.device == device;
        let index = match self.receiver().is_some_and(on) {
            true => self.selected(),
            false => self.receivers.iter().position(on)?,
        };
        let rx = &self.receivers[index];
        let radio = self.radio(device)?;
        let scale = (self.window.0 / 1280.0).clamp(1.0, 1.5);
        let level = self.level(rx);
        Some(
            row()
                .flex_none()
                .gap(px(20.0 * scale))
                .px(px(14.0 * scale))
                .py(px(5.0 * scale))
                .border_b_1()
                .border_color(rgb(hue().line))
                .whitespace_nowrap()
                .overflow_hidden()
                .child(self.digits(index, scale, cx).flex_none())
                .child(
                    div()
                        .text_size(px(20.0 * scale))
                        .line_height(px(26.0 * scale))
                        .font_weight(MEDIUM)
                        .child(rx.mode.label()),
                )
                .child(
                    dim(format!("{} kHz", rx.width))
                        .text_size(px(14.0 * scale))
                        .line_height(px(20.0 * scale)),
                )
                .child(div().w(px(262.0)).flex_none().child(self.signal_meter(
                    self.fraction(level),
                    rx.peak,
                    radio.color(),
                )))
                .children(level.map(|l| {
                    let unit = if radio.is_sample() { "dBm" } else { "dB" };
                    div()
                        .text_size(px(14.0 * scale))
                        .line_height(px(20.0 * scale))
                        .child(format!("{:.0} {unit}", l.0))
                })),
        )
    }

    /// Says that the receiver is silent because the radio shows another part of the band, and leads back.
    fn left_behind(&self, device: usize, cx: &mut Context<Self>) -> Option<Div> {
        let rx = self.left(device)?;
        let id = rx.id;
        let index = self.receivers.iter().position(|r| r.id == id)?;
        let place = mhz(rx.frequency + self.lift());
        Some(
            row()
                .absolute()
                .bottom(px(10.0))
                .left_0()
                .w_full()
                .justify_center()
                .child(
                    row()
                        .id("left behind")
                        .occlude()
                        .max_w_full()
                        .gap(px(12.0))
                        .py(px(6.0))
                        .pl(px(12.0))
                        .pr(px(6.0))
                        .bg(rgb(hue().popup))
                        .border_1()
                        .border_color(rgb(hue().accent))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(div().min_w_0().truncate().child(format!(
                            "Receiver {} stays on {place}. It is silent while the radio is here.",
                            index + 1
                        )))
                        .child(
                            button("come back", format!("Back to {place}"), MAIN)
                                .flex_none()
                                .on_click(Self::act(cx, move |s| {
                                    if let Some(i) = s.receivers.iter().position(|r| r.id == id) {
                                        s.select(i);
                                    }
                                })),
                        ),
                ),
        )
    }

    /// A wider part of the band; the bright part is what the spectrum above shows.
    fn navigator(&self, radio: &Radio, cx: &mut Context<Self>) -> Stateful<Div> {
        let (device, center, span, color) = (radio.device, radio.center, radio.span, radio.color());
        let whole = span * AROUND;
        // It would slip away under the pointer.
        let held = self.drags_navigator(device);
        if !held && (radio.around.get() - center).abs() > whole * 0.44 {
            radio.around.set(center);
        }
        let around = radio.around.get();
        let place = move |hz: f64| ((hz - around) / whole + 0.5) as f32;
        let step = [50e3, 100e3, 200e3, 500e3, 1e6, 2e6, 5e6]
            .into_iter()
            .find(|s| whole / s < 12.0)
            .unwrap_or(10e6);
        let decimals = usize::from(step < 1e6);
        let lift = self.lift();
        let first = ((around - whole / 2.0 + lift) / step).ceil() as i64;
        let names = (first..first + 13)
            .map(|n| n as f64 * step - lift)
            .filter(|hz| (0.025..0.975).contains(&place(*hz)))
            .map(|hz| {
                let bright = (hz - center).abs() < span / 2.0;
                div()
                    .absolute()
                    .left(relative(place(hz)))
                    .ml(px(-30.0))
                    .w(px(60.0))
                    .flex()
                    .justify_center()
                    .text_color(rgb(if bright {
                        hue().text_strong
                    } else {
                        hue().text_dim
                    }))
                    .child(format!("{:.decimals$}", (hz + lift) / 1e6))
            });
        // Where the receivers are, also those outside of the picture.
        let marks = self
            .marks(device)
            .into_iter()
            .filter(|m| (0.0..1.0).contains(&place(m.frequency)))
            .map(|m| {
                let bright = if m.selected {
                    hue().text_strong
                } else {
                    hue().text_faint
                };
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(relative(place(m.frequency)))
                    .w(px(2.0))
                    .bg(rgb(bright))
            });
        let places = self.places.clone();
        div()
            .id("navigator")
            .relative()
            .flex_none()
            .h(px(if tablet() { 28.0 } else { 24.0 }))
            .overflow_hidden()
            .bg(rgb(hue().background))
            .border_t_1()
            .border_color(rgb(hue().edge))
            .text_size(px(small()))
            .line_height(px(if tablet() { 26.0 } else { 22.0 }))
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Navigator(device), bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(relative(place(center - span / 2.0)))
                    .w(relative((1.0 / AROUND) as f32))
                    .bg(rgb(hue().button_lit))
                    .border_l_1()
                    .border_r_1()
                    .border_color(rgb(hue().accent))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .h(px(3.0))
                            .bg(rgb(color)),
                    ),
            )
            .children(marks)
            .children(names)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.grab_navigator(device, event.position);
                    cx.notify();
                }),
            )
            .child(Self::finger(cx, move |s, position| {
                s.grab_navigator(device, position);
                true
            }))
    }

    // Table of receivers

    pub fn table(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        // Number, radio, frequency, mode, width, level, volume, output, buttons.
        let line = |cells: [AnyElement; 9]| {
            let [
                number,
                radio,
                frequency,
                mode,
                width,
                level,
                volume,
                output,
                buttons,
            ] = cells;
            row()
                .w_full()
                .whitespace_nowrap()
                .child(div().w(px(42.0)).pl(px(8.0)).flex_none().child(number))
                .child(
                    div()
                        .w(px(139.0))
                        .min_w(px(60.0))
                        .overflow_hidden()
                        .child(radio),
                )
                .child(div().w(px(124.0)).min_w(px(72.0)).child(frequency))
                .child(div().w(px(69.0)).min_w(px(40.0)).child(mode))
                .child(div().w(px(84.0)).min_w(px(60.0)).child(width))
                .child(div().w(relative(0.21)).flex_none().child(level))
                .child(
                    row()
                        .w(relative(0.15))
                        .flex_none()
                        .pl(px(12.0))
                        .child(volume),
                )
                .child(div().flex_1().min_w(px(108.0)).pl(px(12.0)).child(output))
                .child(
                    row()
                        .w(px(84.0))
                        .flex_none()
                        .justify_end()
                        .pr(px(4.0))
                        .child(buttons),
                )
        };
        let head = line([
            "RX".into_any_element(),
            self.label("Radio", "Receivers table", cx)
                .into_any_element(),
            "Frequency".into_any_element(),
            "Mode".into_any_element(),
            "Width".into_any_element(),
            "Level".into_any_element(),
            "Volume".into_any_element(),
            self.label("Out", "Out", cx).into_any_element(),
            row()
                .gap(px(4.0))
                .children(self.info("Mute", cx))
                .children(self.out_button(Module::Receivers, cx))
                .into_any_element(),
        ]);
        let rows: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .filter_map(|(i, rx)| Some((i, rx, self.radio(rx.device)?)))
            .map(|(i, rx, radio)| {
                let number = row()
                    .justify_center()
                    .size(px(18.0))
                    .bg(rgb(radio.color()))
                    .text_color(rgb(hue().accent_text))
                    .child(bold((i + 1).to_string()));
                let small = |id: &'static str, label: &'static str, on: bool| {
                    button(id, label, on)
                        .h(px(20.0))
                        .min_w(px(24.0))
                        .px(px(6.0))
                        .text_size(px(small()))
                };
                let mute = small("mute", if rx.muted { "Muted" } else { "Mute" }, rx.muted)
                    .w(px(48.0))
                    .on_click(Self::act(cx, move |s| {
                        let rx = &mut s.receivers[i];
                        rx.set_muted(!rx.muted);
                        s.sync();
                    }));
                let output = row()
                    .gap(px(2.0))
                    .children([(1, "L"), (0, "Both"), (2, "R")].map(|(ear, label)| {
                        small(label, label, rx.output == ear)
                            .on_click(Self::act(cx, move |s| s.set_output(i, ear)))
                    }));
                let end = row()
                    .gap(px(4.0))
                    .child(mute)
                    .child(close("close").on_click(Self::act(cx, move |s| s.close_receiver(i))));
                line([
                    number.into_any_element(),
                    div()
                        .truncate()
                        .child(self.radio_title(radio))
                        .into_any_element(),
                    div()
                        .font_weight(MEDIUM)
                        .child(mhz(rx.frequency + self.lift()))
                        .into_any_element(),
                    rx.mode.label().into_any_element(),
                    format!("{} kHz", rx.width).into_any_element(),
                    self.meter(self.fraction(self.level(rx)), rx.peak, radio.color(), 9.0)
                        .into_any_element(),
                    self.slider(Slider::RowVolume(i), cx).into_any_element(),
                    output.into_any_element(),
                    end.into_any_element(),
                ])
                .id(("receiver", i))
                .flex_none()
                .h(px(28.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(i == self.selected(), |d| {
                    d.bg(rgb(hue().row_selected)).pressed(true)
                })
                .on_click(Self::act(cx, move |s| s.select(i)))
            })
            .collect();
        self.scrolls("receivers", div()
            .id("receivers")
            .flex()
            .flex_col()
            .flex_none()
            .h(px(self.extent(Part::Receivers)))
            .bg(rgb(hue().panel))
            .overflow_y_scroll()
            .child(head.flex_none().h(px(25.0)).text_color(rgb(hue().text_dim)))
            .when(rows.is_empty(), |d| {
                let text = match self.radios.is_empty() {
                    true => "Connect a radio, then its receivers are listed here with their level and volume.",
                    false => "No receiver yet. Press New RX, or click a signal in the spectrum.",
                };
                d.child(dim(text).p(px(8.0)))
            })
            .children(rows), cx)
    }
}
