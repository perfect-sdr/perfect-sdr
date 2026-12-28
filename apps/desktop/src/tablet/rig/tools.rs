// SPDX-License-Identifier: MPL-2.0

//! The page Tools: what one does with a radio now and then. What the tools do is in `transceiver/tools.rs`.

use gpui::{ClickEvent, Context, fill, size};

use super::*;
use crate::outgoing::STOP;
use crate::screen::mhz;
use crate::station::clock_at;
use crate::transceiver::send::ALLOWED;
use crate::transceiver::tools::{
    devices, dstar, files, help, if_output, scan, sweep, tune, voice, web,
};
use crate::words::prelude::*;

/// Columns of the picture of a sweep that can be told apart, and lines of its waterfall.
const COLUMNS: usize = 240;
const LINES: usize = 30;
/// The picture of the levels goes from this level to so many dB more.
const LOWEST: f32 = -54.0;
const RANGE: f32 = 94.0;
/// Lines of a file above and below the chosen one.
const AROUND: usize = 8;
/// Entries of a list that are shown.
const SHOWN: usize = 25;

/// The highest level of the steps that share a column.
fn columns_of(line: &[Option<f32>]) -> Vec<Option<f32>> {
    let count = line.len().min(COLUMNS);
    let highest = |i: usize| {
        let part = &line[i * line.len() / count..((i + 1) * line.len() / count)];
        part.iter().flatten().copied().reduce(f32::max)
    };
    (0..count).map(highest).collect()
}

/// A place between two colors.
fn between(low: u32, high: u32, part: f32) -> u32 {
    let one = |shift: u32| {
        let (a, b) = ((low >> shift & 255) as f32, (high >> shift & 255) as f32);
        ((a + (b - a) * part) as u32) << shift
    };
    one(16) | one(8) | one(0)
}

impl Station {
    pub(super) fn rig_tools(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Those that belong together stay together. The numbers are about how high they are.
        let cards = [
            (330.0, self.tune_card(cx)),
            (150.0, self.range_card(cx)),
            (350.0, self.sweep_card(cx)),
            (850.0, self.voice_card(cx)),
            (260.0, self.search_card(cx)),
            (420.0, self.dstar_card(cx)),
            (500.0, self.devices_card(cx)),
            (260.0, self.if_card(cx)),
            (260.0, self.files_card(cx)),
            (120.0, self.web_card(cx)),
        ];
        let cards = cards.map(|(height, c)| (tight(height), c.flex_none().into_any_element()));
        let count = if self.rig_width() >= wide(700.0) {
            2
        } else {
            1
        };
        vec![super::radio::flow(cards.into(), count).into_any_element()]
    }

    /// A card with its name and what it is doing.
    fn tool_card(&self, name: &'static str, words: String, cx: &mut Context<Self>) -> Div {
        card().child(
            row()
                .gap(px(tight(8.0)))
                .child(headline(name))
                .children(self.info(name, cx))
                .child(dim(words).flex_1().min_w_0().text_right().truncate()),
        )
    }

