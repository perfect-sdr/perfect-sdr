// SPDX-License-Identifier: MPL-2.0

//! The waterfall of the setup. It receives a text, as amateurs draw their callsign into the waterfalls of others: every
//! dot of a letter is a short tone, and the lowest line of the letters is sent first.

use std::collections::VecDeque;
use std::sync::Arc;

use gpui::{
    Bounds, Context, Corners, PathBuilder, Pixels, RenderImage, Styled, canvas, fill, point, px,
    rgb, size,
};
use image::{Frame, RgbaImage};

use crate::scope::Palette;
use crate::station::Station;
use crate::theme::{clear, hue};

/// Pixels of the screen for one of the waterfall.
const DOT: f32 = 3.0;
/// Empty lines between two times the text is sent, for each line of the letters.
const PAUSE: usize = 9;
/// So many lines after the last change of the text it is sent, so that not every single letter is.
const WAITS: usize = 10;
/// Dots from one row of letters to the next.
const ROW: usize = 10;
/// Columns below which a text of several words gets several rows.
const NARROW: usize = 200;
/// Part of the width that the text takes at most.
const PART: f32 = 0.74;

/// Signals beside the text: place as a part of the width, width in dots, strength, and what they are.
const SIGNALS: [(f32, f32, f32, Kind); 9] = [
    (0.035, 0.7, 0.62, Kind::Steady),
    (0.07, 3.2, 0.5, Kind::Voice),
    (0.105, 0.8, 0.72, Kind::Morse),
    (0.24, 0.6, 0.22, Kind::Steady),
    (0.41, 0.7, 0.24, Kind::Morse),
    (0.66, 2.6, 0.2, Kind::Voice),
    (0.905, 0.8, 0.6, Kind::Morse),
    (0.935, 4.0, 0.56, Kind::Voice),
    (0.975, 0.6, 0.44, Kind::Steady),
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Steady,
    Morse,
    Voice,
}

/// Rows of a letter, five dots each, the highest bit at the left.
fn letter(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [14, 17, 1, 6, 1, 17, 14],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        _ => [0; 7],
    }
}

#[derive(Default)]
pub struct Fall {
    /// Levels from 0 to 1, the latest line first.
    lines: VecDeque<Vec<f32>>,
    /// Columns and lines.
    size: (usize, usize),
    image: Option<Arc<RenderImage>>,
    /// The text on the air, and the next line of it; those after its end are the pause.
    text: String,
    line: usize,
    /// Empty lines before it begins, so that the text before is out of the picture once this one is in the middle.
    quiet: usize,
    /// What it will be, and for how many lines it has been that.
    next: (String, usize),
    /// Sent only once, until it is in the middle.
    stays: bool,
    received: u64,
    seed: u32,
}

impl Fall {
    /// It gets this room on the screen. What was received before in another size is gone.
    pub fn fit(&mut self, width: f32, height: f32) {
        let columns = ((width / DOT) as usize).clamp(40, 1400);
        let lines = ((height / DOT) as usize).clamp(8, 900);
        if (columns, lines) != self.size {
            self.lines.clear();
        }
        self.size = (columns, lines);
    }

