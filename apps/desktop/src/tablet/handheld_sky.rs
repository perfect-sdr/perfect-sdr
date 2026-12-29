// SPDX-License-Identifier: MPL-2.0

//! Satellites with a handheld radio: the next passes, the chosen one with its channels, and the guide for outside, which
//! phones show too. What is calculated is in [`crate::handheld`].

use gpui::{Context, Div, Stateful, TextAlign, div, px, relative, rgb};

use super::*;
use crate::draw::drawing;
use crate::handheld::{
    FIRST, FITS, Owned, SATELLITE, Stage, Turn, VOICE, WIDTH, countdown, deed, mhz, picture,
    purpose, turn_at,
};
use crate::orbit::{Pass, compass};
use crate::words::prelude::*;

/// Sizes of the guide, which has the whole screen.
struct Sizes {
    number: f32,
    large: f32,
    text: f32,
}

/// `437.805`, and below it what it is for.
fn reading(name: &'static str, value: String, size: f32, small: f32) -> Div {
    column()
        .items_center()
        .child(dim(name).text_size(px(small)).line_height(relative(1.3)))
        .child(
            bold(value)
                .text_size(px(size))
                .line_height(relative(1.2))
                .whitespace_nowrap()
                .text_color(rgb(hue().text_strong)),
        )
}

impl Station {
    pub(super) fn handheld_sky(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            // Upright the table needs the whole width.
            .when(self.is_upright(), |d| d.flex_col())
            .gap(px(tight(10.0)))
            .child(self.handheld_sky_side(radio, cx))
            .child(self.handheld_plan_card(radio, cx))
    }

    /// Which satellite, its next passes, and its channels in the memory.
    fn handheld_sky_side(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let shown = self.handheld.timetable.as_ref().map(|t| t.pass);
        let passes: Vec<_> = self
            .handheld_passes()
            .iter()
            .enumerate()
            .map(|(i, pass)| {
                let pass = *pass;
                let on = shown.is_some_and(|s| s.is_same(&pass));
                self.handheld_pass_line(&pass)
                    .id(("handheld pass", i))
                    .px(px(tight(8.0)))
                    .when(upright, |d| d.w(px(wide(168.0))))
                    .rounded(px(tight(8.0)))
                    .cursor_pointer()
                    .pressed(on)
                    .when(on, |d| d.bg(rgb(hue().button)))
                    .hover(|d| d.bg(rgb(hue().button)))
                    .on_click(Self::act(cx, move |s| s.choose_handheld_pass(pass)))
            })
            .collect();
        let empty = passes.is_empty().then(|| dim(self.no_timetable_words()));
        let list = div().flex().id("handheld passes");
        let list = match upright {
            true => list.gap(px(tight(4.0))).overflow_x_scroll(),
            false => list
                .flex_col()
                .flex_1()
                .min_h_0()
                .pr(px(tight(6.0)))
                .overflow_y_scroll(),
        };
        let list = list.children(passes).children(empty);
        let there = self.handheld.wanted().map(crate::handheld::satellites_in);
        let there = there.unwrap_or_default();
        if upright {
            let make = "Put the satellite into the handheld";
            let choices = row()
                .flex_none()
                .gap(px(tight(12.0)))
                .child(self.option_row("Satellite", SATELLITE, cx).flex_1())
                .when(radio.is_known(), |d| {
                    d.child(self.option_row(WIDTH, WIDTH, cx).flex_1())
                        .child(self.named_field(FIRST, FIRST, "100", cx).flex_1())
                        .child(
                            chip(make, "Make the channels", false)
                                .flex_none()
                                .on_click(Self::act(cx, deed(make))),
                        )
                });
            return card().flex_none().min_w_0().child(choices).child(list);
        }
        let make = radio.is_known().then(|| {
            let words = match there.is_empty() {
                true => "No satellite is in the memory yet.".to_string(),
                false => format!("In the memory: {}", raw(there.join(", "))),
            };
            let lit = match there.contains(&self.option(SATELLITE)) {
                true => Lit::No,
                false => MAIN,
            };
            column()
                .flex_none()
                .gap(px(tight(6.0)))
                .pt(px(tight(8.0)))
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(dim(words).text_size(px(small())))
                .child(self.option_row(WIDTH, WIDTH, cx))
                .child(self.named_field(FIRST, FIRST, "100", cx))
                .child(
                    chip(
                        "Put the satellite into the handheld",
                        "Make the channels",
                        lit,
                    )
                    .w_full()
                    .on_click(Self::act(cx, deed("Put the satellite into the handheld"))),
                )
        });
        card()
            .flex_none()
            .w(px(wide(264.0)))
            .min_h_0()
            .child(self.option_row("Satellite", SATELLITE, cx).flex_none())
            .child(above("Next passes").flex_none())
            .child(self.scrolls("handheld passes", list, cx))
            .children(make)
    }

