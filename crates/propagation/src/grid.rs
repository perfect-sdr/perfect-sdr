// SPDX-License-Identifier: MPL-2.0

//! Values for the whole earth in rows and columns: where there is aurora, and where the lowest layer of the ionosphere
//! swallows shortwave.

use serde_json::Value;

use crate::Point;
use crate::space::moment;

#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// The moment it is for.
    pub time: f64,
    /// Place of the first value, in the middle of its cell. Rows go north and columns east.
    pub south: f64,
    pub west: f64,
    /// Height and width of a cell in degrees.
    pub step: (f64, f64),
    pub columns: usize,
    pub values: Vec<f32>,
}

impl Grid {
    pub fn rows(&self) -> usize {
        self.values.len() / self.columns.max(1)
    }

    pub fn value(&self, row: usize, column: usize) -> f32 {
        self.values
            .get(row * self.columns + column)
            .copied()
            .unwrap_or(0.0)
    }

    /// The value of the cell around a place.
    pub fn at(&self, (latitude, longitude): Point) -> f32 {
        let row = ((latitude - self.south) / self.step.0).round();
        let row = (row.max(0.0) as usize).min(self.rows().saturating_sub(1));
        let column = ((longitude - self.west).rem_euclid(360.0) / self.step.1).round();
        self.value(row, column as usize % self.columns.max(1))
    }

    pub fn most(&self) -> f32 {
        self.values.iter().copied().fold(0.0, f32::max)
    }

    /// Cells of a row with values that `pick` puts into the same step, as first and last column. Step 0 is left out.
    pub fn runs(&self, row: usize, pick: impl Fn(f32) -> u8) -> Vec<(usize, usize, u8)> {
        let mut runs: Vec<(usize, usize, u8)> = Vec::new();
        for column in 0..self.columns {
            let step = pick(self.value(row, column));
            match runs.last_mut() {
                Some(last) if last.2 == step => last.1 = column,
                _ => runs.push((column, column, step)),
            }
        }
        runs.retain(|r| r.2 > 0);
        runs
    }
}

/// Reads `ovation_aurora_latest.json`: how likely aurora is straight above, in percent, for the next half hour.
pub fn read_aurora(json: &str) -> Option<Grid> {
    let all: Value = serde_json::from_str(json).ok()?;
    let time = moment(all.get("Forecast Time")?.as_str()?)?;
    let (columns, rows) = (360, 181);
    let mut values = vec![0.0; columns * rows];
    let mut count = 0;
    for entry in all.get("coordinates")?.as_array()? {
        let number = |i: usize| entry.get(i)?.as_f64();
        let (longitude, latitude, value) = (number(0)?, number(1)?, number(2)?);
        let row = latitude + 90.0;
        if (0.0..rows as f64).contains(&row) {
            let column = longitude.rem_euclid(360.0) as usize % columns;
            values[row as usize * columns + column] = value as f32;
            count += 1;
        }
    }
    (count > 0).then_some(Grid {
        time,
        south: -90.0,
        west: 0.0,
        step: (1.0, 1.0),
        columns,
        values,
    })
}

/// Reads `drap_global_frequencies.txt`: the highest frequency in MHz that is weakened by 1 dB on its way straight up.
pub fn read_absorption(text: &str) -> Option<Grid> {
    let valid = text.lines().find_map(|l| l.split_once("Valid At :"))?.1;
    let time = moment(valid.trim().trim_end_matches(" UTC"))?;
    let numbers = |text: &str| -> Vec<f64> {
        let cells = text.split_whitespace();
        cells.map_while(|c| c.parse().ok()).collect()
    };
    let lines = || text.lines().filter(|l| !l.starts_with('#'));
    let longitudes = lines().map(numbers).find(|n| n.len() > 10)?;
    // From the north to the south in the file.
    let mut rows: Vec<(f64, Vec<f64>)> = lines()
        .filter_map(|line| {
            let (latitude, values) = line.split_once('|')?;
            Some((latitude.trim().parse().ok()?, numbers(values)))
        })
        .filter(|r| r.1.len() == longitudes.len())
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (first, second) = (rows.first()?, rows.get(1)?);
    Some(Grid {
        time,
        south: first.0,
        west: longitudes[0],
        step: (second.0 - first.0, longitudes[1] - longitudes[0]),
        columns: longitudes.len(),
        values: rows.iter().flat_map(|r| &r.1).map(|v| *v as f32).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_aurora() {
        let json = r#"{"Observation Time": "2026-12-24T00:00:00Z", "Forecast Time": "2026-12-24T01:00:00Z",
            "coordinates": [[0, -90, 6], [20, 69, 45], [359, 69, 30], [21, 69, 45]]}"#;
        let grid = read_aurora(json).unwrap();
        assert_eq!(grid.time, 1_798_074_000.0);
        assert_eq!(grid.at((69.2, 20.3)), 45.0);
        assert_eq!(grid.at((69.2, -1.0)), 30.0);
        assert_eq!((grid.at((41.0, 29.0)), grid.most()), (0.0, 45.0));
        let runs = grid.runs(159, |v| u8::from(v > 10.0) * 2);
        assert_eq!(runs, [(20, 21, 2), (359, 359, 2)]);
        assert!(read_aurora("{}").is_none());
    }

    #[test]
    fn reads_the_absorption() {
        let head: Vec<String> = (0..90).map(|i| format!("{}", i * 4 - 178)).collect();
        let row = |latitude: i32, value: f32| {
            let cells: Vec<String> = (0..90).map(|_| format!("{value:.1}")).collect();
            format!(" {latitude} |  {}\n", cells.join("  "))
        };
        let text = format!(
            "# Product: D-Region Absorption\n# Product Valid At : 2026-12-24 00:31 UTC\n#\n      {}\n{}\n{}{}",
            head.join(" "),
            "-".repeat(40),
            row(89, 0.0),
            row(87, 7.5)
        );
        let grid = read_absorption(&text).unwrap();
        assert_eq!(grid.time, 1_798_072_260.0);
        assert_eq!((grid.rows(), grid.columns, grid.step), (2, 90, (2.0, 4.0)));
        assert_eq!((grid.at((87.4, 179.0)), grid.at((90.0, 0.0))), (7.5, 0.0));
        assert!(read_absorption("<html>").is_none());
    }
}
