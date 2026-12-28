// SPDX-License-Identifier: MPL-2.0

//! Words on the waterfall, at the place of the signal they were read from.

use std::time::Instant;

use gpui::{App, Bounds, Pixels, Point, TextAlign, Window, point, px, rgb, size};

use super::{GUTTER, Pen, SCALE, Scope};
use crate::theme::*;
use perfect_sdr_engine::SpectrumFrame;

/// Height of a line of words, and the space beside them.
const LINE: f32 = 15.0;
const SIDE: f32 = 4.0;

pub struct Note {
    pub id: u64,
    /// Of the lowest tone and of the whole signal, in Hz.
    pub hz: f64,
    pub width: f64,
    pub from: Instant,
    pub to: Instant,
    pub text: String,
    pub color: u32,
    pub chosen: bool,
}

/// The newest words of a station that sends all the time, beside its signal.
pub struct Trace {
    pub id: u64,
    /// The middle of the signal and its width, in Hz.
    pub hz: f64,
    pub width: f64,
    pub text: String,
    /// The callsign with what is known about it, and the color for it.
    pub mark: Option<(String, u32)>,
    /// Somebody waits for what is in the text.
    pub is_loud: bool,
}

/// Where the words of a [`Trace`] were painted.
pub struct Placed {
    pub id: u64,
    pub bounds: Bounds<Pixels>,
}

/// Finds a line for the words from `x` to `right` in which nothing stands yet.
fn free_line(used: &[(f32, f32, usize)], x: f32, right: f32, lines: usize) -> Option<usize> {
    let is_free = |line: &usize| {
        let over = |u: &&(f32, f32, usize)| u.2 == *line && u.0 < right && x < u.1;
        used.iter().find(over).is_none()
    };
    (0..lines).find(is_free)
}

impl Scope {
    /// Adds a row that was received at this moment.
    pub fn push_row_at(&mut self, frame: SpectrumFrame, time: Instant) {
        self.push_row(frame);
        if let Some(row) = self.rows.back_mut() {
            row.time = time;
        }
    }

    /// The frequency at a place of the waterfall that was painted last.
    pub fn hz_at(&self, place: Point<Pixels>) -> Option<f64> {
        let x = f32::from(place.x - self.bounds.origin.x) - GUTTER;
        let width = f32::from(self.bounds.size.width) - GUTTER - self.levels;
        let (center, span) = self.seen;
        let is_inside = self.bounds.contains(&place) && width > 0.0 && (0.0..width).contains(&x);
        is_inside.then(|| center + (f64::from(x / width) - 0.5) * span)
    }

    /// Marks where the own signal goes, over spectrum and waterfall.
    pub fn paint_place(&self, hz: f64, width: f64, window: &mut Window, cx: &mut App) {
        let (w, h) = (
            f32::from(self.bounds.size.width),
            f32::from(self.bounds.size.height),
        );
        let room = w - GUTTER - self.levels;
        let (center, span) = self.seen;
        let x_of = |hz: f64| GUTTER + ((hz - center) / span + 0.5) as f32 * room;
        let (from, to) = (x_of(hz), x_of(hz + width));
        if room < 40.0 || from < GUTTER || to > GUTTER + room {
            return;
        }
        let mut pen = Pen {
            left: f32::from(self.bounds.origin.x),
            top: f32::from(self.bounds.origin.y),
            window,
            cx,
        };
        let above = (h * self.part).round();
        pen.rect(from, 0.0, to - from, above, clear(hue().accent, 0x30));
        for x in [from - 1.0, to] {
            pen.rect(x, 0.0, 1.0, above, rgb(hue().accent));
            pen.rect(
                x,
                above + SCALE,
                1.0,
                h - above - SCALE,
                clear(hue().accent, 0x80),
            );
        }
    }

