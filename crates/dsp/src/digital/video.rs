// SPDX-License-Identifier: MPL-2.0

//! Text that is read in the waterfall itself: every column of points is a tone of its own, and the rows follow one after
//! the other. The idea is described in "Digimode identifiers" by Patrick Lindecker F6CTE; the sizes are ours.

use std::f64::consts::{PI, TAU};

use super::RATE;
use super::hell::{HEIGHT, points};

/// How the text lies in a waterfall that runs downwards, with the newest row on top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Side by side as in a book. Quick, but the power is shared by many tones.
    #[default]
    Across,
    /// One letter below the other. Narrow and strong, but it takes a second for each letter.
    Down,
}

/// Columns of a letter, and with the gap to the next one.
const COLUMNS: usize = 5;
const APART: usize = COLUMNS + 1;
/// Rows of a letter with the gap to the next one.
const DEEP: usize = HEIGHT + 1;
/// Hz between two columns.
const ACROSS: f64 = 8.0;
const DOWN: f64 = 16.0;
/// Seconds of a row.
const ROW: f64 = 0.18;
/// Seconds in which a point appears, and in which it vanishes.
const EDGE: f64 = 0.02;
/// Text that is wider than this in Hz is made narrower, so that it goes through the filter of a transmitter.
const WIDEST: f64 = 1_800.0;
const LONGEST: usize = 40;

/// How wide such a text is in Hz.
pub fn width(text: &str, way: Way) -> f64 {
    let count = text.trim().chars().count().min(LONGEST);
    match way {
        _ if count == 0 => 0.0,
        Way::Across => (count * APART - 1) as f64 * across(count),
        Way::Down => COLUMNS as f64 * DOWN,
    }
}

fn across(count: usize) -> f64 {
    ACROSS.min(WIDEST / (count * APART) as f64)
}

/// Sound at [`RATE`] that draws the text around `hz`. Never louder than 1. Empty if there is nothing to see.
pub fn sound(text: &str, hz: f64, way: Way) -> Vec<f32> {
    sound_as(text, hz, way, false)
}

/// The same upside down for a lower sideband, which turns it back.
pub fn sound_as(text: &str, hz: f64, way: Way, is_mirrored: bool) -> Vec<f32> {
    let text: String = text.trim().chars().take(LONGEST).collect();
    let (mut rows, apart) = rows(&text, way);
    // The oldest row is the lowest one.
    rows.reverse();
    let seconds = match way {
        // Closer tones need longer to be told apart.
        Way::Across => ROW.max(1.4 / apart),
        Way::Down => 0.12,
    };
    let count = (seconds * f64::from(RATE)) as usize;
    let mut sound = vec![0.0f32; rows.len() * count];
    let columns = rows.first().map_or(0, Vec::len);
    let side = if is_mirrored { -1.0 } else { 1.0 };
    for column in 0..columns {
        let beside = (column as f64 - (columns - 1) as f64 / 2.0) * apart;
        let step = (hz + side * beside) / f64::from(RATE);
        // With these phases the tones are never all at their highest together.
        let phase = 0.5 * (column * column) as f64 / columns as f64;
        let is_on = |row: usize| rows.get(row).is_some_and(|r| r[column]);
        for row in (0..rows.len()).filter(|r| is_on(*r)) {
            let (begins, ends) = (row == 0 || !is_on(row - 1), !is_on(row + 1));
            for i in 0..count {
                let edge = |far: usize| {
                    let part = (far as f64 / f64::from(RATE) / EDGE).min(1.0);
                    0.5 - 0.5 * (PI * part).cos()
                };
                let up = if begins { edge(i) } else { 1.0 };
                let down = if ends { edge(count - 1 - i) } else { 1.0 };
                let at = row * count + i;
                let turn = (step * at as f64 + phase).fract();
                sound[at] += (up * down * (TAU * turn).sin()) as f32;
            }
        }
    }
    let top = sound.iter().fold(0.0f32, |top, x| top.max(x.abs()));
    if top == 0.0 {
        return Vec::new();
    }
    sound.iter_mut().for_each(|x| *x *= 0.95 / top);
    sound
}

