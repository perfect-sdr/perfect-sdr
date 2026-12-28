// SPDX-License-Identifier: MPL-2.0

//! The waterfall as a landscape: the newest row in front, strong signals as hills.
//!
//! GPUI has no way to run own programs on the graphics card, so the picture is computed. That happens beside the thread
//! that draws the window, which only shows the latest picture and never waits for the next one. The graphics card
//! stretches the picture if it has fewer points than its place.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use gpui::{App, RenderImage, Window};

use super::{Row, Scope, Treat, View, picture};

/// Rows that are shown, and how much smaller the far end is.
const DEPTH: usize = 220;
pub const FAR: f32 = 1.4;
/// Part of the height that lies above the ground.
const SKY: f32 = 0.3;
/// Points of the largest picture.
const MOST: f32 = 1.2e6;
/// The spectra do not come evenly. A row waits so long that the landscape can glide without stopping for the next one.
const LAG: Duration = Duration::from_millis(30);

/// What a picture was made with: the place between the rows, its size and the colors.
type Key = (f64, (u32, u32), View);

#[derive(Default)]
pub struct Relief {
    shown: Option<(Key, Arc<RenderImage>)>,
    /// The picture that is being made, and what will come back with it.
    next: Option<Receiver<(Key, Arc<RenderImage>, Lines)>>,
    lines: Lines,
}

/// A row as it is needed here.
struct Slice {
    number: u64,
    row: Row,
}

/// What the levels of a row depend on: the part of the band, and what is done to them.
type Basis = (f64, f64, u32, Treat, Option<(f32, f32)>);

/// The levels of the rows for each column. They stay the same while the picture shows the same part of the band.
#[derive(Default)]
struct Lines {
    view: Option<Basis>,
    rows: VecDeque<(u64, Vec<f32>)>,
}

impl Lines {
    fn update(&mut self, view: &View, rows: &[Slice]) {
        // The amplifier brings everything to the level of the noise, which goes with the sliders.
        let level = (view.treat.gain > 0.0).then_some((view.floor, view.reach));
        let now = Some((view.center, view.span, view.width, view.treat, level));
        if self.view != now {
            self.view = now;
            self.rows.clear();
        }
        let mut old = std::mem::take(&mut self.rows);
        // Both begin with the newest one, so everything that is missing comes before what is known already.
        let is_known = |row: &Slice| old.iter().any(|o| o.0 == row.number);
        let new = rows.iter().position(is_known).unwrap_or(rows.len());
        let last = rows.last().map_or(0, |r| r.number);
        old.retain(|o| o.0 >= last && rows.get(new).is_some_and(|r| o.0 <= r.number));
        // Some rows before them, because levels can be averages over time.
        let from = (new + view.treat.rows - 1).min(rows.len());
        let upwards: Vec<&Row> = rows[..from].iter().rev().map(|r| &r.row).collect();
        let lines = view.treat.lines(view, &upwards, from - new);
        for (row, line) in rows[..new].iter().zip(lines.into_iter().rev()) {
            let levels = line.into_iter().map(|l| l.unwrap_or(f32::MIN));
            self.rows.push_back((row.number, levels.collect()));
        }
        self.rows.extend(old);
    }
}

impl Relief {
    /// Forgets the rows, because they are gone. The picture stays until there is a new one.
    pub fn clear(&mut self) {
        self.next = None;
        self.lines = Lines::default();
    }

    /// Something else is shown now.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        if let Some((_, old)) = self.shown.take() {
            cx.drop_image(old, Some(window));
            self.clear();
        }
    }
}

impl Scope {
    /// The number of the row at the front edge. Between two rows it is not a whole number.
    fn front(&self) -> f64 {
        let newest = self.head() as f64 - 1.0;
        if self.past.is_some() {
            return newest;
        }
        let late = (self.row_time + LAG).as_secs_f64() - self.last_row.elapsed().as_secs_f64();
        newest - (late / self.row_time.as_secs_f64()).max(0.0)
    }

