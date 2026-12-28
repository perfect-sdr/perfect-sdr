// SPDX-License-Identifier: MPL-2.0

//! The scales of the charts of the passes, the same on the screen and on paper.

use super::tables::{AZIMUTH, CURVE, DISTANCE, HEIGHT, SWAP, Spot};
use crate::station::Station;

/// What a curve shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Curve {
    Elevation,
    Azimuth,
    Height,
    Distance,
}

impl Curve {
    pub fn label(self) -> &'static str {
        match self {
            Curve::Elevation => "Elevation",
            Curve::Azimuth => AZIMUTH,
            Curve::Height => HEIGHT,
            Curve::Distance => DISTANCE,
        }
    }
}

/// A scale with a line at every step.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Axis {
    pub low: f64,
    pub high: f64,
    pub step: f64,
}

impl Axis {
    /// The smallest scale with whole steps that has all of these, with about four steps.
    fn around(values: impl Iterator<Item = f64>) -> Self {
        let (low, high) = values.fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        if low > high {
            return Self {
                low: 0.0,
                high: 1.0,
                step: 1.0,
            };
        }
        let rough = ((high - low) / 3.0).max(1.0);
        let ten = 10f64.powf(rough.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].map(|n| n * ten);
        let step = step.into_iter().find(|s| *s >= rough).unwrap_or(rough);
        let low = (low / step).floor() * step;
        let high = ((high / step).ceil() * step).max(low + step);
        Self { low, high, step }
    }

    /// Where a value is, from 0 at the bottom to 1 at the top.
    pub fn place(&self, value: f64) -> f32 {
        ((value - self.low) / (self.high - self.low)) as f32
    }

    pub fn steps(&self) -> Vec<f64> {
        let count = ((self.high - self.low) / self.step).round() as usize;
        (0..=count)
            .map(|i| self.low + i as f64 * self.step)
            .collect()
    }
}

/// A curve with its scale, and cut where it jumps from north to north.
pub struct Line {
    pub curve: Curve,
    pub axis: Axis,
    pub unit: &'static str,
    /// Time from 0 to 1 and the height on the scale.
    pub parts: Vec<Vec<(f32, f32)>>,
}

impl Line {
    pub fn label(&self, value: f64) -> String {
        match self.unit {
            "°" => format!("{value:.0}°"),
            _ => format!("{value:.0}"),
        }
    }

    /// What stands above the scale.
    pub fn name(&self) -> String {
        match self.unit {
            "°" => self.curve.label().into(),
            unit => format!("{}, {unit}", self.curve.label()),
        }
    }
}

/// The large curve of a pass, and the second one.
pub struct Chart {
    pub from: f64,
    pub to: f64,
    pub main: Line,
    pub second: Option<Line>,
}

/// Times for a scale from one moment to another that has room for so many of them. They are whole minutes, hours or days
/// on the clock that is `ahead` of UTC by so many seconds.
pub fn times(from: f64, to: f64, most: f32, ahead: f64) -> Vec<f64> {
    const STEPS: [f64; 13] = [
        60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0, 10_800.0, 21_600.0, 43_200.0,
        86_400.0, 172_800.0,
    ];
    let wanted = (to - from) / f64::from(most.max(1.0));
    let step = STEPS.into_iter().find(|s| *s >= wanted);
    let step = step.unwrap_or(STEPS[STEPS.len() - 1]);
    let first = ((from + ahead) / step).ceil() * step - ahead;
    let all = (0..200).map(|i| first + f64::from(i) * step);
    all.take_while(|t| *t <= to).collect()
}

/// The curve in pieces, so that no line goes across the whole chart.
fn pieces(points: impl Iterator<Item = (f32, f32)>) -> Vec<Vec<(f32, f32)>> {
    let mut parts: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
    for (x, y) in points {
        let last = parts.last().and_then(|p| p.last()).map(|p| p.1);
        if last.is_some_and(|l| (l - y).abs() > 0.5) {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push((x, y));
        }
    }
    parts
}

