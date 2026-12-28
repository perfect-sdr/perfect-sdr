// SPDX-License-Identifier: MPL-2.0

//! Callsigns at their frequencies, over the newest rows of the waterfall.

use gpui::{Pixels, Point, SharedString, TextAlign};

use super::{GUTTER, Pen, Scope, clear, theme};

/// Height of a row of names.
pub(super) const ROW: f32 = 17.0;
/// More rows would hide the signals.
const ROWS: usize = 7;
/// The part of the waterfall they may take.
const PART: f32 = 0.4;

/// A station on the air.
#[derive(Clone)]
pub struct Flag {
    /// Where it arrives at the radio, in Hz.
    pub hz: f64,
    /// Where it sends.
    pub on_air: f64,
    pub call: SharedString,
    pub color: u32,
}

/// A name as it was drawn last: its left, top and width in the scope, the frequency on the air and the callsign.
pub(super) type Drawn = (f32, f32, f32, f64, SharedString);

/// Puts names of this place and width into rows, so that none covers another. Those that find no place are left out.
fn rows(names: &[(f32, f32)], count: usize) -> Vec<Option<usize>> {
    let mut taken: Vec<Vec<(f32, f32)>> = vec![Vec::new(); count];
    let place = |(left, width): &(f32, f32)| {
        let free = |row: &Vec<(f32, f32)>| {
            row.iter()
                .all(|t| left + width <= t.0 || t.0 + t.1 <= *left)
        };
        let row = taken.iter().position(free)?;
        taken[row].push((*left, *width));
        Some(row)
    };
    names.iter().map(place).collect()
}

impl Scope {
    /// Draws them from `below` on, where the waterfall begins. The first ones matter most.
    pub(super) fn draw_flags(
        pen: &mut Pen,
        flags: &[Flag],
        x_of: impl Fn(f64) -> f32,
        right: f32,
        (below, height): (f32, f32),
    ) -> Vec<Drawn> {
        let inside = |x: f32| (GUTTER..right).contains(&x);
        let count = ((height * PART / ROW) as usize).min(ROWS);
        let mut names = Vec::new();
        for flag in flags.iter().filter(|f| inside(x_of(f.hz))) {
            let (x, width) = (x_of(flag.hz).round(), pen.width(&flag.call) + 9.0);
            // At the right edge the name stands on the other side of its line.
            let left = if x + width > right { x - width } else { x };
            names.push((left, width, x, flag));
        }
        let widths: Vec<_> = names.iter().map(|n| (n.0, n.1)).collect();
        let mut drawn = Vec::new();
        for ((left, width, x, flag), row) in names.into_iter().zip(rows(&widths, count)) {
            let Some(row) = row else { continue };
            let top = below + 3.0 + row as f32 * ROW;
            pen.rect(
                x,
                below,
                1.0,
                top - below + ROW - 2.0,
                clear(flag.color, 0xb0),
            );
            pen.rect(left, top, width, ROW - 2.0, clear(theme().plot, 0xd8));
            pen.text(
                &flag.call,
                left + 5.0,
                top + 11.0,
                TextAlign::Left,
                gpui::rgb(flag.color),
            );
            drawn.push((left, top, width, flag.on_air, flag.call.clone()));
        }
        drawn
    }

    /// The name at this place: callsign and frequency on the air.
    pub fn flag_at(&self, position: Point<Pixels>) -> Option<(SharedString, f64)> {
        let x = f32::from(position.x - self.bounds.origin.x);
        let y = f32::from(position.y - self.bounds.origin.y);
        let hit = |d: &&Drawn| (d.0..d.0 + d.2).contains(&x) && (d.1..d.1 + ROW).contains(&y);
        self.flags.iter().find(hit).map(|d| (d.4.clone(), d.3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_get_their_own_place() {
        let names = [
            (10.0, 50.0),
            (40.0, 50.0),
            (60.0, 30.0),
            (45.0, 50.0),
            (100.0, 20.0),
        ];
        assert_eq!(rows(&names, 2), [Some(0), Some(1), Some(0), None, Some(0)]);
        assert_eq!(rows(&names, 0), [None; 5]);
    }
}