    /// Day, time, height and directions of a pass.
    pub fn handheld_pass_line(&self, pass: &Pass) -> Div {
        let [rise, _, set] = pass.azimuths.map(compass);
        let good = pass.highest >= 30.0;
        row()
            .flex_none()
            .py(px(tight(6.0)))
            .gap(px(tight(8.0)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        bold(format!(
                            "{} {}",
                            raw(self.sat_weekday(pass.rise)),
                            self.sat_minute(pass.rise)
                        ))
                        .whitespace_nowrap()
                        .text_color(rgb(hue().text_strong)),
                    )
                    .child(
                        dim(format!(
                            "{} min, {}, {}",
                            ((pass.set - pass.rise) / 60.0).round(),
                            compass_word(rise),
                            compass_word(set)
                        ))
                        .truncate()
                        .text_size(px(small())),
                    ),
            )
            .child(
                bold(format!("{:.0}°", pass.highest))
                    .flex_none()
                    .text_color(rgb(if good { FITS } else { hue().text_soft })),
            )
    }

    /// The signals of the satellite, if it has several.
    pub fn handheld_rows(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let table = self.handheld.timetable.as_ref()?;
        let rows: Vec<(usize, &'static str)> =
            table.rows.iter().map(|r| purpose(r)).enumerate().collect();
        (rows.len() > 1).then(|| {
            Self::segments(
                "handheld signals",
                rows,
                Some(self.handheld_row()),
                cx,
                Self::choose_handheld_row,
            )
        })
    }

    /// The chosen pass: when and where, how high, and which channel at what time.
    fn handheld_plan_card(&self, radio: &Owned, cx: &mut Context<Self>) -> Div {
        let card = card().flex_1().min_w_0().min_h_0();
        let Some(table) = &self.handheld.timetable else {
            return card
                .items_center()
                .justify_center()
                .child(picture(radio.kind(), 160.0))
                .child(dim(self.no_timetable_words()));
        };
        let time = now();
        let upright = self.is_upright();
        let pass = table.pass;
        let [rise, top, set] = pass.azimuths.map(compass).map(compass_word);
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(10.0)))
            .child(
                column()
                    .flex_1()
                    .min_w(px(wide(220.0)))
                    .child(headline(raw(format!(
                        "{}, {}\u{2013}{}",
                        pass.satellite().name,
                        self.sat_minute(pass.rise),
                        self.sat_minute(pass.set)
                    ))))
                    .child(dim(self.handheld_day(&pass)))
                    .child(bold(self.handheld_wait(&pass, time)).text_color(rgb(hue().text_strong)))
                    .child(dim(format!(
                        "Rises in the {rise}, up to {:.0}° in the {top}, sets in the {set}",
                        pass.highest
                    ))),
            )
            .children(self.handheld_rows(cx))
            .child(
                chip("Print the channels of the pass", "Print", false)
                    .on_click(Self::act(cx, deed("Print the channels of the pass"))),
            )
            .child(
                chip("Guide through the pass", "Start", MAIN)
                    .on_click(Self::act(cx, deed("Guide through the pass"))),
            );
        let turns = self.handheld_turns();
        let there = turns.iter().all(|t| t.there);
        // Time, channel, listen, talk, height, direction.
        let line = |cells: [Div; 6]| {
            let [from, channel, listen, talk, height, direction] = cells;
            row()
                .w_full()
                .flex_none()
                .px(px(tight(10.0)))
                .gap(px(tight(10.0)))
                .whitespace_nowrap()
                .child(from.flex_1().min_w(px(wide(72.0))))
                .child(channel.flex_1().min_w(px(wide(58.0))))
                .child(listen.flex_1().min_w(px(wide(76.0))))
                .child(talk.flex_1().min_w(px(wide(76.0))))
                .child(height.flex_none().w(px(wide(66.0))))
                .child(direction.flex_none().w(px(wide(64.0))))
        };
        let names = [
            "From",
            "Channel",
            "Listen, MHz",
            "Talk, MHz",
            "Height",
            "Look to",
        ];
        let names = names.map(|n| div().truncate().child(n));
        let rows: Vec<_> = self
            .handheld_lines(turns)
            .into_iter()
            .map(|l| {
                let turn = &l.turn;
                let on = (turn.from..turn.until).contains(&time);
                let color = if on { FITS } else { hue().text_strong };
                let strong = |text: String| bold(text).text_color(rgb(color));
                line([
                    strong(self.sat_second(turn.from)),
                    match turn.there {
                        true => strong(turn.channel.to_string()).text_size(px(normal() + 4.0)),
                        false => dim("\u{2013}"),
                    },
                    strong(mhz(turn.receive)),
                    match turn.send {
                        Some(send) => strong(mhz(send)),
                        None => dim("\u{2013}"),
                    },
                    dim(format!("{:.0}°", l.elevation)),
                    dim(compass_word(compass(l.azimuth))),
                ])
                .min_h(px(tight(42.0)))
                .border_b_1()
                .border_color(rgb(hue().line))
                .when(on, |d| d.bg(rgb(hue().button)))
            })
            .collect();
        // Low windows need the room for the table.
        let used = if upright { 900.0 } else { 700.0 };
        let high = (self.window.1 - used).clamp(96.0, 190.0);
        let advice = (!there).then(|| {
            dim(match radio.is_known() {
                true => "These channels are not in the memory yet. Make the channels, then write.",
                false => "Set these frequencies by hand, or save them in channels of your radio.",
            })
            .px(px(tight(10.0)))
            .pt(px(tight(8.0)))
        });
        let tips = column()
            .px(px(tight(10.0)))
            .pt(px(tight(12.0)))
            .gap(px(tight(3.0)))
            .child(bold("Outside"))
            .child(dim("Open the squelch, signals of satellites are weak."))
            .child(dim("Hold the antenna across the direction of the satellite and turn it slowly until the signal is strongest."))
            .children(
                turns
                    .iter()
                    .any(|t| t.send.is_some())
                    .then(|| dim("Listen before you talk, and use an earphone: you hear yourself come back.")),
            );
        let list = column()
            .id("timetable")
            .flex_1()
            .min_h_0()
            .pr(px(tight(8.0)))
            .overflow_y_scroll()
            .children(rows)
            .children(advice)
            .child(tips);
        card.gap(px(tight(8.0)))
            .child(head)
            .child(self.handheld_chart(time).flex_none().h(px(high)))
            .child(
                line(names)
                    .pr(px(tight(18.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(self.scrolls("timetable", list, cx))
    }

    /// The day of the pass.
    pub fn handheld_day(&self, pass: &Pass) -> String {
        let (weekday, date) = (self.sat_weekday(pass.rise), self.sat_date(pass.rise));
        let day = raw(format!("{weekday} {date}"));
        format!("{day}, times in {}", self.sat_zone_words())
    }

    /// How long until it begins, or ends.
    pub fn handheld_wait(&self, pass: &Pass, time: f64) -> String {
        match pass.rise - time {
            wait if wait > 0.0 => format!("Rises in {}", countdown(wait)),
            _ => format!("Up for {} more", countdown(pass.set - time)),
        }
    }

    /// How high the satellite is, with the part of each channel in it.
    pub fn handheld_chart(&self, time: f64) -> Div {
        let Some(table) = &self.handheld.timetable else {
            return div();
        };
        let pass = table.pass;
        let whole = (pass.set - pass.rise).max(1.0);
        let place = move |t: f64| ((t - pass.rise) / whole).clamp(0.0, 1.0) as f32;
        let curve: Vec<(f32, f32)> = self
            .curve(&pass)
            .iter()
            .map(|s| (place(s.time), s.elevation as f32))
            .collect();
        let most = if pass.highest > 45.0 { 90.0 } else { 45.0_f32 };
        let parts: Vec<(f32, f32, String, bool)> = self
            .handheld_turns()
            .iter()
            .map(|t| {
                let name = match t.there {
                    true => t.channel.to_string(),
                    false => mhz(t.receive),
                };
                let on = (t.from..t.until).contains(&time);
                (place(t.from), place(t.until), name, on)
            })
            .collect();
        let labels = [pass.rise, (pass.rise + pass.set) / 2.0, pass.set];
        let labels = labels.map(|t| (place(t), self.sat_minute(t)));
        let mark = (pass.rise..pass.set).contains(&time).then(|| place(time));
        let color = self.mark_color();
        div().relative().w_full().child(drawing(1.0, move |b| {
            b.scale = 1.0;
            let (width, height) = b.size;
            let (left, top, bottom) = (38.0, 24.0, 20.0);
            let (w, h) = (width - left - 10.0, height - top - bottom);
            if w < 40.0 || h < 20.0 {
                return;
            }
            let text = hue().text_dim;
            for (i, (from, until, name, on)) in parts.iter().enumerate() {
                let (x, wide) = (left + from * w, (until - from) * w);
                // Between the calculated points too, so that the parts meet at a line.
                let height_at = |x: f32| {
                    let next = curve.partition_point(|p| p.0 < x).max(1);
                    let (a, z) = (curve.get(next - 1)?, curve.get(next).or(curve.last())?);
                    let part = (x - a.0) / (z.0 - a.0).max(1e-6);
                    Some((x, a.1 + (z.1 - a.1) * part.clamp(0.0, 1.0)))
                };
                let inside = curve.iter().filter(|p| p.0 > *from && p.0 < *until);
                let part = height_at(*from).into_iter().chain(inside.copied());
                let part: Vec<(f32, f32)> = part
                    .chain(height_at(*until))
                    .map(|(x, y)| (left + x * w, top + (1.0 - y / most) * h))
                    .collect();
                if let (Some(a), Some(z)) = (part.first(), part.last()) {
                    let mut hill = part.clone();
                    hill.extend([(z.0, top + h), (a.0, top + h)]);
                    let part = match (on, i % 2 == 0) {
                        (true, _) => 0x90,
                        (_, true) => 0x48,
                        _ => 0x28,
                    };
                    b.shape(&hill, None, clear(if *on { FITS } else { color }, part));
                }
                if i > 0 {
                    b.rect(x, top - 14.0, 1.0, h + 14.0, rgb(hue().line));
                }
                if wide > 26.0 {
                    let color = if *on { FITS } else { hue().text_strong };
                    b.text(
                        name,
                        (x + wide / 2.0, 14.0),
                        13.0,
                        TextAlign::Center,
                        color,
                        None,
                    );
                }
            }
            for step in 0..=3 {
                let part = step as f32 / 3.0;
                let y = top + (1.0 - part) * h;
                b.rect(left, y, w, 1.0, rgb(hue().line));
                let label = format!("{:.0}°", part * most);
                b.text(
                    &label,
                    (left - 6.0, y + 4.0),
                    11.0,
                    TextAlign::Right,
                    text,
                    None,
                );
            }
            let line: Vec<(f32, f32)> = curve
                .iter()
                .map(|(x, y)| (left + x * w, top + (1.0 - y / most) * h))
                .collect();
            b.shape(&line, Some(2.0), rgb(color));
            for (i, (x, label)) in labels.iter().enumerate() {
                let align = [TextAlign::Left, TextAlign::Center, TextAlign::Right][i];
                b.text(label, (left + x * w, height - 4.0), 11.0, align, text, None);
            }
            if let Some(x) = mark {
                b.rect(left + x * w - 0.75, top, 1.5, h, rgb(hue().text_strong));
            }
        }))
    }

    /// Outside with the radio in the hand: the channel in large letters, how long it fits, and what comes then.
    pub fn handheld_guide(&self, cx: &mut Context<Self>) -> Div {
        let phone = self.phone.on;
        let low = self.window.1 < 700.0;
        let sizes = match (phone, low) {
            (true, false) => Sizes {
                number: 118.0,
                large: 27.0,
                text: 15.0,
            },
            (true, true) => Sizes {
                number: 60.0,
                large: 21.0,
                text: 14.0,
            },
            (false, true) => Sizes {
                number: 96.0,
                large: 28.0,
                text: 15.0,
            },
            _ => Sizes {
                number: 190.0,
                large: 44.0,
                text: 19.0,
            },
        };
        let time = now();
        let stage = self.guide_stage(time);
        let turns = self.handheld_turns();
        let Some(pass) = self.handheld.timetable.as_ref().map(|t| t.pass) else {
            return column().flex_1().child(dim(self.no_timetable_words()));
        };
        let (index, change) = match stage {
            Stage::Before => (Some(0), pass.rise),
            Stage::Turn(i) => (Some(i), turns[i].until),
            Stage::Over => (None, pass.set),
        };
        let turn: Option<&Turn> = index.and_then(|i| turns.get(i));
        let next = match stage {
            Stage::Turn(i) => turns.get(i + 1),
            _ => None,
        };
        let running = matches!(stage, Stage::Turn(_));
        let color = if running { FITS } else { hue().text_strong };
        let text = |words: String| {
            div()
                .text_size(px(sizes.text))
                .line_height(relative(1.35))
                .text_color(rgb(hue().text_soft))
                .child(words)
        };
        let top = row()
            .flex_none()
            .w_full()
            .gap(px(12.0))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        bold(raw(pass.satellite().name))
                            .text_size(px(sizes.large * 0.75))
                            .line_height(relative(1.25))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(text(
                        raw(format!(
                            "{}\u{2013}{}, {:.0}°",
                            self.sat_minute(pass.rise),
                            self.sat_minute(pass.set),
                            pass.highest
                        ))
                        .to_string(),
                    )),
            )
            .child(chip("stop guide", "Stop", false).on_click(Self::act(cx, Self::leave_guide)));
        let says = match stage {
            Stage::Over => "The pass is over".into(),
            _ => self.handheld_wait(&pass, time),
        };
        let what = turn.map(|turn| {
            let label = match (turn.there, running) {
                (true, true) => "Channel now",
                (true, false) => "Begin with channel",
                (false, true) => "Frequency now, MHz",
                (false, false) => "Begin with, MHz",
            };
            let (large, size) = match turn.there {
                true => (turn.channel.to_string(), sizes.number),
                false => (mhz(turn.receive), sizes.number * 0.55),
            };
            column()
                .flex_none()
                .items_center()
                .child(text(label.into()))
                .child(
                    bold(large)
                        .whitespace_nowrap()
                        .text_size(px(size))
                        .line_height(relative(1.12))
                        .text_color(rgb(color)),
                )
                .children(turn.there.then(|| text(raw(&turn.name).to_string())))
        });
        let hears = turn.map(|turn| {
            row()
                .flex_none()
                .justify_center()
                .gap(px(sizes.large * 1.2))
                .child(reading(
                    "Listen",
                    mhz(turn.receive),
                    sizes.large,
                    sizes.text,
                ))
                .children(
                    turn.send
                        .map(|s| reading("Talk", mhz(s), sizes.large, sizes.text)),
                )
        });
        // Where the antenna has to point, before the pass where it will rise.
        let at = self.spot_at(pass.satellite, time.clamp(pass.rise, pass.set));
        let look = at.filter(|_| stage != Stage::Over).map(|s| {
            row()
                .flex_none()
                .justify_center()
                .gap(px(sizes.large * 1.2))
                .child(reading(
                    "Look to",
                    format!("{}, {:.0}°", compass_word(compass(s.azimuth)), s.azimuth),
                    sizes.large * 0.75,
                    sizes.text,
                ))
                .child(reading(
                    "Height",
                    format!("{:.0}°", s.elevation),
                    sizes.large * 0.75,
                    sizes.text,
                ))
        });
        let part = match (stage, turn) {
            (Stage::Turn(_), Some(t)) => ((time - t.from) / (t.until - t.from).max(1.0)) as f32,
            _ => 0.0,
        };
        let bar = running.then(|| {
            div()
                .flex_none()
                .w_full()
                .max_w(px(620.0))
                .h(px(8.0))
                .rounded(px(4.0))
                .bg(rgb(hue().input))
                .child(
                    div()
                        .h_full()
                        .w(relative(part.clamp(0.0, 1.0)))
                        .rounded(px(4.0))
                        .bg(rgb(FITS)),
                )
        });
        let then = match (stage, next) {
            (Stage::Turn(_), Some(n)) => Some(format!(
                "Then {} in {}",
                match n.there {
                    true => n.channel.to_string(),
                    false => mhz(n.receive),
                },
                countdown(change - time)
            )),
            (Stage::Turn(_), None) => Some("This is the last one".into()),
            _ => None,
        };
        let then = then.map(|t| {
            bold(t)
                .text_size(px(sizes.large * 0.8))
                .line_height(relative(1.3))
                .text_color(rgb(hue().text_strong))
        });
        let row_now = turn_at(turns, time).map(|t| t.from);
        let steps = turns.iter().map(|t| {
            let on = row_now == Some(t.from);
            let done = t.until <= time;
            column()
                .flex_none()
                .items_center()
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(9.0))
                .when(on, |d| d.bg(rgb(hue().button)))
                .child(
                    bold(match t.there {
                        true => t.channel.to_string(),
                        false => mhz(t.receive),
                    })
                    .text_color(rgb(match (on, done) {
                        (true, _) => FITS,
                        (_, true) => hue().text_faint,
                        _ => hue().text_strong,
                    })),
                )
                .child(dim(self.sat_second(t.from)).text_size(px(small())))
        });
        let steps = row()
            .flex_none()
            .flex_wrap()
            .justify_center()
            .gap(px(4.0))
            .children(steps);
        let voice = Self::entries(VOICE).into_iter().map(|o| (o, o));
        let voice = Self::segments(VOICE, voice, Some(self.option(VOICE)), cx, |s, o| {
            s.set_option(VOICE, o)
        });
        let choices = row()
            .flex_none()
            .flex_wrap()
            .justify_center()
            .gap(px(10.0))
            .children(self.handheld_rows(cx))
            .child(voice);
        let middle = column()
            .id("handheld guide")
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .overflow_y_scroll()
            .gap(px(if low { 8.0 } else { sizes.text }))
            .child(div().flex_1())
            .child(
                bold(says)
                    .text_size(px(sizes.large * 0.8))
                    .line_height(relative(1.3))
                    .text_color(rgb(color)),
            )
            .children(what)
            .children(bar)
            .children(then)
            .children(hears)
            .children(look)
            .child(div().flex_1())
            .child(steps);
        column()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(12.0))
            .child(top)
            .child(middle)
            .child(choices)
    }
}

/// Directions are translated, but `S` alone could also be something else.
pub fn compass_word(short: &'static str) -> &'static str {
    match short {
        "N" => "north",
        "NE" => "northeast",
        "E" => "east",
        "SE" => "southeast",
        "S" => "south",
        "SW" => "southwest",
        "W" => "west",
        _ => "northwest",
    }
}
