// SPDX-License-Identifier: MPL-2.0

//! Charts of the sun: the last 30 days, its cycle of eleven years, and its X-rays. Each measure has a scale of its own, so
//! each has a strip of its own.

use gpui::{Context, Div, TextAlign, px, rgb};
use perfect_sdr_propagation::cycle::{CYCLE_25, Expected, Month};
use perfect_sdr_propagation::flares::{CLASSES, class};

use crate::draw::{Brush, drawing};
use crate::propagation::head;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::{self, prelude::*};

const HOUR: f64 = 3600.0;
const DAY: f64 = 24.0 * HOUR;
const YEAR: f64 = 365.25 * DAY;

/// The strips of the chart of 30 days with their switches.
pub const ROWS: [(&str, &str); 6] = [
    ("Solar flux", "Chart solar flux"),
    ("Sunspots", "Chart sunspots"),
    ("Sunspot area", "Chart sunspot area"),
    ("New regions", "Chart new regions"),
    ("A index", "Chart A index"),
    ("Kp", "Chart Kp"),
];

/// How much of the solar cycle is shown.
pub const SPAN: &str = "Solar cycle span";
pub const SPANS: [&str; 3] = ["Cycle 25", "50 years", "Since 1749"];

/// Room for the numbers beside a chart, and for the dates below it.
const LEFT: f32 = 40.0;
const RIGHT: f32 = 10.0;
const FOOT: f32 = 20.0;
const LETTERS: f32 = 11.0;

/// One measure over 30 days: where each value begins, how long it lasts, and its name.
struct Strip {
    name: &'static str,
    bars: bool,
    /// How long a value lasts.
    lasts: f64,
    values: Vec<(f64, f64)>,
}

impl Strip {
    /// The value at this time, or the newest one.
    fn at(&self, time: Option<f64>) -> Option<f64> {
        match time {
            None => self.values.last().map(|v| v.1),
            Some(time) => {
                let is = |v: &&(f64, f64)| (v.0..v.0 + self.lasts).contains(&time);
                self.values.iter().find(is).map(|v| v.1)
            }
        }
    }
}

/// A step of 1, 2 or 5 and zeros, so that up to `count` of them reach `most`.
fn step(most: f64, count: f64) -> f64 {
    let least = (most / count).max(1e-9);
    let ten = 10f64.powf(least.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0];
    let fits = steps.into_iter().find(|s| s * ten >= least * 0.999);
    fits.unwrap_or(10.0) * ten
}

fn small_text(b: &mut Brush, text: &str, at: (f32, f32), align: TextAlign) {
    b.text(text, at, LETTERS, align, hue().text_dim, None);
}

/// What the mouse points at, in a box in the upper corner that is farther away from it.
fn reading(b: &mut Brush, x: f32, lines: &[String]) {
    let (w, h) = b.size;
    b.rect(x, 0.0, 1.0, h - FOOT, clear(hue().text_strong, 0x80));
    // The width is that of the words that are shown.
    let lines: Vec<_> = lines.iter().map(|l| words::t(l.clone())).collect();
    let wide = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 6.6 + 16.0;
    let high = lines.len() as f32 * 15.0 + 8.0;
    let left = match x > w / 2.0 {
        true => LEFT + 4.0,
        false => w - RIGHT - wide,
    };
    b.rect(left, 2.0, wide, high, clear(hue().background, 0xe8));
    for (i, line) in lines.iter().enumerate() {
        let at = (left + 8.0, 16.0 + i as f32 * 15.0);
        b.text(line, at, LETTERS, TextAlign::Left, hue().text_strong, None);
    }
}

/// Days below a chart, as many as there is room for, or hours if it shows only a few of them.
fn days(b: &mut Brush, (from, to): (f64, f64), top: f32) {
    let (w, h) = b.size;
    let wide = w - LEFT - RIGHT;
    let unit = if to - from > 36.0 * HOUR { DAY } else { HOUR };
    let count = ((to - from) / unit).max(1.0);
    let every = (count * 52.0 / f64::from(wide.max(1.0))).ceil().max(1.0);
    let x = |t: f64| LEFT + ((t - from) / (to - from)) as f32 * wide;
    let mut time = (from / unit).ceil() * unit;
    while time < to {
        b.rect(x(time), top, 1.0, h - FOOT - top, rgb(hue().line));
        if x(time) + 34.0 < w {
            let text = match unit == DAY {
                true => date_at(time)[5..].to_string(),
                false => clock_at(time)[..5].to_string(),
            };
            small_text(b, &text, (x(time), h - 5.0), TextAlign::Left);
        }
        time += every * unit;
    }
}