/// The points as they are to be seen, the upper row first, and the distance of the columns in Hz.
fn rows(text: &str, way: Way) -> (Vec<Vec<bool>>, f64) {
    let letters: Vec<Vec<bool>> = (text.chars())
        .map(|c| points(c.encode_utf8(&mut [0; 4]), HEIGHT))
        .collect();
    let point = |letter: &[bool], row: usize, column: usize| {
        column < COLUMNS && row < HEIGHT && letter[column * HEIGHT + HEIGHT - 1 - row]
    };
    match way {
        Way::Across => {
            let row = |row: usize| {
                let mut points: Vec<bool> = (letters.iter())
                    .flat_map(|l| (0..APART).map(move |column| point(l, row, column)))
                    .collect();
                points.pop();
                points
            };
            ((0..HEIGHT).map(row).collect(), across(letters.len().max(1)))
        }
        Way::Down => {
            let rows = letters.iter().flat_map(|l| {
                (0..DEEP).map(move |row| (0..COLUMNS).map(|c| point(l, row, c)).collect())
            });
            (rows.collect(), DOWN)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a waterfall shows of a sound, with the newest row on top.
    fn seen(sound: &[f32], hz: f64, columns: usize, rows: usize, apart: f64) -> Vec<String> {
        let long = sound.len() / rows;
        let level = |row: usize, column: usize| {
            let hz = hz + (column as f64 - (columns - 1) as f64 / 2.0) * apart;
            let part = &sound[row * long..][..long];
            let (mut x, mut y) = (0.0, 0.0);
            for (i, s) in part.iter().enumerate() {
                let turn = TAU * (hz * i as f64 / f64::from(RATE)).fract();
                let window = 0.5 - 0.5 * (TAU * i as f64 / long as f64).cos();
                x += f64::from(*s) * window * turn.cos();
                y += f64::from(*s) * window * turn.sin();
            }
            x.hypot(y)
        };
        let levels: Vec<Vec<f64>> = (0..rows)
            .map(|row| (0..columns).map(|column| level(row, column)).collect())
            .collect();
        let top = levels.iter().flatten().fold(0.0f64, |a, b| a.max(*b));
        let line = |row: &Vec<f64>| -> String {
            let points = row.iter().map(|l| if *l > 0.6 * top { '#' } else { ' ' });
            points.collect()
        };
        levels.iter().rev().map(line).collect()
    }

    #[test]
    fn draws_letters_across() {
        let sound = sound("tl", 1_500.0, Way::Across);
        assert!(sound.iter().all(|x| x.abs() < 1.0));
        let wanted = [
            "##### #    ",
            "  #   #    ",
            "  #   #    ",
            "  #   #    ",
            "  #   #    ",
            "  #   #    ",
            "  #   #####",
        ];
        assert_eq!(seen(&sound, 1_500.0, 11, 7, ACROSS), wanted);
        // Turned around for a lower sideband.
        let mirrored = sound_as("tl", 1_500.0, Way::Across, true);
        let turned = wanted.map(|line| line.chars().rev().collect::<String>());
        assert_eq!(seen(&mirrored, 1_500.0, 11, 7, ACROSS), turned);
    }

    #[test]
    fn draws_letters_below_each_other() {
        let sound = sound("tl", 1_000.0, Way::Down);
        let seen = seen(&sound, 1_000.0, 5, 16, DOWN);
        assert_eq!((seen[0].as_str(), seen[6].as_str()), ("#####", "  #  "));
        assert_eq!((seen[8].as_str(), seen[14].as_str()), ("#    ", "#####"));
        assert_eq!((seen[7].as_str(), seen[15].as_str()), ("     ", "     "));
        assert_eq!(width("tl", Way::Down), 80.0);
    }

    #[test]
    fn stays_narrow_and_leaves_out_nothing_to_see() {
        assert!(sound("  \u{e7} ", 1_500.0, Way::Across).is_empty());
        assert!(sound("", 1_500.0, Way::Down).is_empty());
        for text in ["Q1ABC", "Q1ABC OLIVIA 32/1000", &"X".repeat(60)] {
            let seconds = sound(text, 1_500.0, Way::Across).len() as f64 / f64::from(RATE);
            assert!(
                width(text, Way::Across) <= WIDEST && seconds < 2.5,
                "{text} {seconds}"
            );
        }
    }
}