    /// The latest picture for a place of this height.
    pub(super) fn draw_relief(
        &mut self,
        view: View,
        height: u32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        match self.relief_picture.next.as_ref().map(|n| n.try_recv()) {
            Some(Ok((key, image, lines))) => {
                self.relief_picture.next = None;
                self.relief_picture.lines = lines;
                if let Some((_, old)) = self.relief_picture.shown.replace((key, image)) {
                    cx.drop_image(old, Some(window));
                }
            }
            Some(Err(TryRecvError::Disconnected)) => self.relief_picture.next = None,
            _ => {}
        }
        let scale = (MOST / (view.width as f32 * height as f32)).sqrt().min(1.0);
        let less = |n: u32| ((n as f32 * scale) as u32).max(1);
        let size = (less(view.width), less(height));
        let view = View {
            width: size.0,
            ..view
        };
        let oldest = self.count - self.rows.len() as u64;
        let front = self.front().max(oldest as f64);
        let key = (front, size, view);
        let same = self
            .relief_picture
            .shown
            .as_ref()
            .is_some_and(|s| s.0 == key);
        if !same && self.relief_picture.next.is_none() && !self.rows.is_empty() {
            // The one in front of the edge is needed too.
            let top = (front.ceil() as u64).min(self.count - 1);
            let rows = (oldest..=top).rev().take(DEPTH + 1).map(|number| {
                let row = self.rows[(number - oldest) as usize].clone();
                Slice { number, row }
            });
            let rows: Vec<Slice> = rows.collect();
            let mut lines = std::mem::take(&mut self.relief_picture.lines);
            // Asked for here, because another thread knows neither the theme nor the person's own colors.
            let table = view.palette.table();
            let make = move || {
                lines.update(&view, &rows);
                let pixels = landscape(&view, &table, size.1 as usize, front, &rows, &lines);
                (key, picture(size.0, size.1, pixels), lines)
            };
            if self.relief_picture.shown.is_none() {
                // Nothing to show meanwhile.
                let (key, image, lines) = make();
                self.relief_picture.shown = Some((key, image));
                self.relief_picture.lines = lines;
            } else {
                let (sender, next) = channel();
                self.relief_picture.next = Some(next);
                cx.background_executor()
                    .spawn(async move {
                        // Nobody waits any more if the view was closed.
                        let _ = sender.send(make());
                    })
                    .detach();
            }
        }
        self.relief_picture.shown.as_ref().map(|s| s.1.clone())
    }
}

/// The pixels for the rows, of which the newest comes first.
fn landscape(
    view: &View,
    table: &[[u8; 4]],
    height: usize,
    front: f64,
    rows: &[Slice],
    lines: &Lines,
) -> Vec<u8> {
    let (w, h) = (view.width as usize, height as f32);
    // Bright colors stand before a bright sky, into which the distance fades. Otherwise it is black.
    let bright = table[0][..3].iter().all(|c| *c > 128);
    let sky = match bright {
        true => table[0],
        false => [0, 0, 0, 255],
    };
    // Column after column, because every hill is drawn as upright lines.
    let mut turned = vec![sky; w * height];
    // Everything below this line is already covered by something nearer, and the pixel above it in part by the hill
    // that ends there: how much of it, and its color.
    let mut covered = vec![(height, 0.0f32, [0.0f32; 3]); w];
    let part = front.fract() as f32;
    let shade = |i: usize| {
        let colors = rows[i].row.colors;
        let levels = lines.rows[i].1.iter();
        levels.map(move |l| view.shade(colors, *l))
    };
    let mut shades: Vec<f32> = Vec::with_capacity(w);
    for i in 0..rows.len() {
        // How many rows it lies behind the edge. One that is still in front of it has begun to push away the one behind.
        let back = (front - rows[i].number as f64) as f32;
        shades.clear();
        if back >= 0.0 {
            shades.extend(shade(i));
        } else if i + 1 < rows.len() {
            shades.extend(shade(i).zip(shade(i + 1)).map(|(a, b)| b + (a - b) * part));
        } else {
            continue;
        }
        let depth = back.max(0.0) / (DEPTH - 1) as f32;
        if depth > 1.0 {
            break;
        }
        let far = 1.0 + (FAR - 1.0) * depth;
        // The inverse of `distance`.
        let near = (1.0 / far - 1.0 / FAR) / (1.0 - 1.0 / FAR);
        let ground = h * SKY + (h - 1.0 - h * SKY) * near;
        let (tall, haze) = (h * 0.36 / far, 1.0 - 0.45 * depth);
        let middle = w as f32 / 2.0;
        for (x, (end, hidden, edge)) in covered.iter_mut().enumerate() {
            let u = middle + (x as f32 - middle) * far;
            if u < 0.0 || u >= w as f32 {
                continue;
            }
            let u = u as usize;
            let level = shades[u];
            let top = (ground - tall * level).max(0.0);
            if top >= *end as f32 - *hidden {
                continue;
            }
            // Light from the left, and haze in the distance.
            let slope = level - shades[u.saturating_sub(2)];
            let light = (1.0 + slope * 1.6).clamp(0.55, 1.35);
            let color = table[(level * 255.0) as usize];
            let color = [0, 1, 2].map(|i| match bright {
                true => {
                    let lit = (color[i] as f32 * light.sqrt()).min(255.0);
                    lit * haze + sky[i] as f32 * (1.0 - haze)
                }
                false => ((color[i] as f32 + 13.0) * light * haze).min(255.0),
            });
            let last = top as usize;
            let cover = (last + 1) as f32 - top;
            let mix = |a: f32| [0, 1, 2].map(|i| edge[i] * a + color[i] * (1.0 - a));
            if last + 1 == *end {
                // Ends in the same pixel, a little higher.
                (*edge, *hidden) = (mix(*hidden / cover), cover);
                continue;
            }
            let column = &mut turned[x * height..(x + 1) * height];
            if *end > 0 {
                column[*end - 1] = bytes(mix(*hidden));
            }
            column[last + 1..*end - 1].fill(bytes(color));
            (*end, *hidden, *edge) = (last + 1, cover, color);
        }
    }
    for (x, (end, hidden, edge)) in covered.iter().enumerate() {
        if let Some(y) = end.checked_sub(1) {
            turned[x * height + y] = bytes(edge.map(|c| c * hidden));
        }
    }
    // In blocks that fit into the fast memory.
    const BLOCK: usize = 16;
    let mut pixels = vec![0; w * height * 4];
    for (block, lines) in pixels.chunks_mut(w * 4 * BLOCK).enumerate() {
        for from in (0..w).step_by(BLOCK) {
            for (y, line) in lines.chunks_exact_mut(w * 4).enumerate() {
                let y = block * BLOCK + y;
                let line = &mut line[from * 4..(from + BLOCK).min(w) * 4];
                for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
                    pixel.copy_from_slice(&turned[(from + x) * height + y]);
                }
            }
        }
    }
    pixels
}