impl Station {
    /// The strips that are switched on, and the 30 days they show.
    fn month_strips(&self) -> (Vec<Strip>, (f64, f64)) {
        let p = &self.propagation;
        let sun = |pick: fn(&perfect_sdr_propagation::space::Sun) -> Option<f64>| {
            let days = p.sun().iter();
            days.filter_map(|d| Some((d.time, pick(d)?))).collect()
        };
        let a = p.days().iter().filter_map(|d| Some((d.time, d.a?)));
        let kp = p.days().iter().flat_map(|d| {
            let parts = d.kp.iter().enumerate();
            parts.filter_map(|(i, k)| Some((d.time + i as f64 * 3.0 * HOUR, (*k)?)))
        });
        let values: [Vec<(f64, f64)>; 6] = [
            sun(|d| d.flux),
            sun(|d| d.spots),
            sun(|d| d.area),
            sun(|d| d.regions),
            a.collect(),
            kp.collect(),
        ];
        let newest = values.iter().filter_map(|v| v.last());
        let end = newest.fold(0.0, |end: f64, v| end.max(v.0));
        let end = (end / DAY).floor() * DAY + DAY;
        let strips = ROWS.iter().zip(values).enumerate();
        let strips = strips
            .filter(|(_, ((_, switch), values))| self.is_on(switch) && !values.is_empty())
            .map(|(i, ((name, _), values))| Strip {
                name,
                bars: i > 1,
                lasts: if i == 5 { 3.0 * HOUR } else { DAY },
                values,
            });
        (strips.collect(), (end - 30.0 * DAY, end))
    }

    /// The newest day in words.
    pub fn month_words(&self) -> String {
        let Some(day) = self.propagation.sun().last() else {
            return "No recent values".into();
        };
        let number = |v: Option<f64>| v.map_or("unknown".into(), |v| format!("{v:.0}"));
        format!(
            "{}: flux {}, sunspots {}, area {}, new regions {}",
            date_at(day.time),
            number(day.flux),
            number(day.spots),
            number(day.area),
            number(day.regions),
        )
    }

    /// Flux, sunspots and the magnetic field of the last 30 days.
    pub fn month_chart(&self) -> impl IntoElement + use<> {
        let (strips, (from, to)) = self.month_strips();
        drawing(1.0, move |b| {
            b.scale = 1.0;
            let (w, h) = b.size;
            let wide = w - LEFT - RIGHT;
            if strips.is_empty() || wide < 20.0 {
                return;
            }
            days(b, (from, to), 0.0);
            let pointed = b.pointer().filter(|p| p.0 >= LEFT && p.0 < w - RIGHT);
            let time = pointed.map(|p| from + f64::from((p.0 - LEFT) / wide) * (to - from));
            let x = |t: f64| LEFT + ((t - from) / (to - from)) as f32 * wide;
            let each = (h - FOOT) / strips.len() as f32;
            for (i, strip) in strips.iter().enumerate() {
                // The name stands above the values, not in them.
                let (top, bottom) = (i as f32 * each + 18.0, (i + 1) as f32 * each - 4.0);
                let shown = strip.values.iter().filter(|v| v.0 >= from);
                let most = shown.clone().map(|v| v.1).fold(0.0, f64::max).max(1.0);
                // A flux is never below about 60, and never far from its last values.
                let least = match strip.bars {
                    true => 0.0,
                    false => shown.clone().map(|v| v.1).fold(most, f64::min) * 0.9,
                };
                let part = |v: f64| ((v - least) / (most - least).max(1e-9)) as f32;
                let y = |v: f64| bottom - part(v) * (bottom - top).max(1.0);
                b.rect(LEFT, bottom, wide, 1.0, rgb(hue().line));
                if bottom - top > 12.0 {
                    let at = (LEFT - 6.0, y(most) + 4.0);
                    small_text(b, &format!("{most:.0}"), at, TextAlign::Right);
                }
                b.text(
                    strip.name,
                    (LEFT + 4.0, top - 5.0),
                    LETTERS,
                    TextAlign::Left,
                    hue().text_soft,
                    None,
                );
                let value = strip.at(time).map_or("-".into(), |v| format!("{v:.0}"));
                b.text(
                    &value,
                    (w - RIGHT, top - 5.0),
                    LETTERS + 1.0,
                    TextAlign::Right,
                    hue().text_strong,
                    None,
                );
                if strip.bars {
                    let bar = (strip.lasts / (to - from)) as f32 * wide;
                    let gap = if bar > 5.0 { 2.0 } else { 0.5 };
                    for (t, v) in shown {
                        let top = y(*v).min(bottom - 1.0);
                        let storm = strip.name == "Kp" && *v >= 5.0;
                        let color = if storm {
                            hue().text_strong
                        } else {
                            hue().slider
                        };
                        b.rect(
                            x(*t) + gap / 2.0,
                            top,
                            (bar - gap).max(1.0),
                            bottom - top,
                            rgb(color),
                        );
                    }
                } else {
                    let line: Vec<_> = shown.map(|(t, v)| (x(t + DAY / 2.0), y(*v))).collect();
                    if let Some(last) = line.last() {
                        b.circle(*last, 3.0, None, rgb(hue().accent));
                    }
                    b.shape(&line, Some(2.0), rgb(hue().accent));
                }
            }
            if let Some(time) = time {
                let x = x(time);
                b.rect(x, 0.0, 1.0, h - FOOT, clear(hue().text_strong, 0x80));
                let align = match x > w / 2.0 {
                    true => TextAlign::Right,
                    false => TextAlign::Left,
                };
                let at = (if x > w / 2.0 { x - 5.0 } else { x + 5.0 }, 12.0);
                let color = hue().text_strong;
                b.text(&date_at(time), at, LETTERS, align, color, Some(hue().panel));
            }
        })
    }

