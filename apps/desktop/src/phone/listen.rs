// SPDX-License-Identifier: MPL-2.0

//! The page to listen: frequency, picture, and below it the few things that are changed all the time, with their values.
//! Touching one of them opens only what belongs to it, over the lower part of the screen.

use gpui::{AnyElement, Context, Div, Edges, Pixels, SharedString, Stateful, div, px, rgb};

use super::kit::*;
use super::{Page, Sheet};
use crate::cluster::ON_SCOPE;
use crate::screen::{khz, mhz};
use crate::station::*;
use crate::theme::*;
use crate::themes::Meter;
use crate::words::prelude::*;

pub const STEPS: [f64; 6] = [100.0, 1e3, 2.5e3, 5e3, 12.5e3, 25e3];
/// Behind the saved frequencies.
const BANDS: usize = 1;
const BEFORE: usize = BANDS + 1;

impl Station {
    /// Lying on its side, the controls are beside the spectrum.
    pub fn listen_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let beside = (area.0 * 0.46).clamp(310.0, 400.0);
        let (signal_width, width) = match lies {
            true => (area.0 - beside, beside),
            false => (area.0, area.0),
        };
        let past = self
            .current()
            .and_then(|radio| self.past_label(radio, cx))
            .map(|label| {
                label
                    .absolute()
                    .top(px(8.0))
                    .left(px(8.0))
                    .pl(px(12.0))
                    .bg(rgb(hue().popup))
            });
        let signal = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.signal_page((signal_width, area.1), cx))
            .children(past)
            .children(self.message(cx));
        let top = self.listen_top(cx);
        let frequency = self.frequency_box(width, cx);
        let below = self.receiver().is_some().then(|| self.listen_row(cx));
        let here = self.here_chip(cx).map(|c| c.mx(px(12.0)).my(px(4.0)));
        let below = below.map(|b| column().flex_none().children(here).child(b));
        let morse = self.morse_strip(chip, cx);
        let digital = self.digital_strip(chip, cx);
        if lies {
            let controls = column()
                .id("beside")
                .flex_none()
                .w(px(beside))
                .min_h_0()
                .overflow_y_scroll()
                .border_l_1()
                .border_color(rgb(hue().edge))
                .child(top)
                .children(frequency)
                .children(morse)
                .children(digital)
                .children(below);
            return row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(signal)
                .child(controls)
                .into_any_element();
        }
        column()
            .flex_1()
            .min_h_0()
            .child(top)
            .children(frequency)
            .child(signal)
            .children(morse)
            .children(digital)
            .children(below)
            .into_any_element()
    }

    /// Which radio it is, the saved frequencies, and recording.
    fn listen_top(&self, cx: &mut Context<Self>) -> Div {
        let (name, lamp) = match self.current().or(self.radios.first()) {
            Some(radio) => {
                let lamp = match radio.running && radio.problem().is_none() {
                    true => 0x5fbf63,
                    false => hue().transmit,
                };
                (self.radio_title(radio), lamp)
            }
            None => ("Add a radio".into(), hue().mark),
        };
        let several = self.receivers.len() > 1;
        let number = several.then(|| bold(format!("RX {}", self.selected() + 1)).flex_none());
        let recording = self.is_on(RECORDINGS[0]);
        let red = if recording {
            hue().transmit_text
        } else {
            hue().text
        };
        row()
            .flex_none()
            .relative()
            .h(px(52.0))
            .px(px(12.0))
            .child(Self::stays(cx))
            .gap(px(8.0))
            .child(self.me_chip(cx))
            .child(
                chip("radio and receivers", "", false)
                    .flex_initial()
                    .min_w_0()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_none()
                            .size(px(9.0))
                            .rounded(px(4.5))
                            .bg(rgb(lamp)),
                    )
                    .child(div().min_w_0().truncate().child(name))
                    .children(number)
                    .child(icon("down", 13.0, hue().text_dim))
                    .on_click(Self::act(cx, |s| match s.radios.is_empty() {
                        true => s.dialog = Some(Dialog::Radios),
                        false => s.open_sheet(Sheet::Radios),
                    })),
            )
            .child(div().flex_1())
            .child(
                chip_icon("saved", "star", false)
                    .on_click(Self::act(cx, |s| s.open_sheet(Sheet::Saved))),
            )
            .child(
                chip("record", "", false)
                    .gap(px(7.0))
                    .text_color(rgb(red))
                    .when(recording, |d| d.bg(rgb(hue().transmit_panel)))
                    .child(
                        div()
                            .size(px(9.0))
                            .rounded(px(if recording { 1.0 } else { 4.5 }))
                            .bg(rgb(hue().transmit)),
                    )
                    .child("REC")
                    .on_click(Self::act(cx, |s| {
                        if s.has_receiver() {
                            s.toggle(RECORDINGS[0])
                        }
                    })),
            )
    }

    /// The large frequency and the level.
    fn frequency_box(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let (rx, radio) = (self.receiver()?, self.current()?);
        let level = self.level(rx);
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let strength = match level {
            Some((db, _)) => format!("{db:.0} {unit}").replace('-', "\u{2212}"),
            None if radio.running => "Elsewhere".into(),
            None => "Stopped".into(),
        };
        // Nine digits of 24 and two gaps, or up to two digits more.
        let digits = match rx.received() {
            hz if hz >= 1e10 => 288.0,
            hz if hz >= 1e9 => 262.0,
            _ => 234.0,
        };
        let scale = ((width - 2.0 * SIDES - 8.0) / digits).clamp(0.8, 1.45);
        let (fraction, color) = (self.fraction(level), radio.color());
        // The other meters belong to their themes.
        let meter = match theme().meter {
            Meter::Bar => self.meter(fraction, rx.peak, color, 9.0),
            _ => self.signal_meter(fraction, rx.peak, color),
        };
        Some(
            column()
                .flex_none()
                .px(px(SIDES))
                .pb(px(8.0))
                .whitespace_nowrap()
                .child(self.digits(self.selected(), scale, cx))
                .children(self.band_sign(false))
                .child(
                    row()
                        .gap(px(10.0))
                        .child(div().flex_1().min_w_0().child(meter))
                        .child(
                            row()
                                .flex_none()
                                .justify_end()
                                .w(px(68.0))
                                .text_color(rgb(hue().text_soft))
                                .child(strength),
                        ),
                ),
        )
    }

    /// One row below the picture: what is changed while listening, talking, and writing the contact down. Everything
    /// else is one step away, so that the page stays calm.
    fn listen_row(&self, cx: &mut Context<Self>) -> Div {
        let side = |id: &'static str, picture: &'static str, name: &'static str, on: bool| {
            let color = if on { hue().selected_text } else { hue().text };
            chip(id, "", on)
                .flex_none()
                .flex_col()
                .w(px(68.0))
                .h(px(58.0))
                .gap(px(3.0))
                // The empty label of the button takes no place.
                .line_height(px(0.0))
                .child(icon(picture, 21.0, color))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.0))
                        .line_height(px(14.0))
                        .child(name),
                )
                .named(name)
        };
        let controls = self.phone.sheet == Some(Sheet::Controls);
        let speaking = self.is_speaking();
        let talk = self.has_module(Screen::Transmit).then(|| {
            chip("talk", self.speak_name(), false)
                .flex_1()
                .h(px(58.0))
                .gap(px(9.0))
                .text_size(px(17.0))
                .font_weight(MEDIUM)
                .bg(rgb(hue().transmit_panel))
                .text_color(rgb(hue().transmit_text))
                .when(speaking, |d| {
                    d.bg(rgb(hue().transmit)).text_color(rgb(0xffffff))
                })
                .pressed(speaking)
                .on_click(Self::act(cx, Self::toggle_speaking))
        });
        let log = self.has_module(Screen::Logbook).then(|| {
            side("log here", "log", "Log", false).on_click(Self::act(cx, |s| {
                if s.changing.is_some() {
                    s.clear_form();
                }
                s.open_page(Page::Edit);
                s.edit("Call");
            }))
        });
        row()
            .flex_none()
            .relative()
            .px(px(10.0))
            .py(px(8.0))
            .gap(px(8.0))
            .child(Self::stays(cx))
            .child(
                side("controls", "dsp", "Controls", controls)
                    .on_click(Self::act(cx, |s| s.open_sheet(Sheet::Controls))),
            )
            .map(|d| match talk {
                Some(talk) => d.child(talk),
                None => d.child(div().flex_1()),
            })
            .children(log)
    }

    /// The values, the volume and the steps, in the sheet of the controls.
    fn listen_buttons(&self, cx: &mut Context<Self>) -> Div {
        let rx = self.receiver();
        let (mode, filter, muted, volume) = rx.map_or(("", 0.0, false, 0.0), |r| {
            (r.mode.label(), r.width, r.muted, r.volume)
        });
        let values = [
            ("Mode", mode.into(), Sheet::Mode),
            ("Filter", format!("{filter} kHz"), Sheet::Filter),
            ("Squelch", self.squelch_words(), Sheet::Squelch),
            ("Gain", self.gain_words(), Sheet::Gain),
        ]
        .map(|(name, value, sheet)| {
            let on = self.phone.sheet == Some(sheet);
            let soft = if on {
                hue().selected_text
            } else {
                hue().text_dim
            };
            chip(name, "", on)
                .flex_1()
                .flex_col()
                .h(px(54.0))
                .px(px(2.0))
                .overflow_hidden()
                // The empty label of the button takes no place.
                .line_height(px(0.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.0))
                        .line_height(px(17.0))
                        .text_color(rgb(soft))
                        .child(name),
                )
                .child(
                    bold(value.replace('-', "\u{2212}"))
                        .flex_none()
                        .line_height(px(21.0)),
                )
                .on_click(Self::act(cx, move |s| s.open_sheet(sheet)))
        });
        let wide = |id: &'static str, label: SharedString, share: f32| {
            chip(id, label, false)
                .flex_1()
                .flex_grow(share)
                .h(px(46.0))
                .text_size(px(17.0))
        };
        let speaker = if muted { "mute" } else { "sound" };
        let color = if muted {
            hue().transmit_text
        } else {
            hue().text
        };
        column()
            .flex_none()
            .px(px(10.0))
            .pt(px(8.0))
            .pb(px(8.0))
            .gap(px(4.0))
            .relative()
            .child(Self::stays(cx))
            .child(row().gap(px(7.0)).children(values))
            .child(
                row()
                    .h(px(46.0))
                    .gap(px(6.0))
                    .child(
                        row()
                            .id("mute selected")
                            .flex_none()
                            .justify_center()
                            .size(px(HIGH))
                            .cursor_pointer()
                            .child(icon(speaker, 23.0, color))
                            .named("Mute")
                            .pressed(speaker == "mute")
                            .on_click(Self::act(cx, Self::toggle_mute)),
                    )
                    .child(self.slider(Slider::Volume, cx))
                    .child(
                        row()
                            .flex_none()
                            .justify_end()
                            .w(px(54.0))
                            .pr(px(6.0))
                            .child(match muted {
                                true => "Muted".to_string(),
                                false => format!("{volume:.0} %"),
                            }),
                    ),
            )
            .child(
                row()
                    .gap(px(7.0))
                    .child(
                        wide("step down", "\u{2212}".into(), 1.0)
                            .named("Step down")
                            .on_click(Self::act(cx, |s| s.nudge(-1.0))),
                    )
                    .child(
                        wide("step", format!("{} kHz", self.step / 1e3).into(), 1.6)
                            .on_click(Self::act(cx, |s| s.open_sheet(Sheet::Step))),
                    )
                    .child(
                        wide("step up", "+".into(), 1.0)
                            .named("Step up")
                            .on_click(Self::act(cx, |s| s.nudge(1.0))),
                    ),
            )
    }

    pub fn close_sheet(&mut self) {
        self.phone.sheet = None;
    }

    /// What was opened over the lower part of the page.
    pub(super) fn listen_sheet(
        &self,
        sheet: Sheet,
        insets: Edges<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, content): (&'static str, Vec<AnyElement>) = match sheet {
            Sheet::Controls => ("Controls", self.control_lines(cx)),
            Sheet::Radios => ("Radio and receivers", self.radio_lines(cx)),
            Sheet::Saved => ("Saved frequencies", self.saved_lines(cx)),
            Sheet::Mode => ("Mode and filter", self.mode_lines(cx)),
            Sheet::Filter => ("Filter and noise", self.filter_lines(cx)),
            Sheet::Squelch => ("Squelch", self.squelch_lines(cx)),
            Sheet::Gain => ("Gain", self.gain_lines(cx)),
            Sheet::Step => ("Step", self.step_lines(cx)),
            Sheet::View => ("Spectrum and waterfall", self.view_lines(cx)),
            Sheet::Rewind => ("Rewind", self.rewind_lines(cx)),
        };
        let edit = (sheet == Sheet::Saved).then(|| {
            flat("edit saved", "Edit").on_click(Self::act(cx, |s| s.open_page(Page::Memories)))
        });
        self.sheet(insets, title, edit, content, cx)
    }

    fn control_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.listen_buttons(cx).into_any_element(),
            entry("more for listening")
                .child(two_lines(
                    "More for listening",
                    "Memories, scan, rewind, recordings, antenna, set up",
                ))
                .child(more(""))
                .on_click(Self::act(cx, |s| s.open_page(Page::Tools)))
                .into_any_element(),
        ]
    }

    fn radio_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        for radio in &self.radios {
            let (device, running) = (radio.device, radio.running);
            let state = match radio.problem() {
                Some(problem) => problem.to_string(),
                None if running => radio.info(),
                None => "Stopped".into(),
            };
            let name = if running { "Stop" } else { "Start" };
            lines.push(
                entry(("sheet radio", device))
                    .child(square(radio.color(), 12.0).rounded(px(6.0)))
                    .child(two_lines(self.radio_title(radio), state))
                    .child(
                        chip(("run", device), name, false)
                            .on_click(Self::act(cx, move |s| s.set_running(device, !running))),
                    )
                    .on_click(Self::act(cx, move |s| {
                        if let Err(e) = s.select_radio(device) {
                            s.say(e);
                        }
                    }))
                    .into_any_element(),
            );
        }
        let several = self.receivers.len() > 1;
        for (i, rx) in self.receivers.iter().enumerate() {
            let selected = i == self.selected();
            let hz = mhz(rx.frequency + self.shown_offset(rx));
            let state = match (rx.muted, self.is_audible(rx)) {
                (true, _) => "Muted",
                (_, true) => "Listening",
                _ => "Silent",
            };
            let color = self.radio(rx.device).map_or(hue().mark, |r| r.color());
            let speaker = if rx.muted { "mute" } else { "sound" };
            let small = |id: &'static str, picture: &'static str| {
                row()
                    .id((id, i))
                    .flex_none()
                    .justify_center()
                    .size(px(HIGH))
                    .cursor_pointer()
                    .child(icon(picture, 20.0, hue().text_soft))
                    .named(crate::icons::picture_name(picture))
            };
            lines.push(
                entry(("sheet receiver", i))
                    .when(selected, |d| d.bg(rgb(hue().row_selected)).pressed(true))
                    .child(bold((i + 1).to_string()).w(px(12.0)).text_color(rgb(color)))
                    .child(two_lines(
                        format!("{hz} {}", rx.mode.label()),
                        match self.radio_title_of(rx) {
                            Some(radio) => format!(
                                "{}, {}",
                                crate::words::raw(crate::words::t(state)),
                                crate::words::raw(&radio)
                            ),
                            None => state.to_string(),
                        },
                    ))
                    .child(
                        small("mute receiver", speaker)
                            .pressed(speaker == "mute")
                            .on_click(Self::act(cx, move |s| {
                                if let Some(rx) = s.receivers.get_mut(i) {
                                    rx.set_muted(!rx.muted);
                                }
                                s.sync();
                            })),
                    )
                    .when(several, |d| {
                        d.child(small("close receiver", "close").on_click(Self::act(
                            cx,
                            move |s| {
                                if i < s.receivers.len() {
                                    s.close_receiver(i);
                                }
                            },
                        )))
                    })
                    .on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.select(i);
                        }
                    }))
                    .into_any_element(),
            );
        }
        lines.push(self.plus_line("Add receiver", cx, Self::new_receiver));
        lines.push(self.plus_line("Add or change a radio", cx, |s| {
            s.close_sheet();
            s.dialog = Some(Dialog::Radios);
        }));
        if several {
            lines.push(self.deed_line("Mute all others", "", cx, |s| {
                s.mute_all(|i, selected| i != selected)
            }));
        }
        lines.push(self.deed_line("Spectrum and waterfall", "", cx, |s| {
            s.open_sheet(Sheet::View)
        }));
        lines.push(
            entry("other radios")
                .child(two_lines(
                    "Other radios and set up",
                    "Transceiver, stations, handhelds, correction",
                ))
                .child(more(""))
                .on_click(Self::act(cx, |s| s.open_page(Page::OtherRadios)))
                .into_any_element(),
        );
        lines
    }

    /// A line that adds something.
    /// A frequency that can be chosen.
    fn frequency_line(
        &self,
        id: (&'static str, usize),
        name: impl Into<SharedString>,
        (hz, mode): (f64, Mode),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let here = self
            .receiver()
            .is_some_and(|r| (r.frequency - hz).abs() < 1.0);
        entry(id)
            .when(here, |d| d.bg(rgb(hue().row_selected)).pressed(true))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.0))
                    .child(name.into()),
            )
            .child(dim(mode.label()).flex_none())
            .child(row().flex_none().justify_end().w(px(86.0)).child(mhz(hz)))
            .on_click(Self::act(cx, move |s| {
                s.close_sheet();
                if s.has_receiver() {
                    s.jump_with(hz, mode)
                }
            }))
    }

    fn saved_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.phone.saved;
        let names = ["Memories", "Bands", "Before"];
        let chips: Vec<_> = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                chip(name, name, i == shown).on_click(Self::act(cx, move |s| s.phone.saved = i))
            })
            .collect();
        let mut lines = vec![
            strip("saved groups", chips).into_any_element(),
            self.deed_line("Shortwave stations", "", cx, Self::open_broadcasts),
        ];
        match shown {
            BANDS => {
                let all = crate::bands::shown(self).into_iter().enumerate();
                lines.extend(all.map(|(i, band)| {
                    let (places, now) = self.band_places(&band, false);
                    let (hz, mode) = &places[now];
                    let mode = crate::bands::mode_named(mode).unwrap_or(band.mode);
                    let name = band.name.clone();
                    self.frequency_line(("band", i), band.title(), (*hz, mode), cx)
                        .on_click(Self::act(cx, move |s| {
                            s.close_sheet();
                            let result = s.go_to_band(&name, false);
                            s.or_say(result);
                        }))
                        .into_any_element()
                }));
            }
            BEFORE => {
                let all = self.history.iter().enumerate();
                lines.extend(all.map(|(i, past)| {
                    let past = *past;
                    self.frequency_line(("before", i), "Listened before", (past.0, past.1), cx)
                        .on_click(Self::act(cx, move |s| {
                            s.close_sheet();
                            s.go_back_to(past)
                        }))
                        .into_any_element()
                }));
                if self.history.is_empty() {
                    lines
                        .push(remark("You have not changed the frequency yet.").into_any_element());
                }
            }
            _ => lines.push(
                div()
                    .px(px(SIDES))
                    .py(px(8.0))
                    .child(self.saved_list(cx))
                    .into_any_element(),
            ),
        }
        lines
    }

    fn width_words(&self) -> String {
        self.receiver()
            .map_or(String::new(), |r| format!("{} kHz", r.width))
    }

    fn mode_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mode = self.receiver().map(|r| r.mode);
        let modes = [
            Mode::Nfm,
            Mode::Wfm,
            Mode::Am,
            Mode::Usb,
            Mode::Lsb,
            Mode::Cw,
        ];
        let modes = modes.map(|m| {
            chip(m.label(), m.label(), mode == Some(m))
                .on_click(Self::act(cx, move |s| s.set_mode(m)))
        });
        vec![
            chip_grid(modes.into(), 3),
            self.switch_line(crate::digital::SWITCH, crate::digital::SWITCH, cx),
            self.sheet_slider("Filter", Slider::Width, self.width_words(), cx),
            self.noise_line("Noise reduction", "Reduction", Slider::Reduction, cx),
        ]
    }

    /// Something against noise: its switch, and below it how much of it.
    fn noise_line(
        &self,
        label: &'static str,
        key: &'static str,
        slider: Slider,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = match slider {
            Slider::Reduction => format!("{:.0} dB", self.value(slider) * 0.3),
            Slider::Notch => match self.notch_frequency() {
                0.0 => "Auto".into(),
                hz => format!("{hz:.0} Hz"),
            },
            _ => format!("{:.0}", self.value(slider)),
        };
        let on = self.is_on(key);
        column()
            .flex_none()
            .child(self.switch_line(label, key, cx))
            .when(on, |d| {
                d.child(self.sheet_slider("Amount", slider, value, cx))
            })
            .into_any_element()
    }

    fn filter_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((rx, radio)) = self.receiver().zip(self.current()) else {
            return Vec::new();
        };
        let padded = |content: Div| {
            div()
                .flex_none()
                .px(px(SIDES))
                .child(content)
                .into_any_element()
        };
        vec![
            padded(self.filter(rx, radio)),
            self.sheet_slider("Width", Slider::Width, self.width_words(), cx),
            self.noise_line("Noise reduction", "Reduction", Slider::Reduction, cx),
            self.noise_line("Noise blanker", "Blanker", Slider::Blanker, cx),
            self.noise_line("Notch", "Notch", Slider::Notch, cx),
            padded(
                self.audio_spectrum(rx, radio, self.level(rx), cx)
                    .pt(px(12.0)),
            ),
        ]
    }

    fn squelch_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.sheet_slider("Squelch", Slider::Squelch, self.squelch_words(), cx),
            remark("Silent below this level. All the way to the left it is off.")
                .into_any_element(),
        ]
    }

    fn gain_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.sheet_slider("RF gain", Slider::Gain, self.gain_words(), cx),
            self.option_line("AGC", "AGC", cx),
            self.option_line("Bandwidth of the radio", "Bandwidth", cx),
        ]
    }

    fn step_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let steps = STEPS.map(|step| {
            let name = format!("{} kHz", step / 1e3);
            chip(name.clone(), name, self.step == step).on_click(Self::act(cx, move |s| {
                s.step = step;
                s.unsaved = true;
            }))
        });
        vec![
            chip_grid(steps.into(), 3),
            self.switch_line("Lock the frequency", "Frequency lock", cx),
            self.switch_line("Keep the frequency in the middle", "Center lock", cx),
        ]
    }

    /// The same for FT8, whose waterfall always shows the whole channel.
    fn view_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let is_ft8 = self.screen == Screen::Ft8;
        let mut lines = match is_ft8 {
            true => vec![
                self.sheet_slider("Floor", Slider::Floor, self.slider_words(Slider::Floor), cx),
                self.sheet_slider(
                    "Contrast",
                    Slider::Contrast,
                    self.slider_words(Slider::Contrast),
                    cx,
                ),
                self.option_line("Colors", "Colors", cx),
                self.option_line("Signal display", "Signal display", cx),
                self.switch_line("Peak hold", "Peak hold", cx),
            ],
            false => self.spectrum_lines(cx),
        };
        if is_ft8 {
            lines.extend(self.setting_lines(crate::clock_check::comparing(), cx));
        }
        lines.extend(self.setting_lines(crate::waterfall::items(!is_ft8), cx));
        lines.push(self.deed_line("Make your own colors", "", cx, |s| {
            s.close_sheet();
            s.open_settings(crate::waterfall::PAGE)
        }));
        lines
    }

    fn spectrum_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(radio) = self.current() else {
            return vec![remark("Connect a radio first.").into_any_element()];
        };
        let device = radio.device;
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let (floor, contrast) = radio
            .scope
            .borrow()
            .colors(self.value(Slider::Floor), self.value(Slider::Contrast));
        let zoom = entry("zoom")
            .cursor_default()
            .child(div().flex_1().child("Shown"))
            .child(
                chip("wider", "\u{2212}", false)
                    .on_click(Self::act(cx, move |s| s.zoom(device, 1))),
            )
            .child(row().justify_center().w(px(82.0)).child(khz(radio.span)))
            .child(
                chip("narrower", "+", false).on_click(Self::act(cx, move |s| s.zoom(device, -1))),
            );
        let floor = format!("{floor:.0} {unit}").replace('-', "\u{2212}");
        vec![
            zoom.into_any_element(),
            self.sheet_slider("Floor", Slider::Floor, floor, cx),
            self.sheet_slider(
                "Contrast",
                Slider::Contrast,
                format!("{contrast:.0} dB"),
                cx,
            ),
            self.option_line("Colors", "Colors", cx),
            self.option_line("Theme", "Theme", cx),
            self.switch_line("Peak hold", "Peak hold", cx),
            self.switch_line("Band plan", "Band plan", cx),
            self.switch_line("Signal names", "Signal names", cx),
            self.switch_line(ON_SCOPE, ON_SCOPE, cx),
            self.switch_line("Shortwave stations", crate::broadcast::ON_SCOPE, cx),
            self.switch_line("Level scale", "Level scale", cx),
            self.switch_line("Overview of the band", "Navigator", cx),
            self.switch_line("Persistence", "Persistence", cx),
            self.switch_line("3D view", "3D view", cx),
            self.option_line("Signal display", "Signal display", cx),
            self.option_line("Level range", "Level range", cx),
            self.option_line("Smoothing", "Smoothing", cx),
            self.option_line("Resolution", "Resolution", cx),
            self.option_line("Window", "Window", cx),
            self.deed_line("Measure a signal", "", cx, |s| {
                s.close_sheet();
                if s.has_receiver() {
                    s.toggle_measuring()
                }
            }),
            self.deed_line("What is this signal?", "", cx, |s| {
                s.close_sheet();
                if s.has_receiver() {
                    s.identify()
                }
            }),
        ]
    }

    fn rewind_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ago = self.current().and_then(Radio::seconds_ago);
        let words = match ago {
            Some(seconds) => format!("You hear what was {seconds:.0} s ago."),
            None => "You hear what is received now.".into(),
        };
        let buttons = vec![
            chip("rewind", "Back 10 s", false).on_click(Self::act(cx, Self::jump_back)),
            chip("ahead", "Ahead 10 s", false).on_click(Self::act(cx, Self::jump_ahead)),
            chip("live", "Live", ago.is_none()).on_click(Self::act(cx, Self::go_live)),
        ];
        vec![
            remark(words).into_any_element(),
            chip_grid(buttons, 3),
            self.option_line("How much is kept", crate::rewind::KEEP, cx),
            remark("The last minutes stay in memory, so you can go back to a call you missed.")
                .into_any_element(),
        ]
    }
}
