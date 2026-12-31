// SPDX-License-Identifier: MPL-2.0

//! Satellites, logbook, pictures and propagation as a computer shows them: one thing at a time, and the rest one click
//! away. What they are made of is the same as on an iPad.

use gpui::{Context, Div, div, px, relative, rgb};
use perfect_sdr_propagation::reports::BANDS;

use super::desk::in_corner;
use super::sat::STRIP;
use super::*;
use crate::borders::{Border, Part};
use crate::orbit::{Pass, SATELLITES};
use crate::propagation::steps;
use crate::sat::tables::{ground, heading};
use crate::windows::Module;
use crate::words::prelude::*;

/// Width of what is at the left of a map.
const LIST: f32 = 320.0;
/// Width of the table of passes.
const PASSES: f32 = 640.0;

/// A value to read from some way off, with its name below it.
pub(super) fn large(value: impl Into<SharedString>, name: impl Into<SharedString>) -> Div {
    column()
        .min_w_0()
        .child(
            bold(value)
                .text_size(px(22.0))
                .line_height(px(27.0))
                .whitespace_nowrap()
                .text_color(rgb(hue().text_strong)),
        )
        .child(
            dim(name)
                .truncate()
                .text_size(px(small()))
                .line_height(px(17.0)),
        )
}

/// Where to look, in words.
fn toward(azimuth: f64) -> &'static str {
    const NAMES: [&str; 8] = [
        "North",
        "North-east",
        "East",
        "South-east",
        "South",
        "South-west",
        "West",
        "North-west",
    ];
    NAMES[(azimuth / 45.0).round() as usize % 8]
}

fn body() -> Div {
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .px(px(10.0))
        .pb(px(10.0))
        .gap(px(8.0))
}

impl Station {
    // Satellites