impl Station {
    /// The value of a curve, in the unit it is shown in.
    pub fn on_curve(&self, curve: Curve, spot: &Spot) -> f64 {
        match curve {
            Curve::Elevation => spot.elevation,
            Curve::Azimuth => spot.azimuth,
            Curve::Height => self.sat_length(spot.height),
            Curve::Distance => self.sat_length(spot.distance),
        }
    }

    fn line_of(&self, curve: Curve, spots: &[Spot]) -> Line {
        let axis = match curve {
            Curve::Elevation => Axis {
                low: 0.0,
                high: 90.0,
                step: 30.0,
            },
            Curve::Azimuth => Axis {
                low: 0.0,
                high: 360.0,
                step: 90.0,
            },
            _ => Axis::around(spots.iter().map(|s| self.on_curve(curve, s))),
        };
        let whole = (spots.len().max(2) - 1) as f32;
        let points = spots.iter().enumerate();
        let points = points.map(|(i, s)| (i as f32 / whole, axis.place(self.on_curve(curve, s))));
        Line {
            curve,
            axis,
            unit: match curve {
                Curve::Elevation | Curve::Azimuth => "°",
                _ => self.sat_length_unit(),
            },
            parts: match curve {
                Curve::Azimuth => pieces(points),
                _ => vec![points.collect()],
            },
        }
    }

    /// The curves of a pass as the options want them.
    pub fn chart_of(&self, spots: &[Spot]) -> Chart {
        let second = match self.option(CURVE) {
            AZIMUTH => Some(Curve::Azimuth),
            HEIGHT => Some(Curve::Height),
            DISTANCE => Some(Curve::Distance),
            _ => None,
        };
        let (main, second) = match (self.is_on(SWAP), second) {
            (true, Some(Curve::Azimuth)) => (Curve::Azimuth, Some(Curve::Elevation)),
            (true, second) => (Curve::Azimuth, second),
            (false, second) => (Curve::Elevation, second),
        };
        Chart {
            from: spots.first().map_or(0.0, |s| s.time),
            to: spots.last().map_or(1.0, |s| s.time),
            main: self.line_of(main, spots),
            second: second.map(|c| self.line_of(c, spots)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_scales_with_whole_steps() {
        let axis = Axis::around([612.0, 2212.0, 900.0].into_iter());
        assert_eq!((axis.low, axis.high, axis.step), (0.0, 3000.0, 1000.0));
        assert_eq!(axis.steps(), [0.0, 1000.0, 2000.0, 3000.0]);
        assert_eq!(axis.place(1500.0), 0.5);
        // The height of the ISS hardly changes during a pass.
        let axis = Axis::around([417.2, 421.9].into_iter());
        assert!(
            axis.low <= 417.2 && axis.high >= 421.9 && axis.step == 2.0,
            "{axis:?}"
        );
        let axis = Axis::around([500.0, 500.0].into_iter());
        assert!(axis.high > axis.low);
        assert!(Axis::around(std::iter::empty()).high > 0.0);
    }

    #[test]
    fn puts_times_on_whole_minutes_and_hours() {
        // 12:34:56 on 24 December 2026.
        let start = 1_798_115_696.0;
        let pass = times(start, start + 620.0, 7.0, 0.0);
        assert_eq!(pass.len(), 5);
        assert_eq!(pass[0], start + 64.0);
        // India is five and a half hours ahead, so its midnights are not at a whole hour of UTC.
        let days = times(start, start + 4.0 * 86_400.0, 6.0, 19_800.0);
        assert_eq!(days.len(), 4);
        assert!(days.iter().all(|t| (t + 19_800.0) % 86_400.0 == 0.0));
    }

    #[test]
    fn cuts_an_azimuth_that_goes_over_north() {
        let azimuths = [0.95, 0.98, 0.01, 0.04];
        let points = azimuths.iter().enumerate().map(|(i, y)| (i as f32, *y));
        assert_eq!(
            pieces(points).iter().map(Vec::len).collect::<Vec<_>>(),
            [2, 2]
        );
    }
}