    /// The months and the forecast that the option asks for, and from when to when they go.
    fn cycle_shown(&self) -> (Vec<Month>, Vec<Expected>, (f64, f64)) {
        let p = &self.propagation;
        let end = p.expected.last().map(|e| e.time);
        let last = p.cycle.last().map_or(0.0, |m| m.time);
        let end = end.unwrap_or(last).max(last) + YEAR / 12.0;
        let from = match self.option(SPAN) {
            "50 years" => last - 50.0 * YEAR,
            "Since 1749" => p.cycle.first().map_or(0.0, |m| m.time),
            _ => CYCLE_25,
        };
        let months = p.cycle.iter().filter(|m| m.time >= from);
        let expected = p.expected.iter().filter(|e| e.time >= last);
        (
            months.copied().collect(),
            expected.copied().collect(),
            (from, end),
        )
    }

    /// The last month, and how the forecast goes on, in words.
    pub fn cycle_words(&self) -> String {
        let p = &self.propagation;
        let Some(month) = p.cycle.last() else {
            return "No recent values".into();
        };
        let smoothed = p.cycle.iter().rev().find_map(|m| m.smoothed);
        let smoothed = smoothed.map_or(String::new(), |s| format!(", smoothed {s:.0}"));
        format!(
            "{}: {:.0} sunspots{smoothed}",
            &date_at(month.time)[..7],
            month.spots
        )
    }