    /// Marks a place that is read: a bar of the width of the signal in the curve, and two lines in the waterfall.
    pub fn paint_mark(
        &self,
        (hz, width): (f64, f64),
        color: u32,
        name: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (w, h) = (
            f32::from(self.bounds.size.width),
            f32::from(self.bounds.size.height),
        );
        let right = w - self.levels;
        let (center, span) = self.seen;
        let x_of =
            |hz: f64| GUTTER + ((hz - center) / span + 0.5) as f32 * (w - GUTTER - self.levels);
        // A narrow signal still needs a bar that can be seen.
        let middle = x_of(hz);
        let half = ((x_of(hz + width / 2.0) - middle).abs()).max(2.0);
        let (from, to) = ((middle - half).max(GUTTER), (middle + half).min(right));
        if h < 60.0 || to <= from {
            return;
        }
        let mut pen = Pen {
            left: f32::from(self.bounds.origin.x),
            top: f32::from(self.bounds.origin.y),
            window,
            cx,
        };
        let above = (h * self.part).round();
        pen.rect(from, 0.0, to - from, above, clear(color, 0x40));
        pen.rect(from, above, to - from, 3.0, rgb(color));
        for x in [from - 1.0, to] {
            pen.rect(x, 0.0, 1.0, above, rgb(color));
            let below = above + SCALE;
            pen.rect(x, below, 1.0, h - below, clear(color, 0xa0));
        }
        if !name.is_empty() {
            let name = crate::words::t(name);
            let wide = pen.width(&name) + 2.0 * SIDE;
            pen.rect(from, 0.0, wide, LINE, rgb(color));
            pen.text(&name, from + SIDE, 11.0, TextAlign::Left, rgb(theme().plot));
        }
    }

    /// Writes the newest words of the stations beside their signals, below each other where they would meet. Returns where
    /// each of them stands.
    pub fn paint_traces(&self, all: &[Trace], window: &mut Window, cx: &mut App) -> Vec<Placed> {
        let (w, h) = (
            f32::from(self.bounds.size.width),
            f32::from(self.bounds.size.height),
        );
        let (width, below) = (w - GUTTER - self.levels, (h * self.part).round() + SCALE);
        if width < 40.0 || h < 60.0 {
            return Vec::new();
        }
        let (center, span) = self.seen;
        let x_of = |hz: f64| GUTTER + ((hz - center) / span + 0.5) as f32 * width;
        let (left, top) = (
            f32::from(self.bounds.origin.x),
            f32::from(self.bounds.origin.y),
        );
        let mut pen = Pen {
            left,
            top,
            window,
            cx,
        };
        let lines = ((h - below) / LINE) as usize;
        let mut used: Vec<(f32, f32, usize)> = Vec::new();
        let mut places = Vec::new();
        for trace in all {
            let (from, to) = (
                x_of(trace.hz - trace.width / 2.0),
                x_of(trace.hz + trace.width / 2.0),
            );
            if to < GUTTER || from > GUTTER + width {
                continue;
            }
            let text = pen.width(&trace.text);
            let mark = trace.mark.as_ref().map_or(0.0, |m| pen.width(&m.0) + SIDE);
            let wide = text + mark + 2.0 * SIDE;
            let x = match to + 2.0 + wide > GUTTER + width {
                true => (from - 2.0 - wide).max(GUTTER),
                false => to + 2.0,
            };
            let Some(line) = free_line(&used, x, x + wide, lines) else {
                continue;
            };
            used.push((x, x + wide, line));
            let y = below + line as f32 * LINE;
            pen.rect(x, y + 1.0, wide, LINE - 1.0, clear(theme().plot, 0xc8));
            let color = if trace.is_loud {
                hue().accent
            } else {
                hue().text_strong
            };
            pen.text(&trace.text, x + SIDE, y + 12.0, TextAlign::Left, rgb(color));
            if let Some((mark, color)) = &trace.mark {
                let x = x + text + 2.0 * SIDE;
                pen.text(mark, x, y + 12.0, TextAlign::Left, rgb(*color));
            }
            places.push(Placed {
                id: trace.id,
                bounds: Bounds {
                    origin: point(px(left + x), px(top + y)),
                    size: size(px(wide), px(LINE)),
                },
            });
        }
        places
    }

    /// Distance of this moment from the top of the waterfall, in rows.
    fn rows_down(&self, time: Instant) -> f32 {
        let oldest = self.count - self.rows.len() as u64;
        let row = oldest + self.rows.partition_point(|r| r.time <= time) as u64;
        self.head() as f32 - row as f32
    }

