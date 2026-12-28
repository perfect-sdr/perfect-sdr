// SPDX-License-Identifier: MPL-2.0

//! Memories and quick marks at their frequencies, in the same part of the waterfall as the callsigns of stations.
//! What finds no free place there is left out.

use gpui::{FontWeight, Pixels, Point, SharedString, TextAlign, TextRun, font, point, px, rgb};

use super::{GUTTER, Pen, Scope, clear, hue, spots, theme};

/// The part of the waterfall they may take, a little more than the callsigns, which come first.
const PART: f32 = 0.5;
/// Longer names are cut.
const LONGEST: usize = 24;

/// Something the person has saved.
#[derive(Clone)]
pub struct Saved {
    /// Where it arrives at the radio, in Hz.
    pub hz: f64,
    pub name: SharedString,
    /// What a click takes, see `favorites.rs`.
    pub key: String,
    /// Height of the letters.
    pub size: f32,
    pub quick: bool,
}

/// Left, top, width and height of a name in the scope.
pub(super) type Place = (f32, f32, f32, f32);
pub(super) type Drawn = (Place, String);

fn meet(a: &Place, b: &Place) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// The first free row for a name, if there is one.
fn free(taken: &[Place], (left, width): (f32, f32), row: f32, rows: usize) -> Option<f32> {
    let tops = (0..rows).map(|i| 3.0 + i as f32 * row);
    tops.into_iter().find(|top| {
        let place = (left, *top, width, row - 1.0);
        !taken.iter().any(|t| meet(t, &place))
    })
}

fn short(name: &str) -> String {
    match name.chars().count() > LONGEST {
        true => name.chars().take(LONGEST - 1).chain(['\u{2026}']).collect(),
        false => name.into(),
    }
}

impl Scope {
    /// Draws them between the callsigns, from `below` on, where the waterfall begins.
    pub(super) fn draw_marks(
        pen: &mut Pen,
        marks: &[Saved],
        flags: &[spots::Drawn],
        x_of: impl Fn(f64) -> f32,
        right: f32,
        (below, height): (f32, f32),
    ) -> Vec<Drawn> {
        let mut taken: Vec<Place> = flags
            .iter()
            .map(|f| (f.0, f.1 - below, f.2, spots::ROW - 1.0))
            .collect();
        let mut drawn = Vec::new();
        for mark in marks {
            let x = x_of(mark.hz).round();
            if !(GUTTER..right).contains(&x) {
                continue;
            }
            let color = if mark.quick {
                hue().text_strong
            } else {
                hue().accent
            };
            let text: SharedString = short(&crate::words::t(mark.name.clone())).into();
            let run = TextRun {
                len: text.len(),
                font: gpui::Font {
                    weight: FontWeight::MEDIUM,
                    ..font(theme().font.clone())
                },
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let system = pen.window.text_system();
            let line = system.shape_line(text, px(mark.size), &[run], None);
            let (width, row) = (f32::from(line.width()) + 9.0, mark.size + 6.0);
            let left = if x + width > right { x - width } else { x };
            let rows = (height * PART / row).max(0.0) as usize;
            let Some(top) = free(&taken, (left, width), row, rows) else {
                continue;
            };
            taken.push((left, top, width, row - 1.0));
            let top = below + top;
            // A short line at the upper edge, so that it does not cross the names above.
            pen.rect(x, below, 1.0, 5.0, rgb(color));
            pen.rect(left, top, width, row - 2.0, clear(theme().plot, 0xd8));
            pen.rect(x.min(right - 2.0), top, 2.0, row - 2.0, rgb(color));
            let origin = point(px(pen.left + left + 5.0), px(pen.top + top));
            let _ = line.paint(
                origin,
                px(row - 2.0),
                TextAlign::Left,
                None,
                pen.window,
                pen.cx,
            );
            drawn.push(((left, top, width, row - 1.0), mark.key.clone()));
        }
        drawn
    }

    /// What the mark at this place takes.
    pub fn mark_at(&self, position: Point<Pixels>) -> Option<String> {
        let x = f32::from(position.x - self.bounds.origin.x);
        let y = f32::from(position.y - self.bounds.origin.y);
        let hit = |d: &&Drawn| {
            let (left, top, width, height) = d.0;
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        };
        self.drawn_marks.iter().find(hit).map(|d| d.1.clone())
    }

    #[cfg(test)]
    pub fn mark_places(&self) -> Vec<Place> {
        let flags = self.flags.iter().map(|f| (f.0, f.1, f.2, spots::ROW - 1.0));
        flags.chain(self.drawn_marks.iter().map(|d| d.0)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_lies_on_something_else() {
        let mut taken = vec![(10.0, 3.0, 50.0, 16.0)];
        for (left, width) in [(20.0, 40.0), (70.0, 30.0), (0.0, 90.0), (15.0, 10.0)] {
            if let Some(top) = free(&taken, (left, width), 18.0, 3) {
                taken.push((left, top, width, 17.0));
            }
        }
        for (i, a) in taken.iter().enumerate() {
            assert!(!taken[i + 1..].iter().any(|b| meet(a, b)), "{taken:?}");
        }
        assert_eq!(taken.len(), 4);
        assert_eq!(free(&[], (0.0, 10.0), 18.0, 0), None);
    }

    #[test]
    fn long_names_are_cut() {
        assert_eq!(short("Relay"), "Relay");
        assert_eq!(short(&"x".repeat(40)).chars().count(), LONGEST);
    }
}