    fn tool_deed(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        lit: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self) -> Result<(), String> + 'static,
    ) -> Stateful<Div> {
        chip(id, label, lit).on_click(Self::act(cx, move |s| {
            let done = run(s);
            s.or_say(done);
        }))
    }

    fn tune_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.tunes_up();
        let status = &self.transceiver.status;
        let meters = on.then(|| {
            let value = |name: &str| status.values.get(name).copied();
            let power = value("power_out");
            let swr = value("swr");
            let part = power.map_or(0.0, |p| p as f32 / 100.0);
            let bad = swr.map_or(0.0, |s| ((s - 1.0) / 4.0) as f32);
            let line = |name: &'static str, part: f32, text: String| {
                row()
                    .gap(px(tight(10.0)))
                    .child(div().flex_none().w(px(wide(80.0))).child(name))
                    .child(
                        div()
                            .flex_1()
                            .child(self.meter(part, part, hue().text_soft, 9.0)),
                    )
                    .child(div().flex_none().w(px(wide(60.0))).text_right().child(text))
            };
            let number = |v: Option<f64>, digits: usize| match v {
                Some(v) => format!("{v:.digits$}"),
                None => "\u{2013}".into(),
            };
            let percent = format!("{} %", number(power, 0));
            column()
                .gap(px(tight(6.0)))
                .child(line("Power out", part, percent))
                .child(line("SWR", bad, number(swr, 1)))
        });
        self.tool_card(help::TUNE, self.tuning_words(), cx)
            .child(self.switch_row("Allow transmitting", ALLOWED, cx))
            .child(self.option_row("Power", tune::POWER, cx))
            .child(self.option_row("Longest time", tune::TIME, cx))
            .child(self.option_row("Mode", tune::MODE, cx))
            .child(self.switch_row(tune::WITH_DEVICE, tune::WITH_DEVICE, cx))
            .children(meters)
            .child(
                chip("tune up", if on { "Stop" } else { "Tune" }, on)
                    .h(px(tight(46.0)))
                    .on_click(Self::act(cx, Self::toggle_tuning_up)),
            )
    }

    fn range_card(&self, cx: &mut Context<Self>) -> Div {
        let own = self.option(sweep::RANGE) == sweep::OWN;
        let card = self
            .tool_card(help::RANGE, "For the sweep and the search".into(), cx)
            .child(self.option_row("Band", sweep::RANGE, cx));
        let card = match own {
            true => card.child(columns(
                2,
                [
                    self.named_field("From, MHz", sweep::FROM, "", cx),
                    self.named_field("To, MHz", sweep::TO, "", cx),
                ],
            )),
            false => card,
        };
        card.child(self.option_row("Step", sweep::STEP, cx))
    }

    fn sweep_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.is_sweeping();
        let picture = &self.tools.sweep;
        let marks = picture.marks.iter().map(|hz| {
            let hz = *hz;
            let id = SharedString::from(format!("sweep mark {hz}"));
            chip(id, format!("{} MHz", mhz(hz)), false)
                .on_click(Self::act(cx, move |s| s.tune_from_sweep(hz)))
        });
        let marks: Vec<_> = marks.collect();
        let has_marks = !marks.is_empty();
        self.tool_card(help::SWEEP, self.sweep_words(), cx)
            .child(self.option_row("Time per step", sweep::DWELL, cx))
            .child(self.option_row("How often", sweep::PASSES, cx))
            .child(self.sweep_picture(cx))
            .child(wrap([
                chip("sweep", if on { "Stop" } else { "Sweep" }, on)
                    .on_click(Self::act(cx, Self::toggle_sweep)),
                self.tool_deed("mark strongest", "Mark the strongest", false, cx, |s| {
                    s.mark_strongest()
                }),
                chip("clear marks", "Clear marks", false)
                    .on_click(Self::act(cx, |s| s.tools.sweep.marks.clear())),
            ]))
            .when(has_marks, |d| d.child(above("Marks")).child(wrap(marks)))
    }

    /// The levels of the newest pass and, below, a line for each pass.
    fn sweep_picture(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let picture = &self.tools.sweep;
        let lines: Vec<Vec<Option<f32>>> = picture
            .lines
            .iter()
            .take(LINES)
            .map(|l| columns_of(l))
            .collect();
        let place = picture.bounds.clone();
        let count = picture.places.len().max(1);
        let index = |hz: f64| {
            let near = |p: &&f64| (**p - hz).abs();
            let all = picture.places.iter();
            let found = all.clone().min_by(|a, b| near(a).total_cmp(&near(b)))?;
            let at = all.clone().position(|p| p == found)?;
            Some((at as f32 + 0.5) / count as f32)
        };
        let marks: Vec<f32> = picture.marks.iter().filter_map(|m| index(*m)).collect();
        let (well, curve, low, high) =
            (hue().well, hue().text_strong, hue().well, hue().text_strong);
        let grid = hue().line;
        let ends = picture.places.first().zip(picture.places.last());
        let ends = ends.map(|(a, b)| {
            row()
                .justify_between()
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
                .child(format!("{} MHz", mhz(*a)))
                .child(format!("{} MHz", mhz(*b)))
        });
        let drawn = canvas(
            move |bounds, _, _| place.set(Some(bounds)),
            move |bounds: Bounds<Pixels>, (), window, _| {
                window.paint_quad(fill(bounds, rgb(well)));
                let half = bounds.size.height / 2.0;
                let mut rect = |x: f32, y: Pixels, w: f32, h: Pixels, color: u32| {
                    let corner = point(bounds.left() + bounds.size.width * x, bounds.top() + y);
                    let size = size(bounds.size.width * w + px(0.5), h);
                    window.paint_quad(fill(Bounds::new(corner, size), rgb(color)));
                };
                let part = |level: f32| ((level - LOWEST) / RANGE).clamp(0.0, 1.0);
                // S9.
                rect(0.0, half * (1.0 - part(0.0)), 1.0, px(1.0), grid);
                for (i, level) in lines.first().into_iter().flatten().enumerate() {
                    let width = 1.0 / lines[0].len() as f32;
                    if let Some(level) = level {
                        let height = (half * part(*level)).max(px(2.0));
                        rect(i as f32 * width, half - height, width, height, curve);
                    }
                }
                let height = half / LINES as f32;
                for (row, line) in lines.iter().enumerate() {
                    let width = 1.0 / line.len() as f32;
                    let mut from = 0;
                    let color = |l: &Option<f32>| {
                        l.map(|l| between(low, high, (part(l) * 32.0).round() / 32.0))
                    };
                    // Neighbors of one color are one piece.
                    while from < line.len() {
                        let same = color(&line[from]);
                        let more = line[from..].iter().take_while(|l| color(l) == same);
                        let to = from + more.count();
                        if let Some(color) = same {
                            let y = half + height * row as f32;
                            let wide = (to - from) as f32 * width;
                            rect(from as f32 * width, y, wide, height + px(0.5), color);
                        }
                        from = to;
                    }
                }
                for mark in &marks {
                    rect(*mark, px(0.0), 0.002, bounds.size.height, hue().mark);
                }
            },
        );
        let click = cx.listener(|s, event: &ClickEvent, _, cx| {
            cx.stop_propagation();
            if let Some(hz) = s.tools.sweep.frequency_at(event.position()) {
                s.tune_from_sweep(hz);
            }
            cx.notify();
        });
        column()
            .id("sweep picture")
            .named("Picture of the sweep")
            .cursor_pointer()
            .gap(px(tight(4.0)))
            .child(
                div()
                    .h(px(tight(190.0)))
                    .rounded(px(tight(8.0)))
                    .overflow_hidden()
                    .child(drawn.size_full()),
            )
            .children(ends)
            .on_click(click)
    }

    fn search_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.is_searching();
        let found: Vec<_> = self
            .tools
            .scan
            .found
            .iter()
            .take(SHOWN)
            .map(|f| {
                let hz = f.hz;
                let out = self.is_left_out(hz);
                let name = match f.name.is_empty() {
                    true => format!("{} MHz", mhz(hz)),
                    false => format!("{} MHz, {}", mhz(hz), raw(&f.name)),
                };
                let about = format!(
                    "{}, {} times, {} UTC",
                    crate::transceiver::strength(f.highest),
                    f.times,
                    &clock_at(f.last)[..5]
                );
                let skip = SharedString::from(format!("leave out {hz}"));
                line()
                    .id(SharedString::from(format!("found {hz}")))
                    .cursor_pointer()
                    .child(two_lines(name, about))
                    .child(
                        chip(skip, "Skip", out)
                            .on_click(Self::act(cx, move |s| s.leave_out_of_search(hz, !out))),
                    )
                    .on_click(Self::act(cx, move |s| s.go_to_found(hz)))
            })
            .collect();
        let radio = &self.transceiver.status.portrait.controls;
        let radio = radio.iter().find(|c| c.name == scan::OWN && c.settable);
        let own = radio.map(|control| {
            let now = self.transceiver.status.values.get(scan::OWN);
            let now = now.copied().unwrap_or(0.0);
            let all: Vec<(String, f64)> = match &control.kind {
                perfect_sdr_rig::Kind::Choice(all) => {
                    all.iter().cloned().zip((0..).map(f64::from)).collect()
                }
                perfect_sdr_rig::Kind::Switch => vec![("Off".into(), 0.0), ("On".into(), 1.0)],
                _ => vec![("Start".into(), 1.0)],
            };
            let is_state = all.len() > 1;
            wrap(all.into_iter().map(|(label, value)| {
                let id = SharedString::from(format!("own search {label}"));
                self.tool_deed(id, label, is_state && now == value, cx, move |s| {
                    s.stop_roaming(false);
                    s.set_transceiver_control(scan::OWN, value)
                })
            }))
        });
        let listens = self.is_listening();
        self.tool_card(help::SCAN, self.search_words(), cx)
            .child(self.option_segments(scan::WHERE, cx))
            .child(self.option_row("Stop at", scan::THRESHOLD, cx))
            .child(self.option_row("Go on", scan::GO_ON, cx))
            .child(self.named_field("Leave out, MHz", scan::SKIPPED, "None", cx))
            .child(wrap([
                chip("search", if on { "Stop" } else { "Search" }, on)
                    .on_click(Self::act(cx, Self::toggle_search)),
                chip("search on", "Next", listens).on_click(Self::act(cx, Self::search_on)),
                chip("leave out here", "Leave out this one", false)
                    .on_click(Self::act(cx, Self::leave_out_here)),
                chip("clear found", "Clear list", false)
                    .on_click(Self::act(cx, |s| s.tools.scan.found.clear())),
            ]))
            .children(own.map(|own| {
                column()
                    .gap(px(tight(6.0)))
                    .child(above("The search of the radio itself"))
                    .child(own)
            }))
            .children(found)
    }

    fn voice_card(&self, cx: &mut Context<Self>) -> Div {
        let names = self.voice_names();
        let recorded = self.recorded_voice();
        let sent = self.played_voice();
        let rows = names.iter().zip(1..).map(|(name, n)| {
            let length = self.voice_length(n);
            let label = match name.is_empty() {
                true => format!("Message {n}"),
                false => format!("{n}  {}", raw(name)),
            };
            let about = length.map_or("Empty".into(), |s| format!("{s:.1} s"));
            let id = |what: &str| SharedString::from(format!("voice {what} {n}"));
            let mut keys = Vec::new();
            if length.is_some() {
                let on = sent == Some(n);
                let word = if on { "Stop" } else { "Send" };
                keys.push(self.tool_deed(id("send"), word, on, cx, move |s| {
                    match s.played_voice() == Some(n) {
                        true => s.stop_voice(),
                        false => s.play_voice(n)?,
                    }
                    Ok(())
                }));
                keys.push(
                    chip(id("name"), "Name", false)
                        .on_click(Self::act(cx, move |s| s.rename_voice(n))),
                );
                keys.push(self.tool_deed(id("delete"), "Delete", false, cx, move |s| {
                    s.delete_voice(n)
                }));
            }
            let on = recorded == Some(n);
            let word = if on { "Stop" } else { "Record" };
            keys.push(self.tool_deed(id("record"), word, on, cx, move |s| s.record_voice(n)));
            keys.push(
                chip(id("file"), "File", false).on_click(Self::act(cx, move |s| s.choose_voice(n))),
            );
            // Beside the name if there is room for all of them.
            match self.rig_width() >= wide(700.0) {
                true => line().child(two_lines(label, about)).children(keys),
                false => column()
                    .flex_none()
                    .gap(px(tight(5.0)))
                    .pb(px(tight(7.0)))
                    .border_b_1()
                    .border_color(rgb(hue().line))
                    .child(two_lines(label, about).flex_none())
                    .child(wrap(keys)),
            }
        });
        let rows: Vec<_> = rows.collect();
        let radio: Vec<_> = self
            .radio_voices()
            .into_iter()
            .map(|(label, value)| {
                let id = SharedString::from(format!("radio voice {label}"));
                self.tool_deed(id, label, false, cx, move |s| s.play_in_radio(value))
            })
            .collect();
        let has_radio = !radio.is_empty();
        self.tool_card(help::VOICE, self.voice_message_words(), cx)
            .child(self.option_row("Send again after", voice::REPEAT, cx))
            .child(self.option_row("Stop sending again at", voice::ENDS, cx))
            .child(self.named_field("Name", voice::NAME, "For the key Name below", cx))
            .child(wrap([
                chip("stop voice", STOP, sent.is_some()).on_click(Self::act(cx, Self::stop_voice))
            ]))
            .when(has_radio, |d| {
                d.child(above("Messages in the radio")).child(wrap(radio))
            })
            .children(rows)
    }

    fn dstar_card(&self, cx: &mut Context<Self>) -> Div {
        let field = |name: &'static str, i: usize, empty: &'static str, cx: &mut Context<Self>| {
            self.named_field(name, dstar::FIELDS[i], empty, cx)
        };
        let fields = [
            field("Own callsign", 0, "Q1ABC/IC97", cx),
            field("To station", 1, "CQCQCQ", cx),
            field("First repeater", 2, "", cx),
            field("Second repeater", 3, "", cx),
        ];
        let heard = self.tools.dstar.heard.iter().take(SHOWN).cloned();
        let heard: Vec<_> = heard
            .map(|h| {
                let mut about = format!("{} UTC, to {}", &clock_at(h.time)[..5], raw(&h.to));
                for part in h
                    .repeaters
                    .iter()
                    .chain([&h.message])
                    .filter(|p| !p.is_empty())
                {
                    about += &format!(", {}", raw(part));
                }
                let name = match h.note.is_empty() {
                    true => raw(&h.call),
                    false => raw(format!("{} / {}", h.call, h.note)),
                };
                let id = |what: &str| SharedString::from(format!("{what} {}", h.call));
                let call = h.call.clone();
                line()
                    .child(two_lines(name, about))
                    .child(
                        chip(id("log"), "Log", false)
                            .on_click(Self::act(cx, move |s| s.log_dstar(&call))),
                    )
                    .child(self.tool_deed(id("answer"), "Answer", false, cx, move |s| {
                        s.answer_heard(&h)
                    }))
            })
            .collect();
        let has_heard = !heard.is_empty();
        let repeaters: Vec<_> = self
            .repeaters()
            .into_iter()
            .map(|r| {
                let mut about = raw(format!("{} {}", r.first, r.second)).to_string();
                if r.hz > 0.0 {
                    about += &format!(", {} MHz", mhz(r.hz));
                }
                let id = |what: &str| SharedString::from(format!("{what} repeater {}", r.name));
                let (one, other) = (r.name.clone(), r.name.clone());
                line()
                    .child(two_lines(raw(&r.name), about))
                    .child(
                        self.tool_deed(id("use"), "Use", false, cx, move |s| s.use_repeater(&one)),
                    )
                    .child(self.tool_deed(id("delete"), "Delete", false, cx, move |s| {
                        s.delete_repeater(&other)
                    }))
            })
            .collect();
        let has_repeaters = !repeaters.is_empty();
        self.tool_card(help::DSTAR, self.dstar_words(), cx)
            .child(columns(2, fields))
            .child(field("Message", 4, "", cx))
            .child(wrap([
                self.tool_deed("read dstar", "Read", false, cx, |s| s.read_dstar()),
                self.tool_deed("write dstar", "Set the radio", false, cx, |s| {
                    s.write_dstar()
                }),
            ]))
            .child(self.switch_row(dstar::LISTEN, dstar::LISTEN, cx))
            .when(has_heard, |d| d.child(above("Heard")).children(heard))
            .child(self.named_field("Keep these repeaters as", dstar::REPEATER, "", cx))
            .child(wrap([self.tool_deed(
                "save repeater",
                "Keep",
                false,
                cx,
                |s| s.save_repeater(),
            )]))
            .when(has_repeaters, |d| {
                d.child(above("Repeaters")).children(repeaters)
            })
    }

    fn devices_card(&self, cx: &mut Context<Self>) -> Div {
        let chooses = self.is_on(devices::CHOOSES);
        let mut card = self
            .tool_card(help::DEVICES, String::new(), cx)
            .child(self.switch_row(devices::SWITCH, devices::SWITCH, cx))
            .child(self.switch_row(devices::TELLS, devices::TELLS, cx))
            .child(self.switch_row(devices::CHOOSES, devices::CHOOSES, cx))
            .when(chooses, |d| {
                let empty = "80 m 1, 40 m 1, 20 m 2";
                d.child(self.named_field("Antennas by band", devices::ANTENNAS, empty, cx))
            });
        for (i, slot) in devices::SLOTS.iter().enumerate() {
            card = card
                .child(above(slot.name))
                .child(self.option_row("Model", slot.model, cx));
            if self.option(slot.model) == devices::NONE {
                continue;
            }
            card = card
                .child(self.named_field("Port or address", slot.address, "/dev/ttyUSB0", cx))
                .child(dim(self.device_words(i)));
            let Some((device, state)) = self.device_beside(i) else {
                continue;
            };
            let readings: Vec<_> = state
                .readings
                .iter()
                .map(|r| {
                    row()
                        .gap(px(tight(6.0)))
                        .child(dim(r.label.clone()))
                        .child(bold(r.text.clone()))
                })
                .collect();
            let mut keys = Vec::new();
            for action in device.actions.iter().filter(|a| !a.is_told()) {
                let id =
                    |code: &str| SharedString::from(format!("device {i} {} {code}", action.name));
                if action.choices.is_empty() {
                    let name = action.name.clone();
                    keys.push(
                        self.tool_deed(id(""), action.label.clone(), false, cx, move |s| {
                            s.act_beside(i, &name, None)
                        }),
                    );
                }
                for (code, word) in &action.choices {
                    let now = state.readings.iter().find(|r| r.name == action.name);
                    let on = now.is_some_and(|r| r.code == *code);
                    let (name, choice) = (action.name.clone(), code.clone());
                    keys.push(self.tool_deed(id(code), word.clone(), on, cx, move |s| {
                        s.act_beside(i, &name, Some(&choice))
                    }));
                }
            }
            card = card
                .child(row().flex_wrap().gap(px(tight(14.0))).children(readings))
                .child(wrap(keys));
        }
        card
    }

    fn if_card(&self, cx: &mut Context<Self>) -> Div {
        self.tool_card(help::IF, self.if_words(), cx)
            .child(self.switch_row(if_output::SWITCH, if_output::SWITCH, cx))
            .child(self.switch_row(if_output::TURNED, if_output::TURNED, cx))
            .child(columns(
                2,
                [
                    self.named_field("IF, MHz", if_output::MIDDLE, "73.095", cx),
                    self.named_field("Offsets, Hz", if_output::OFFSETS, "LSB 1500, USB -1500", cx),
                ],
            ))
    }

    fn files_card(&self, cx: &mut Context<Self>) -> Div {
        let own = self.own_radio_files().into_iter().map(|name| {
            let id = SharedString::from(format!("radio file {name}"));
            let label = raw(&name);
            self.tool_deed(id, label, false, cx, move |s| s.open_radio_file(&name))
        });
        let own: Vec<_> = own.collect();
        let has_own = !own.is_empty();
        let card = self
            .tool_card(help::FILES, self.radio_file_words(), cx)
            .when(has_own, |d| d.child(above("Your files")).child(wrap(own)))
            .child(self.named_field("Name of the file", files::NAME, "my-radio", cx))
            .child(wrap([
                self.tool_deed("open file", "Open", false, cx, |s| {
                    let name = s.text(files::NAME).to_string();
                    s.open_radio_file(&name)
                }),
                self.tool_deed("open model", "The chosen model", false, cx, |s| {
                    s.open_model_file()
                }),
            ]));
        let editor = &self.tools.files;
        if editor.read.is_none() {
            return card;
        }
        let from = editor.chosen.saturating_sub(AROUND);
        let wrong = match &editor.read {
            Some(Err(problem)) => problem.line,
            _ => None,
        };
        let lines = editor
            .lines
            .iter()
            .enumerate()
            .skip(from)
            .take(2 * AROUND + 1);
        let lines: Vec<_> = lines
            .map(|(i, text)| {
                let color = match wrong == Some(i + 1) {
                    true => hue().transmit,
                    false => hue().text,
                };
                row()
                    .id(("radio line", i))
                    .flex_none()
                    .min_h(px(tight(26.0)))
                    .gap(px(tight(10.0)))
                    .px(px(tight(6.0)))
                    .cursor_pointer()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(normal() - 1.0))
                    .named(format!("Line {}", i + 1))
                    .when(i == editor.chosen, |d| d.bg(rgb(hue().row_selected)))
                    .child(dim(format!("{}", i + 1)).flex_none().w(px(wide(30.0))))
                    .child(div().text_color(rgb(color)).child(raw(text)))
                    .on_click(Self::act(cx, move |s| {
                        s.choose_radio_line(i);
                        s.edit(files::LINE);
                    }))
            })
            .collect();
        let step = |id: &'static str, label: &'static str, by: isize, cx: &mut Context<Self>| {
            chip(id, label, false).on_click(Self::act(cx, move |s| {
                let place = s.tools.files.chosen.saturating_add_signed(by);
                s.choose_radio_line(place);
            }))
        };
        let questions: Vec<_> = self
            .radio_questions()
            .into_iter()
            .map(|(name, label)| {
                let id = SharedString::from(format!("try {name}"));
                self.tool_deed(id, label, false, cx, move |s| s.try_radio_item(&name))
            })
            .collect();
        let has_questions = !questions.is_empty();
        let trial = self
            .file_trial_words()
            .map(|(asked, answer)| column().child(dim(raw(asked))).child(div().child(answer)));
        let place = format!("Line {} of {}", editor.chosen + 1, editor.lines.len());
        card.child(above(place))
            .child(self.named_field("Line", files::LINE, "", cx))
            .child(
                column()
                    .rounded(px(tight(8.0)))
                    .bg(rgb(hue().well))
                    .py(px(tight(4.0)))
                    .children(lines),
            )
            .child(wrap([
                step("lines up", "Up", -(AROUND as isize) * 2, cx),
                step("lines down", "Down", AROUND as isize * 2, cx),
                chip("new line", "New line", false).on_click(Self::act(cx, Self::add_radio_line)),
                chip("delete line", "Delete line", false)
                    .on_click(Self::act(cx, Self::delete_radio_line)),
                chip("to mistake", "To the mistake", wrong.is_some())
                    .on_click(Self::act(cx, Self::go_to_problem)),
                chip("copy file", "Copy all", false).on_click(Self::act(cx, |s| {
                    s.copy = Some(s.radio_text());
                })),
                self.tool_deed("save file", "Save", editor.is_changed, cx, |s| {
                    s.save_radio_file()
                }),
                self.tool_deed("delete file", "Delete my file", false, cx, |s| {
                    s.delete_radio_file()
                }),
            ]))
            .when(has_questions, |d| {
                d.child(above("Ask the connected radio"))
                    .child(wrap(questions))
            })
            .children(trial)
    }

    fn web_card(&self, cx: &mut Context<Self>) -> Div {
        self.tool_card(help::WEB, self.web_words(), cx)
            .child(self.switch_row(web::BY_ITSELF, web::BY_ITSELF, cx))
            .child(wrap([self.tool_deed(
                "look for files",
                "Look now",
                false,
                cx,
                |s| s.look_for_radio_files(),
            )]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_steps_share_a_column() {
        assert_eq!(columns_of(&[Some(1.0), None]), [Some(1.0), None]);
        let mut line = vec![None; COLUMNS * 4];
        line[5] = Some(3.0);
        line[6] = Some(4.0);
        let columns = columns_of(&line);
        assert_eq!((columns.len(), columns[1]), (COLUMNS, Some(4.0)));
        assert!(columns_of(&[]).is_empty());
        assert_eq!(between(0x000000, 0xff8000, 1.0), 0xff8000);
        assert_eq!(between(0x102030, 0xff8000, 0.0), 0x102030);
    }
}