    pub fn cycle_chart(&self) -> impl IntoElement + use<> {
        let (months, expected, (from, to)) = self.cycle_shown();
        drawing(1.0, move |b| {
            b.scale = 1.0;
            let (w, h) = b.size;
            let (wide, bottom) = (w - LEFT - RIGHT, h - FOOT);
            if months.is_empty() || wide < 20.0 || bottom < 30.0 {
                return;
            }
            let most = months.iter().map(|m| m.spots);
            let most = most.chain(expected.iter().map(|e| e.high));
            let most = most.fold(1.0, f64::max) * 1.05;
            let x = |t: f64| LEFT + ((t - from) / (to - from)) as f32 * wide;
            let y = |v: f64| bottom - (v / most) as f32 * (bottom - 6.0);
            let every = step(most, 5.0);
            for i in 0..=(most / every) as usize {
                let value = i as f64 * every;
                b.rect(LEFT, y(value), wide, 1.0, rgb(hue().line));
                let at = (LEFT - 6.0, y(value) + 4.0);
                small_text(b, &format!("{value:.0}"), at, TextAlign::Right);
            }
            let years = step((to - from) / YEAR, f64::from(wide) / 60.0).max(1.0);
            let first = date_at(from.max(0.0))[..4].parse().unwrap_or(1970.0);
            // Before 1970 the calendar of the app does not reach, and a year is always as long as another here.
            let first = if from < 0.0 {
                1970.0 + (from / YEAR).floor()
            } else {
                first
            };
            let mut year = (first / years).ceil() * years;
            while (year - 1970.0) * YEAR < to {
                let at = x((year - 1970.0) * YEAR);
                if at >= LEFT && at + 24.0 < w {
                    b.rect(at, bottom, 1.0, 4.0, rgb(hue().line));
                    small_text(b, &format!("{year:.0}"), (at, h - 4.0), TextAlign::Center);
                }
                year += years;
            }
            // The forecast lies between the two edges.
            let low = expected.iter().map(|e| (x(e.time), y(e.low)));
            let high = expected.iter().rev().map(|e| (x(e.time), y(e.high)));
            let band: Vec<_> = low.chain(high).collect();
            b.shape(&band, None, clear(hue().text_dim, 0x38));
            let median: Vec<_> = expected.iter().map(|e| (x(e.time), y(e.median))).collect();
            b.shapes(&[median], Some(1.5), Some(5.0), rgb(hue().text_soft));

            let line: Vec<_> = months.iter().map(|m| (x(m.time), y(m.spots))).collect();
            b.shape(&line, Some(1.0), clear(hue().text_dim, 0xb0));
            let smoothed: Vec<_> = months
                .iter()
                .filter_map(|m| Some((x(m.time), y(m.smoothed?))))
                .collect();
            b.shape(&smoothed, Some(2.0), rgb(hue().accent));

            let Some(at) = b.pointer().filter(|p| p.0 >= LEFT && p.0 < w - RIGHT) else {
                return;
            };
            let time = from + f64::from((at.0 - LEFT) / wide) * (to - from);
            let name = |t: f64| {
                // The middle of the month, whatever the length of the years before.
                let month = t / YEAR * 12.0 + 0.5;
                let year = 1970.0 + (month / 12.0).floor();
                format!("{year:.0}-{:02.0}", month.rem_euclid(12.0).floor() + 1.0)
            };
            let close = |t: f64| (t - time).abs() < YEAR / 24.0 + DAY;
            let month = months.iter().find(|m| close(m.time));
            let lines = match (month, expected.iter().find(|e| close(e.time))) {
                (Some(m), _) => {
                    let mut lines = vec![name(m.time), format!("Sunspots {:.0}", m.spots)];
                    lines.extend(m.smoothed.map(|s| format!("Smoothed {s:.0}")));
                    lines
                }
                (_, Some(e)) => vec![
                    name(e.time),
                    format!("Expected {:.0}", e.median),
                    format!("{:.0} to {:.0}", e.low, e.high),
                ],
                _ => return,
            };
            reading(b, at.0, &lines);
        })
    }

    /// The X-rays of the last days on a scale where each class of flares is ten times as strong as the one below.
    pub fn xray_chart(&self) -> impl IntoElement + use<> {
        let all = self.propagation.xrays();
        drawing(1.0, move |b| {
            b.scale = 1.0;
            let (w, h) = b.size;
            let (wide, bottom) = (w - LEFT - RIGHT, h - FOOT);
            let (Some(first), Some(last)) = (all.first(), all.last()) else {
                return;
            };
            if wide < 20.0 || bottom < 30.0 {
                return;
            }
            let (from, to) = (first.0, last.0.max(first.0 + HOUR));
            const LOW: f64 = -8.0;
            const HIGH: f64 = -3.0;
            let x = |t: f64| LEFT + ((t - from) / (to - from)) as f32 * wide;
            let part = |v: f64| ((v.max(1e-8).log10() - LOW) / (HIGH - LOW)).clamp(0.0, 1.0);
            let y = |v: f64| bottom - part(v) as f32 * (bottom - 4.0);
            days(b, (from, to), 0.0);
            for (letter, value) in CLASSES {
                b.rect(LEFT, y(value), wide, 1.0, rgb(hue().line));
                let middle = (y(value) + y(value * 10.0)) / 2.0 + 4.0;
                small_text(
                    b,
                    &letter.to_string(),
                    (LEFT - 8.0, middle),
                    TextAlign::Right,
                );
            }
            // More minutes than pixels: the lowest and the highest of each, or a flare could be missed.
            let mut line: Vec<(f32, f32)> = Vec::new();
            let mut column: Option<(i32, f32, f32)> = None;
            for (t, v) in &all {
                let (at, y) = (x(*t) as i32, y(*v));
                match &mut column {
                    Some((x, low, high)) if *x == at => (*low, *high) = (low.min(y), high.max(y)),
                    _ => {
                        if let Some((x, low, high)) = column.replace((at, y, y)) {
                            line.extend([(x as f32, high), (x as f32, low)]);
                        }
                    }
                }
            }
            if let Some((x, low, high)) = column {
                line.extend([(x as f32, high), (x as f32, low)]);
            }
            b.shape(&line, Some(1.5), rgb(hue().accent));

            let Some(at) = b.pointer().filter(|p| p.0 >= LEFT && p.0 < w - RIGHT) else {
                return;
            };
            let time = from + f64::from((at.0 - LEFT) / wide) * (to - from);
            let after = all.partition_point(|v| v.0 < time).min(all.len() - 1);
            let (time, flux) = all[after];
            let when = format!("{} {} UTC", &date_at(time)[5..], &clock_at(time)[..5]);
            reading(b, at.0, &[when, class(flux)]);
        })
    }