    pub(super) fn satellite_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.follow_moment();
        if let Some(signal) = self.signal_shown() {
            return self.satellite_signal(signal, cx);
        }
        let head = self
            .head(Some("Satellites"), cx)
            .child(self.radio_button(cx))
            .child(div().flex_1())
            .children(self.satellite_menus(cx));
        let head = head.child(self.set_up_button("Satellites", cx));
        let views = self.sat_views(cx);
        if self.sat.view != crate::sat::View::Map {
            let side = div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(LIST))
                .min_h_0()
                .child(self.satellite_side(cx));
            let view = self.sat_view(cx);
            let main = column().flex_1().min_w_0().min_h_0().gap(px(8.0));
            let body = body().child(side).child(main.child(views).child(view));
            return vec![head.into_any_element(), body.into_any_element()];
        }
        let map = match self.is_out(Module::Map) {
            true => self.away(vec![Module::Map], cx),
            false => {
                let corner = in_corner(self.out_button(Module::Map, cx));
                self.wide_map(false, cx).children(corner)
            }
        };
        // Until a station is located the sidebar provides the setup action.
        let show_passes = self.sky.home().is_some() || self.is_out(Module::Passes);
        let passes = (self.is_roomy() && show_passes).then(|| {
            div()
                .flex()
                .flex_none()
                .w(px(PASSES))
                .min_h_0()
                .child(self.passes_card(cx))
        });
        let below = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(px(8.0))
            .child(self.pass_panel(cx).min_w_0())
            .children(passes);
        let side = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(LIST))
            .min_h_0()
            .child(self.satellite_side(cx));
        let body = body().child(side).child(
            column()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .gap(px(8.0))
                .child(views)
                .children(self.time_bar(cx))
                .child(map.flex_none().h(px(self.world_height())))
                .children(
                    self.has_chart_strip()
                        .then(|| self.chart_strip(cx))
                        .flatten(),
                )
                .child(below),
        );
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The name and how long it is there, where to look in large letters, when, and how far it is.
    pub(super) fn where_to_look(&self, pass: Option<Pass>, moment: f64) -> [Div; 4] {
        let index = self.tracked;
        let (at, view) = (self.sky.at(index, moment), self.sky.view(index, moment));
        let up = view.filter(|v| v.elevation > 0.0);
        let side = |time: f64| {
            let view = self.sky.view(index, time);
            view.map_or("", |v| toward(v.azimuth))
        };
        let title = headline(self.time_left(pass, moment))
            .text_size(px(normal() + 4.0))
            .min_w_0()
            .truncate();
        let look = row().items_start().gap(px(sized(22.0, 10.0)));
        let look = match (up, pass) {
            (Some(v), _) => look
                .child(large(
                    toward(v.azimuth),
                    format!("Azimuth {:.0}°", v.azimuth),
                ))
                .child(large(format!("{:.0}°", v.elevation), "Above the horizon")),
            // The desktop summary shares its width with the plot and radio channels.
            // Keep the directions on their own line so long labels fit.
            (None, Some(p)) if desk() => look
                .child(large(self.sat_minute(p.rise), "Rise").flex_1())
                .child(large(format!("{:.0}°", p.highest), "Highest").flex_1())
                .child(large(self.sat_minute(p.set), "Set").flex_1()),
            (_, Some(p)) => look
                .child(large(
                    self.sat_minute(p.rise),
                    format!("Rises, {}", side(p.rise).to_lowercase()),
                ))
                .child(large(format!("{:.0}°", p.highest), "Highest"))
                .child(large(
                    self.sat_minute(p.set),
                    format!("Sets, {}", side(p.set).to_lowercase()),
                )),
            (None, None) if view.is_some() => look.child("Below your horizon"),
            _ => look.child(self.orbit_note(index)),
        };
        let when = match (up, pass) {
            (Some(_), Some(p)) => format!(
                "{} to {} {}, highest {:.0}°",
                self.sat_minute(p.rise),
                self.sat_minute(p.set),
                self.sat_zone(),
                p.highest
            ),
            (Some(_), None) => "Always at this place".into(),
            (None, Some(_)) => format!("Times in {}", self.sat_zone_words()),
            _ => String::new(),
        };
        let far = match (view, at) {
            (Some(v), Some(p)) => {
                let speed = match self.sky.orbit(index).is_some_and(|o| o.stationary) {
                    true => String::new(),
                    false => format!(", {}", self.sat_speed(v.speed)),
                };
                let (distance, height) = (self.sat_far(v.distance), self.sat_far(p.height));
                minus(format!("{distance} away{speed}, {height} high"))
            }
            _ => String::new(),
        };
        let below = at.map_or(String::new(), |p| {
            let ground = ground(&p);
            match self.sky.orbit(index).is_some_and(|o| o.stationary) {
                true => format!("Over {ground}"),
                false => format!("Flies {}, over {ground}", heading(&p).to_lowercase()),
            }
        });
        let small = |text: String| match text.is_empty() {
            true => div().hidden(),
            false => dim(text),
        };
        let far = column().child(small(far)).child(small(below));
        let when = match (up, pass) {
            (None, Some(p)) if desk() => row()
                .gap(px(5.0))
                .text_size(px(crate::theme::small()))
                .text_color(rgb(hue().text_soft))
                .child(side(p.rise))
                .child("→")
                .child(side(p.set))
                .child(div().flex_1())
                .child(dim(self.sat_zone())),
            _ => small(when),
        };
        [title, look, when, far]
    }

    /// How far the radio gets in MHz, if that is not enough for a signal. QO-100 is brought down by a converter.
    fn too_high(&self, channel: &crate::orbit::Channel) -> Option<f64> {
        let hz = self.at_receiver(channel.down);
        let most = self.current()?.range()?.1;
        (hz > most).then_some(most / 1e6)
    }

    /// What is below the map: where to look, when, and what can be heard.
    fn pass_panel(&self, cx: &mut Context<Self>) -> Div {
        let index = self.tracked;
        let (pass, moment) = self.moment();
        let up = self.sky.view(index, moment).filter(|v| v.elevation > 0.0);
        let ahead = self.tablet.ahead || self.is_sky_elsewhen();
        let [title, look, when, far] = self.where_to_look(pass, moment);
        let title = row()
            .gap(px(8.0))
            .child(title)
            .when(ahead, |d| {
                d.child(chip("now", "Back to now", MAIN).on_click(Self::act(cx, Self::back_to_now)))
            })
            .children(self.info("Sky plot", cx));
        let words = column()
            .flex_1()
            .min_w_0()
            .max_w(px(400.0))
            .gap(px(6.0))
            .children([title, look, when, far])
            // The chart is the slider if it is there.
            .when(pass.is_some() && !self.has_chart_strip(), |d| {
                d.child(
                    row()
                        .mt(px(6.0))
                        .max_w(px(340.0))
                        .gap(px(10.0))
                        .child(dim("Rise").text_size(px(small())))
                        .child(div().flex_1().child(self.slider(Slider::PassTime, cx)))
                        .child(dim("Set").text_size(px(small()))),
                )
            });
        let channels = SATELLITES[index].channels.iter().enumerate();
        let channels: Vec<_> = channels
            .map(|(i, c)| {
                let mut about = format!("RX {:.4} MHz", c.down);
                // One that stays at its place has none.
                let shift = up.map(|v| v.doppler(c.down) * 1e3);
                if let Some(shift) = shift.filter(|s| s.abs() >= 0.05) {
                    about = minus(format!("{about}, now {shift:+.1} kHz"));
                }
                if c.sends() {
                    about = format!("{about}, TX {}", c.up);
                }
                about = c.with_tones(about);
                let line = line().id(("channel", i));
                if let Some(most) = self.too_high(c) {
                    let about = format!("{about}. This radio ends at {most:.0} MHz");
                    return line
                        .child(two_lines(c.name, about))
                        .child(dim("Out of reach").flex_none());
                }
                line.child(two_lines(c.name, about)).child(self.listen_chip(
                    c,
                    if c.purpose().talks() {
                        "Open"
                    } else {
                        "Listen"
                    },
                    false,
                    cx,
                ))
            })
            .collect();
        let sending = self
            .send_frequency()
            .filter(|_| self.is_on("Follow send"))
            .map(|hz| {
                line().child(two_lines(
                    format!("Send on {:.4} MHz", hz / 1e6),
                    "With Doppler",
                ))
            });
        let list = column()
            .id("channels")
            .flex_1()
            .min_h_0()
            .pr(px(10.0))
            .overflow_y_scroll()
            .children(self.radio_words().map(|w| above(w).whitespace_normal()))
            .children(sending)
            .children(channels);
        card()
            .flex_row()
            .flex_1()
            .min_h_0()
            .p(px(14.0))
            .gap(px(14.0))
            .when(self.is_on("Sky plot"), |d| {
                d.child(
                    row().flex_none().h_full().child(
                        div()
                            .size(px(self.sky_size()))
                            .child(self.sky_plot(pass, moment)),
                    ),
                )
            })
            .child(words)
            .child(
                column()
                    .flex_grow(1.25)
                    .flex_basis(px(0.0))
                    .min_w_0()
                    .min_h_0()
                    .max_w(px(560.0))
                    .child(
                        row()
                            .flex_none()
                            .justify_between()
                            .child(headline("What to listen to"))
                            .child(
                                chip("edit frequencies", "Edit", false)
                                    .on_click(Self::act(cx, Self::edit_frequencies)),
                            ),
                    )
                    .child(self.scrolls("channels", list, cx)),
            )
    }

    /// Height of the map with the whole world, if there is enough left below it.
    fn world_height(&self) -> f32 {
        let width = self.window.0 - RAIL - LIST - 30.0;
        let high = self.window.1 - head_height() - 18.0 - self.time_bar_height();
        // Above it are the buttons for the views.
        let below = match self.has_chart_strip() {
            true => 262.0 + STRIP + 8.0,
            false => 248.0,
        };
        (width * 168.0 / 360.0).min(high - below).round()
    }

    fn sky_size(&self) -> f32 {
        let mut below =
            self.window.1 - head_height() - 58.0 - self.time_bar_height() - self.world_height();
        if self.has_chart_strip() {
            below -= STRIP + 8.0;
        }
        (below - 28.0).clamp(150.0, 270.0)
    }

    // Pictures

    pub(super) fn sstv_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sends = self.is_send_tab();
        let shown = match sends {
            true => self.shown_to_send(),
            false => self.shown_picture(),
        };
        let saved = self.is_picture_saved();
        let save = pictured(
            "save",
            "save",
            if saved { "Saved" } else { "Save picture" },
            !saved && self.received_now().is_some() && !self.is_reading_sound_file(),
        )
        .on_click(Self::act(cx, move |s| {
            if !saved {
                s.save_this_picture();
            }
        }));
        let head = self
            .shared_head("Pictures", super::set_up::PICTURES, cx)
            .children(shown.source.map(|name| {
                row()
                    .pl(px(12.0))
                    .gap(px(8.0))
                    .child(dim("Source"))
                    .child(bold(name))
            }))
            .child(div().flex_1())
            .child(self.view_button(cx))
            .child(
                pill("add", "Add to logbook", false).on_click(Self::act(cx, Self::start_contact)),
            )
            .children((!sends).then_some(save))
            .child(self.picture_radio(cx));
        let width = self.extent(Part::Picture);
        let file = (!sends && !self.is_correcting()).then(|| {
            let button = self.sound_file_button(
                &|id, label, reading| {
                    let (picture, ink) = if reading {
                        ("stop", hue().selected_text)
                    } else {
                        ("sound-file", hue().accent)
                    };
                    chip(id, "", reading)
                        .flex_1()
                        .h(px(38.0))
                        .gap(px(9.0))
                        .border_1()
                        .border_color(rgb(hue().line))
                        .child(icon(picture, 19.0, ink))
                        .child(label)
                        .named(label)
                },
                cx,
            );
            row()
                .flex_none()
                .gap(px(6.0))
                .child(button)
                .children(self.info(crate::sstv::from_file::TITLE, cx))
        });
        let signal = column()
            .flex_1()
            .min_w_0()
            .min_h(px(120.0))
            .child(self.panes(cx));
        let side = column()
            .flex_none()
            .w(px(width))
            .min_h_0()
            .gap(px(8.0))
            .child(self.picture_tabs(cx))
            .children(file)
            .child(signal);
        let preview = column().flex_1().min_w_0().min_h_0().gap(px(8.0));
        let (preview, side) = if sends {
            let (words, place) = Self::picture_place(shown, hue().transmit);
            (
                preview.child(Self::above_words(place, words)),
                self.send_desk(side, cx),
            )
        } else {
            let deeds = self.received_deeds(&|id, label, on| chip(id, label, on), cx);
            (
                preview.child(self.picture_main(shown, cx)).children(deeds),
                self.picture_desk(side, cx),
            )
        };
        let body = body()
            .gap(px(0.0))
            .child(preview)
            .child(self.border(Border::Part(Part::Picture), cx))
            .child(side);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The pictures that were saved, in about this width.
    pub(super) fn saved_card(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let pictures = self.picture_tiles(cx);
        let beside = (width / 130.0).round().clamp(3.0, 8.0) as usize;
        let content = if pictures.is_empty() {
            dim("Pictures you save are shown here.").into_any_element()
        } else {
            let list = column()
                .id("saved pictures")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(columns(beside, pictures));
            self.scrolls("saved pictures", list, cx).into_any_element()
        };
        card()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                row()
                    .flex_none()
                    .gap(px(8.0))
                    .child(
                        self.label("Saved pictures", "Saved pictures", cx)
                            .flex_1()
                            .font_weight(BOLD)
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(
                        chip("folder", "Open folder", false)
                            .on_click(Self::act(cx, |s| s.open_recordings = true)),
                    ),
            )
            .child(content)
    }

    /// The picture that is received, and what is known about it.
    pub(super) fn picture_main(&self, shown: crate::sstv::Shown, cx: &mut Context<Self>) -> Div {
        let color = self.current().map_or(hue().text, Radio::color);
        let (words, place) = Self::picture_place(shown, color);
        let picture = match self.is_out(Module::Picture) {
            true => self.away(vec![Module::Picture], cx),
            false => place.children(in_corner(self.out_button(Module::Picture, cx))),
        };
        Self::above_words(picture, words)
    }

    /// A line of words, and the picture with its progress in this color.
    fn picture_place(shown: crate::sstv::Shown, color: u32) -> (Div, Div) {
        let progress = shown.progress;
        let picture = column()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(hue().well))
            .child(div().flex_1().min_h_0().p(px(6.0)).child(shown.picture))
            .child(
                div()
                    .flex_none()
                    .h(px(4.0))
                    .child(div().h_full().w(relative(progress)).bg(rgb(color))),
            )
            .child(rounded_off(tight(14.0), None));
        let words = row()
            .flex_none()
            .h(px(30.0))
            .px(px(4.0))
            .gap(px(12.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                bold(shown.title)
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(hue().text_strong)),
            )
            .child(dim(shown.lines).flex_none())
            .when(progress > 0.0 && progress < 1.0, |d| {
                d.child(bold(format!("{:.0} %", progress * 100.0)).flex_none())
            })
            .child(div().flex_1())
            .child(dim(shown.note).min_w_0().truncate());
        (words, picture)
    }

    fn above_words(picture: Div, words: Div) -> Div {
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(4.0))
            .child(picture)
            .child(words)
    }

    /// Receiver controls, correction tools and the saved gallery below the spectrum.
    fn picture_desk(&self, side: Div, cx: &mut Context<Self>) -> Div {
        let width = self.extent(Part::Picture);
        let open = self.tablet.line;
        let volume = self.receiver().map_or(0.0, |r| r.volume);
        let place = self.receiver().map_or("No receiver".into(), |r| {
            format!("{:.4} MHz", r.frequency / 1e6)
        });
        let mode = self.receiver().map_or("", |r| r.mode.label());
        let picture_mode = crate::panels::choices("Picture mode")
            .get(self.choice("Picture mode"))
            .copied()
            .unwrap_or_default();
        let frequency = (open == Some("Frequency")).then(|| {
            column()
                .gap(px(8.0))
                .when(self.has_receiver_here(), |d| {
                    d.child(self.large_digits(290.0, cx))
                })
                .child(self.picture_places(cx))
        });
        let picture_modes = (open == Some("Picture mode")).then(|| self.picture_modes(cx));
        let modes = (open == Some("Receiver mode"))
            .then(|| row().child(self.mode_segments(cx).flex_1().min_w_0()));
        let controls = card()
            .flex_none()
            .p(px(0.0))
            .gap(px(0.0))
            .child(
                self.slide_row("Volume", Slider::Volume, format!("{volume:.0} %"), cx)
                    .px(px(12.0)),
            )
            .child(self.value_line("Frequency", "Frequency", place, frequency, cx))
            .child(self.value_line(
                "Picture mode",
                "Picture mode",
                picture_mode,
                picture_modes,
                cx,
            ))
            .child(self.value_line("Receiver mode", "Mode", mode, modes, cx));
        // What does not fit is scrolled.
        let bench = self.is_correcting().then(|| {
            let rows = self.bench_rows(&|id, label, on| chip(id, label, on), cx);
            let bench = card()
                .id("correct picture card")
                .pr(px(18.0))
                .flex_initial()
                .min_h(px(180.0))
                .overflow_y_scroll()
                .children(rows);
            self.scrolls("correct picture", bench, cx)
        });
        let is_full = self.window.1 < 900.0 && self.is_correcting();
        side.children(bench)
            .when(!is_full, |d| d.child(controls))
            .child(self.saved_card(width, cx).min_h(px(110.0)))
    }

    /// Keep the transmitter and template controls scrollable below the spectrum.
    fn send_desk(&self, side: Div, cx: &mut Context<Self>) -> Div {
        let rows = card()
            .id("send picture card")
            .pr(px(18.0))
            .flex_1()
            .min_h(px(230.0))
            .overflow_y_scroll()
            .child(self.send_picture_rows(|id, label, on| chip(id, label, on), cx));
        side.child(self.scrolls("send picture", rows, cx))
    }

    // Conditions

    pub(super) fn propagation_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = self.tablet.sheet;
        let list = |key: &'static str, name: &str, sheet: Sheet, cx: &mut Context<Self>| {
            let button = pill(key, format!("{name} {DOWN}"), open == Some(sheet));
            self.sheet_button(key, sheet, button, cx)
        };
        let head = self
            .shared_head("Digital", super::set_up::DIGITAL, cx)
            .child(self.view_segments(cx))
            .child(div().flex_1())
            .child(
                pill("load", "Refresh", self.propagation.is_loading())
                    .on_click(Self::act(cx, Self::update_propagation)),
            )
            .child(list(
                "propagation map",
                "On the map",
                Sheet::PropagationMap,
                cx,
            ))
            .child(list("web pages", "Web pages", Sheet::WebPages, cx));
        let head = head.child(self.set_up_button("Propagation", cx));
        if let Some(view) = self.air_view(cx) {
            let body = body().child(view.flex_1().min_w_0());
            return vec![head.into_any_element(), body.into_any_element()];
        }
        let map = match self.is_out(Module::PropagationMap) {
            true => self.away(vec![Module::PropagationMap], cx),
            false => {
                let corner = in_corner(self.out_button(Module::PropagationMap, cx));
                self.conditions_map(cx).children(corner).child(
                    div()
                        .absolute()
                        .top(px(12.0))
                        .left(px(12.0))
                        .occlude()
                        .child(self.map_location(cx)),
                )
            }
        };
        let body = body().child(self.conditions_card(cx)).child(map);
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn map_location(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        chip("my location", "My location", self.sky.home().is_none())
            .on_click(Self::act(cx, |s| s.open_settings("Station")))
    }

    /// The result first, then each band, then what it comes from.
    fn conditions_card(&self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let (title, text) = self.conditions(time);
        let home = self.sky.home().is_some();
        let chosen = self.map_band();
        let bands = if let Some(openings) = self.propagation.openings(time) {
            let rows = BANDS.iter().enumerate().map(|(i, band)| {
                let condition = openings.bands[i].condition();
                line()
                    .id(band.name)
                    .pressed(i == chosen)
                    .min_h(px(33.0))
                    .py(px(0.0))
                    .mx(px(5.0))
                    .px(px(7.0))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(i == chosen, |d| d.bg(rgb(hue().header)).rounded(px(7.0)))
                    .child(
                        bold(band.name)
                            .flex_none()
                            .w(px(46.0))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(steps(condition))
                    .child(div().flex_1())
                    .child(condition.label())
                    .on_click(Self::act(cx, move |s| {
                        s.set_option("Map band", BANDS[i].name)
                    }))
            });
            column().flex_none().children(rows.collect::<Vec<_>>())
        } else {
            // Band selection also controls the map before local reports arrive.
            let cells = BANDS.iter().enumerate().map(|(i, band)| {
                chip(band.name, band.name, i == chosen)
                    .px(px(2.0))
                    .on_click(Self::act(cx, move |s| {
                        s.set_option("Map band", BANDS[i].name)
                    }))
            });
            columns(5, cells).px(px(12.0))
        };
        let [reports, _] = self.propagation.times();
        let age = reports.map_or_else(|| "Not yet".to_string(), |at| crate::sync::ago(time - at));
        let open = self.tablet.line;
        let part = |name: &'static str, module, content: fn(&Self, &mut Context<Self>) -> Div| {
            (name, module, content)
        };
        let parts = [
            part("Beacons", Module::Beacons, |s, cx| {
                column().children(s.beacon_rows(cx))
            }),
            part("Broadcast bands", Module::Broadcast, |s, _| {
                column().children(s.broadcast_rows())
            }),
            part("Sun and magnetic field", Module::Magnetic, |s, _| {
                column()
                    .gap(px(8.0))
                    .child(s.magnetic_words())
                    .child(div().h(px(130.0)).child(s.magnetic_chart()))
            }),
        ];
        let parts: Vec<_> = parts
            .into_iter()
            .map(|(name, module, content)| {
                let help = match module {
                    Module::Beacons => "Beacons",
                    Module::Broadcast => "Shortwave broadcast",
                    _ => "Magnetic field",
                };
                let content = (open == Some(name)).then(|| {
                    if self.is_out(module) {
                        return self.away(vec![module], cx).h(px(90.0));
                    }
                    let out = self.out_button(module, cx);
                    let out = out.map(|b| row().justify_end().child(b));
                    column().gap(px(4.0)).children(out).child(content(self, cx))
                });
                self.value_line(name, help, "", content, cx)
            })
            .collect();
        let list = column()
            .id("conditions")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(bands)
            .child(div().h(px(12.0)).flex_none())
            .children(parts);
        card()
            .flex_none()
            .w(px(LIST))
            .min_h_0()
            .p(px(0.0))
            .gap(px(4.0))
            .child(
                column()
                    .flex_none()
                    .p(px(12.0))
                    .gap(px(4.0))
                    .child(headline(title))
                    .child(dim(text))
                    .when(home, |d| {
                        d.children(
                            self.propagation
                                .sun_now(time)
                                .0
                                .map(|flux| dim(format!("Solar flux {flux:.0}"))),
                        )
                    })
                    .when(self.is_out(Module::PropagationMap), |d| {
                        d.child(self.map_location(cx))
                    })
                    .child(
                        row()
                            .pt(px(8.0))
                            .justify_between()
                            .child(dim("Reports").text_size(px(small())))
                            .child(dim(age).text_size(px(small()))),
                    )
                    .child(
                        row()
                            .pt(px(8.0))
                            .justify_between()
                            .child(bold("Map band"))
                            .child(bold(BANDS[chosen].name).text_color(rgb(hue().text_strong))),
                    ),
            )
            .child(self.scrolls("conditions", list, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_where_to_look() {
        for (azimuth, side) in [(0.0, "North"), (134.0, "South-east"), (359.0, "North")] {
            assert_eq!(toward(azimuth), side);
        }
    }
}