fn bytes(color: [f32; 3]) -> [u8; 4] {
    [color[0] as u8, color[1] as u8, color[2] as u8, 255]
}

/// How far away the ground is at a height between 0 (top) and 1; 1 is the front.
pub fn distance(y: f32) -> f32 {
    let near = ((y - SKY) / (1.0 - SKY)).clamp(0.0, 1.0);
    1.0 / (1.0 / FAR + near * (1.0 - 1.0 / FAR))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::Palette;

    const VIEW: View = View {
        center: 100e6,
        span: 1e6,
        width: 200,
        palette: Palette::Gray,
        version: 0,
        floor: -100.0,
        reach: 50.0,
        sliders: (0.0, 1.0),
        treat: Treat::PLAIN,
    };

    /// Quiet rows, of which one has a strong signal in the middle.
    fn rows(count: u64, strong: u64) -> Vec<Slice> {
        let row = |number| {
            let mut levels = vec![-95.0; 1000];
            if number == strong {
                levels[450..550].fill(-55.0);
            }
            Slice {
                number,
                row: Row {
                    time: std::time::Instant::now(),
                    center: 100e6,
                    rate: 1e6,
                    levels: Arc::new(levels),
                    colors: None,
                },
            }
        };
        (0..count).rev().map(row).collect()
    }

    /// Where the hill in the middle begins, from the top.
    fn hill(front: f64, rows: &[Slice]) -> f32 {
        let mut lines = Lines::default();
        lines.update(&VIEW, rows);
        let pixels = landscape(&VIEW, &VIEW.palette.table(), 300, front, rows, &lines);
        assert_eq!(pixels.len(), 200 * 300 * 4);
        assert!(pixels.chunks(4).all(|p| p[3] == 255));
        let bright = |y: usize| pixels[(y * 200 + 100) * 4] > 90;
        (0..300).find(|y| bright(*y)).map_or(300.0, |y| y as f32)
    }

    #[test]
    fn hills_glide_away() {
        let rows = rows(40, 20);
        let places: Vec<f32> = (0..60)
            .map(|n| hill(22.0 + n as f64 * 0.25, &rows))
            .collect();
        for pair in places.windows(2) {
            let step = pair[0] - pair[1];
            assert!((0.0..=2.0).contains(&step), "{places:?}");
        }
        assert!(places[0] - places[59] > 10.0, "{places:?}");
    }

    #[test]
    fn a_new_row_rises_at_the_edge() {
        let rows = rows(40, 39);
        let places: Vec<f32> = (0..=10)
            .map(|n| hill(38.0 + n as f64 / 10.0, &rows))
            .collect();
        assert_eq!(places[0], 300.0);
        assert!(places.windows(2).all(|p| p[1] <= p[0]), "{places:?}");
        assert!(places[10] < 230.0, "{places:?}");
    }

    #[test]
    fn bright_colors_have_a_bright_sky() {
        let rows = rows(40, 20);
        let mut lines = Lines::default();
        lines.update(&VIEW, &rows);
        let top = |name: &str| {
            let table = Palette::named(name).table();
            landscape(&VIEW, &table, 300, 39.0, &rows, &lines)[0]
        };
        assert_eq!((top("Paper"), top("Gray")), (255, 0));
    }

    #[test]
    fn keeps_the_lines_it_has() {
        let mut lines = Lines::default();
        let all = rows(30, 3);
        lines.update(&VIEW, &all[5..]);
        lines.rows.iter_mut().for_each(|r| r.1[0] = 7.0);
        lines.update(&VIEW, &all[..20]);
        let numbers: Vec<u64> = lines.rows.iter().map(|r| r.0).collect();
        assert_eq!(numbers, (10..30).rev().collect::<Vec<_>>());
        let kept = lines.rows.iter().filter(|r| r.1[0] == 7.0).count();
        assert_eq!(kept, 15);
        // Another part of the band needs all of them again.
        let moved = View {
            center: 100.1e6,
            ..VIEW
        };
        lines.update(&moved, &all[..20]);
        assert!(lines.rows.iter().all(|r| r.1[0] != 7.0));
    }
}