    /// Between 0 and 1.
    fn random(&mut self) -> f32 {
        // Xorshift; it only has to look like noise.
        self.seed = self.seed.max(1);
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    /// The text in rows, the lowest first. Where it is narrow but high, as on a phone, each word gets its own.
    fn rows(&self) -> Vec<&str> {
        if self.size.0 < NARROW && self.size.1 > self.size.0 {
            self.text.split_whitespace().rev().collect()
        } else {
            vec![&self.text]
        }
    }

    /// Height of the text in dots.
    fn high(&self) -> usize {
        (self.rows().len() * ROW).max(ROW) - (ROW - 7)
    }

    /// Columns and lines of the waterfall for one dot of a letter.
    fn dot(&self) -> usize {
        let longest = self.rows().iter().map(|r| r.chars().count()).max();
        let across = (longest.unwrap_or(0) * 6).max(6) as f32 - 1.0;
        let by_width = self.size.0 as f32 * PART / across;
        // A short callsign would otherwise be higher than its waterfall.
        let by_height = self.size.1 as f32 * 0.62 / self.high() as f32;
        by_width.min(by_height).max(1.0) as usize
    }

    /// Level of the text in this column of the line that is on the air.
    fn tone(&self, column: usize) -> f32 {
        if self.quiet > 0 {
            return 0.0;
        }
        let dot = self.dot();
        let (row, sent) = (self.line / dot / ROW, self.line / dot % ROW);
        let rows = self.rows();
        let Some(text) = rows.get(row).filter(|_| sent < 7) else {
            return 0.0;
        };
        let across = (text.chars().count() * 6).saturating_sub(1) * dot;
        let left = self.size.0.saturating_sub(across) / 2;
        let Some(inside) = column.checked_sub(left).filter(|c| *c < across) else {
            return 0.0;
        };
        let place = inside / dot;
        let shape = text.chars().nth(place / 6).map_or([0; 7], letter);
        if place % 6 == 5 || shape[6 - sent] >> (4 - place % 6) & 1 == 0 {
            return 0.0;
        }
        // Weaker at the edges of a tone.
        let middle = (inside % dot) as f32 + 0.5 - dot as f32 / 2.0;
        1.0 - 0.45 * (middle / (dot as f32 / 2.0)).powi(2)
    }

    /// The next text begins at once if it changed, otherwise after the pause.
    fn take_text(&mut self, text: &str) {
        if self.next.0 != text {
            self.next = (text.into(), 0);
        }
        self.next.1 += 1;
        let pause = (self.dot() * PAUSE).max(self.size.1 / 3);
        let over = !self.stays && self.line >= self.dot() * self.high() + pause;
        let other = self.text != text && self.next.1 > WAITS;
        if self.text.is_empty() || over || other {
            let first = self.text.is_empty();
            self.text = text.into();
            self.line = 0;
            let free = self.size.1.saturating_sub(self.dot() * self.high());
            self.quiet = if self.stays && !first { free / 2 } else { 0 };
        }
    }

    fn push(&mut self, text: &str) {
        self.take_text(text);
        self.received += 1;
        let time = self.received as f32;
        let columns = self.size.0;
        // How strong it is rises and falls a little, as on shortwave.
        let fading = 0.9 + 0.1 * (time / 17.0).sin();
        let mut line: Vec<f32> = (0..columns)
            .map(|column| {
                let noise = 0.1 + 0.16 * self.random() * self.random();
                let tone = self.tone(column) * fading * (0.8 + 0.2 * self.random());
                noise.max(tone)
            })
            .collect();
        for (i, (place, width, strength, kind)) in SIGNALS.into_iter().enumerate() {
            let own = i as f32 * 1.7;
            let (mut middle, mut width) = (place * columns as f32, width);
            let on = match kind {
                Kind::Steady => 0.8 + 0.2 * (time / 23.0 + own).sin(),
                // Dots and dashes that never repeat in an obvious way.
                Kind::Morse => {
                    let beat = (time / 4.0 + own) as u32;
                    let pattern = beat.wrapping_mul(0x9e37_79b9) >> 29;
                    if pattern > 2 { 1.0 } else { 0.0 }
                }
                Kind::Voice => {
                    let word = (time / 21.0 + own).sin() + 0.5 * (time / 5.0).sin();
                    middle += 1.5 * (time / 3.0 + own).sin();
                    width *= 0.6 + 0.4 * self.random();
                    if word > -0.4 {
                        0.55 + 0.45 * self.random()
                    } else {
                        0.0
                    }
                }
            };
            let reach = (width * 3.0).ceil() as isize;
            for column in middle as isize - reach..=middle as isize + reach {
                let away = (column as f32 - middle) / width;
                let level = strength * on * (-away * away).exp();
                if let Some(there) = usize::try_from(column).ok().and_then(|c| line.get_mut(c)) {
                    *there = there.max(level);
                }
            }
        }
        if self.quiet > 0 {
            self.quiet -= 1;
        } else {
            self.line += 1;
        }
        self.lines.push_front(line);
        self.lines.truncate(self.size.1);
    }

    /// Whether the whole text is in the middle.
    fn is_there(&self, text: &str) -> bool {
        let high = self.dot() * self.high();
        self.text == text && self.line >= high + self.size.1.saturating_sub(high) / 2
    }

    /// Receives one more line and draws the picture again. If it `stays`, that ends when the text is in the middle.
    pub fn receive(
        &mut self,
        text: &str,
        stays: bool,
        palette: Palette,
        cx: &mut Context<Station>,
    ) {
        if self.size.0 == 0 {
            return;
        }
        self.stays = stays;
        if self.lines.is_empty() {
            // It was on before anybody looked. The text comes as the first thing after that.
            for _ in 0..self.size.1 {
                self.push("");
            }
            (self.text, self.line) = (String::new(), 0);
        }
        if stays && self.is_there(text) {
            return;
        }
        self.push(text);
        let colors = palette.table();
        let (columns, lines) = self.size;
        let mut pixels = Vec::with_capacity(columns * lines * 4);
        for line in 0..lines {
            for column in 0..columns {
                let level = self.lines.get(line).map_or(0.0, |l| l[column]);
                pixels.extend(colors[(level.clamp(0.0, 1.0) * 255.0) as usize]);
            }
        }
        let image = RgbaImage::from_raw(columns as u32, lines as u32, pixels);
        let image = image.map(|i| Arc::new(RenderImage::new(vec![Frame::new(i)])));
        if let Some(old) = std::mem::replace(&mut self.image, image) {
            cx.drop_image(old, None);
        }
    }

    /// The waterfall, and above it a spectrum of this height.
    pub fn view(&self, spectrum: f32) -> impl Styled + gpui::IntoElement + use<> {
        let image = self.image.clone();
        // The last lines together, so that the curve is calmer than each of them.
        let columns = self.lines.front().map_or(0, Vec::len);
        let count = self.lines.len().min(5) as f32;
        let curve: Vec<f32> = (0..columns)
            .map(|c| self.lines.iter().take(5).map(|l| l[c]).sum::<f32>() / count)
            .collect();
        canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                window.paint_quad(fill(bounds, rgb(hue().background)));
                let below = Bounds::new(
                    point(bounds.left(), bounds.top() + px(spectrum)),
                    size(bounds.size.width, bounds.size.height - px(spectrum)),
                );
                if let Some(image) = image {
                    let _ = window.paint_image(below, below, Corners::default(), image, 0, false);
                }
                if spectrum <= 0.0 || curve.len() < 2 {
                    return;
                }
                let step = bounds.size.width / (curve.len() - 1) as f32;
                let place = |i: usize| {
                    let high = px(curve[i] * spectrum * 0.92);
                    point(bounds.left() + step * i as f32, below.top() - high)
                };
                let mut area = PathBuilder::fill();
                area.move_to(below.origin);
                (0..curve.len()).for_each(|i| area.line_to(place(i)));
                area.line_to(point(bounds.right(), below.top()));
                area.close();
                let mut trace = PathBuilder::stroke(px(1.2));
                trace.move_to(place(0));
                (1..curve.len()).for_each(|i| trace.line_to(place(i)));
                if let Ok(area) = area.build() {
                    window.paint_path(area, clear(hue().text_strong, 0x18));
                }
                if let Ok(trace) = trace.build() {
                    window.paint_path(trace, rgb(hue().text_soft));
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last lines as text, the latest first.
    fn seen(fall: &Fall, count: usize) -> Vec<String> {
        let dots = |line: &Vec<f32>| -> String {
            let inner = line.len() / 8..line.len() * 7 / 8;
            let line = line[inner].iter();
            line.map(|l| if *l > 0.5 { '#' } else { ' ' }).collect()
        };
        fall.lines.iter().take(count).map(dots).collect()
    }

    #[test]
    fn a_text_can_be_read_in_the_waterfall() {
        let mut fall = Fall::default();
        fall.fit(120.0 * DOT, 40.0 * DOT);
        fall.text = "TA1L".into();
        let high = fall.dot() * 7;
        fall.text.clear();
        for _ in 0..high {
            fall.push("TA1L");
        }
        // The last line that was sent is the top of the letters: a full T, a gap, and the roof of the A.
        let lines = seen(&fall, high);
        let dot = fall.dot();
        assert!(lines[0].contains(&"#".repeat(5 * dot - 2)), "{lines:#?}");
        // The foot of the L is longer than that of the T.
        let foot = lines[high - 1].trim_end();
        assert!(foot.ends_with(&"#".repeat(5 * dot - 2)), "{lines:#?}");
        // And then it is quiet for a while.
        for _ in 0..high {
            fall.push("TA1L");
        }
        assert!(seen(&fall, high).iter().all(|l| !l.contains("###")));
    }

    #[test]
    fn another_text_waits_until_it_is_typed() {
        let mut fall = Fall::default();
        fall.fit(600.0, 300.0);
        fall.push("PERFECT SDR");
        for typed in ["T", "TA", "TA1", "TA1L"] {
            fall.push(typed);
            assert_eq!(fall.text, "PERFECT SDR");
        }
        (0..WAITS).for_each(|_| fall.push("TA1L"));
        assert_eq!(fall.text, "TA1L");
    }

    #[test]
    fn a_text_can_stay_in_the_middle() {
        let mut fall = Fall {
            stays: true,
            ..Fall::default()
        };
        fall.fit(900.0, 168.0);
        while !fall.is_there("TA1L") {
            fall.push("TA1L");
        }
        let high = fall.dot() * 7;
        let lines = seen(&fall, fall.size.1);
        let first = lines.iter().position(|l| l.contains("###")).unwrap();
        let last = lines.iter().rposition(|l| l.contains("###")).unwrap();
        assert_eq!(last - first + 1, high);
        assert!(
            first.abs_diff(fall.size.1 - 1 - last) <= 1,
            "{first} {last}"
        );
        assert!(!fall.is_there("TA1"));
        // Another text pushes it out before it is in the middle itself, even if it was only half received.
        (0..WAITS + 20).for_each(|_| fall.push("DL"));
        while !fall.is_there("K") {
            fall.push("K");
        }
        let high = fall.dot() * 7;
        let lines = seen(&fall, fall.size.1);
        let first = lines.iter().position(|l| l.contains("###")).unwrap();
        let last = lines.iter().rposition(|l| l.contains("###")).unwrap();
        assert!(last - first < high, "{first} {last}");
    }

    #[test]
    fn a_phone_shows_the_words_below_each_other() {
        let mut fall = Fall::default();
        fall.fit(390.0, 844.0);
        fall.push("PERFECT SDR");
        assert_eq!(fall.rows(), ["SDR", "PERFECT"]);
        assert!(fall.dot() >= 2);
        let high = fall.dot() * fall.high();
        (1..high).for_each(|_| fall.push("PERFECT SDR"));
        // The roof of the P is received last, and the foot of the S first.
        let lines = seen(&fall, high);
        assert!(lines[0].contains("###") && lines[high - 1].contains("###"));
        // Another size begins anew, so that nothing is left empty or squeezed.
        fall.fit(844.0, 390.0);
        assert!(fall.lines.is_empty());
        assert_eq!(fall.rows(), ["PERFECT SDR"]);
    }

    #[test]
    fn every_size_and_text_can_be_drawn() {
        for (width, height) in [(1.0, 1.0), (390.0, 90.0), (926.0, 60.0), (3840.0, 2160.0)] {
            for text in ["", " ", "A", "CQ DE EA8/TA1ABCDEF/QRP", "ÄÖ\u{1f4e1}"] {
                let mut fall = Fall::default();
                fall.fit(width, height);
                (0..80).for_each(|_| fall.push(text));
                assert_eq!(fall.lines.len(), fall.size.1.min(80), "{width} {text}");
            }
        }
    }
}