    /// Draws them over the waterfall that was just painted, with a thin line at each of the `starts`. Returns where each
    /// of them stands.
    pub fn paint_notes(
        &self,
        notes: &[Note],
        starts: &[Instant],
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<(Bounds<Pixels>, u64)> {
        let (w, h) = (
            f32::from(self.bounds.size.width),
            f32::from(self.bounds.size.height),
        );
        let (width, below) = (w - GUTTER - self.levels, (h * self.part).round() + SCALE);
        if width < 40.0 || h < 60.0 || self.relief {
            return Vec::new();
        }
        let (center, span) = self.seen;
        let x_of = |hz: f64| GUTTER + ((hz - center) / span + 0.5) as f32 * width;
        let (left, top) = (
            f32::from(self.bounds.origin.x),
            f32::from(self.bounds.origin.y),
        );
        let mut pen = Pen {
            left,
            top,
            window,
            cx,
        };
        for start in starts {
            let y = below + self.rows_down(*start);
            if y > below && y < h {
                pen.rect(GUTTER, y, width, 1.0, clear(hue().text_strong, 0x30));
            }
        }
        let mut places = Vec::new();
        let mut used: Vec<(f32, f32, usize)> = Vec::new();
        let mut slot = None;
        for note in notes {
            if slot != Some(note.from) {
                slot = Some(note.from);
                used.clear();
            }
            let (up, down) = (self.rows_down(note.to), self.rows_down(note.from));
            let (up, down) = ((below + up).max(below), (below + down).min(h));
            let lines = ((down - up) / LINE) as usize;
            let (from, to) = (x_of(note.hz), x_of(note.hz + note.width));
            if lines == 0 || from < GUTTER || to > GUTTER + width {
                continue;
            }
            let wide = pen.width(&note.text) + 2.0 * SIDE;
            // Beside the signal, so that this can still be seen.
            let x = match to + 1.0 + wide > GUTTER + width {
                true => from - 1.0 - wide,
                false => to + 1.0,
            };
            let Some(line) = free_line(&used, x, x + wide, lines) else {
                continue;
            };
            used.push((x, x + wide, line));
            let y = up + line as f32 * LINE;
            let (back, text) = match note.chosen {
                true => (rgb(hue().selected), hue().selected_text),
                false => (clear(theme().plot, 0xb8), note.color),
            };
            if note.chosen {
                pen.rect(from - 1.0, up, 1.0, down - up, rgb(hue().selected));
                pen.rect(to, up, 1.0, down - up, rgb(hue().selected));
            }
            pen.rect(x, y + 1.0, wide, LINE - 1.0, back);
            pen.text(&note.text, x + SIDE, y + 12.0, TextAlign::Left, rgb(text));
            let place = Bounds {
                origin: point(px(left + x.min(from)), px(top + y)),
                size: size(px(wide + to - from + 1.0), px(LINE)),
            };
            places.push((place, note.id));
        }
        places
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn words_do_not_stand_over_each_other() {
        let used = [(10.0, 60.0, 0), (50.0, 90.0, 1)];
        assert_eq!(free_line(&used, 70.0, 100.0, 3), Some(0));
        assert_eq!(free_line(&used, 40.0, 80.0, 3), Some(2));
        assert_eq!(free_line(&used, 40.0, 80.0, 2), None);
    }

    #[test]
    fn finds_the_row_of_a_moment() {
        let mut scope = Scope::new();
        let begin = Instant::now();
        let at = |n: u64| begin + Duration::from_millis(n * 160);
        for n in 0..10 {
            let frame = SpectrumFrame {
                center: 14.076e6,
                sample_rate: 4000,
                levels: vec![-90.0; 640],
            };
            scope.push_row_at(frame, at(n));
        }
        assert_eq!(scope.rows_down(at(9)), 0.0);
        assert_eq!(scope.rows_down(at(4)), 5.0);
        assert_eq!(scope.rows_down(begin - Duration::from_secs(1)), 10.0);
    }
}