    /// The last flare and the X-rays of now.
    pub fn flare_words(&self) -> String {
        let p = &self.propagation;
        let now = p.xray_now(now()).map(|v| format!("Now {}", class(v)));
        let last = p.flare().map(|f| {
            let at = f.most;
            format!(
                "last flare {} on {} at {} UTC",
                f.class,
                &date_at(at)[5..],
                &clock_at(at)[..5]
            )
        });
        let parts: Vec<String> = now.into_iter().chain(last).collect();
        match parts.is_empty() {
            true => "No recent values".into(),
            false => parts.join(", "),
        }
    }

    /// The wind of the sun in a few words. South is what lets storms in.
    pub fn wind_facts(&self) -> [(&'static str, String); 3] {
        let wind = self.propagation.wind(now());
        let words = |v: Option<f64>, unit: &str| match v {
            Some(v) => format!("{v:.0} {unit}"),
            None => "Unknown".into(),
        };
        let north = match wind.north {
            Some(v) if v < 0.0 => format!("{:.0} nT south", -v),
            Some(v) => format!("{v:.0} nT north"),
            None => "Unknown".into(),
        };
        [
            ("Solar wind", words(wind.speed, "km/s")),
            ("Its magnetic field", words(wind.strength, "nT")),
            ("It points", north),
        ]
    }

    /// The switches of the strips.
    fn month_switches(&self, cx: &mut Context<Self>) -> Div {
        let chips = ROWS.map(|(name, switch)| {
            button(switch, name, self.is_on(switch))
                .on_click(Self::act(cx, move |s| s.toggle(switch)))
        });
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(5.0))
            .p(px(8.0))
            .children(chips)
    }

    pub fn month_box(&self, cx: &mut Context<Self>) -> Div {
        self.sun_box("Sun, 30 days", self.month_words(), Module::SunChart, cx)
            .child(self.month_switches(cx))
            .child(chart(self.month_chart()))
    }

    pub fn cycle_box(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(SPAN);
        let spans = SPANS.map(|name| {
            button(name, name, name == chosen)
                .on_click(Self::act(cx, move |s| s.set_option(SPAN, name)))
        });
        self.sun_box("Solar cycle", self.cycle_words(), Module::SolarCycle, cx)
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(5.0))
                    .p(px(8.0))
                    .children(spans)
                    .child(dim("Thin: months. Thick: smoothed. Dashed: expected").px(px(6.0))),
            )
            .child(chart(self.cycle_chart()))
    }

    fn sun_box(
        &self,
        title: &'static str,
        note: String,
        module: Module,
        cx: &mut Context<Self>,
    ) -> Div {
        column()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(head(self.title(title, title, cx), note).children(self.out_button(module, cx)))
    }

    pub fn xray_box(&self, cx: &mut Context<Self>) -> Div {
        column()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(head(self.title("X-rays", "X-rays", cx), self.flare_words()))
            .child(chart(self.xray_chart()))
    }
}

fn chart(drawing: impl IntoElement + 'static) -> Div {
    column()
        .flex_1()
        .min_h_0()
        .pt(px(4.0))
        .child(gpui::div().flex_1().min_h_0().child(drawing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round_numbers() {
        for (most, count, each) in [
            (300.0, 5.0, 100.0),
            (160.0, 5.0, 50.0),
            (277.0, 12.0, 50.0),
            (11.0, 12.0, 1.0),
            (90.0, 5.0, 20.0),
        ] {
            assert_eq!(step(most, count), each, "{most}");
        }
    }

    #[test]
    fn a_strip_knows_its_value() {
        let strip = Strip {
            name: "Kp",
            bars: true,
            lasts: DAY,
            values: vec![(0.0, 3.0), (DAY, 4.0)],
        };
        assert_eq!(strip.at(None), Some(4.0));
        assert_eq!(strip.at(Some(DAY / 2.0)), Some(3.0));
        assert_eq!(strip.at(Some(3.0 * DAY)), None);
    }
}
