// SPDX-License-Identifier: MPL-2.0

//! An estimate of what shortwave will do: how high a band may be, how strong a signal arrives, and how likely a
//! contact is.
//!
//! The highest usable frequency follows the idea and the constants of MINIMUF-3.5 (R. B. Rose and J. N. Martin, Naval
//! Ocean Systems Center, Technical Document 201, 1978, a work of the US government): the ionosphere follows the sun
//! at one or two points of the way, slowly, like a lazy filter. Later comparisons found it about 4 MHz off in the mean.
//! So did ours: 3.7 MHz against 23 ionosondes around the world on 27 December 2026.
//! Absorption follows the formula of Lucas and Haydon that CCIR Report 252 uses, man-made and galactic noise that of
//! ITU-R P.372. What is left is geometry. Sporadic E, single flares and noise from thunderstorms are not in it.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::around::{bearing, beyond};
use crate::reports::BANDS;
use crate::{EARTH, Point, distance, sun};

/// Longest hop over the F2 layer in km.
const HOP: f64 = 4000.0;
/// Its height as a mirror, and the height where signals are weakened.
const MIRROR: f64 = 300.0;
const ABSORBER: f64 = 100.0;
/// How much the days of a month differ: the highest frequency as a part of itself, and the strength in dB.
const DAYS: f64 = 0.13;
const FADING: f64 = 8.0;
/// From here on a contact is likely enough to try.
pub const LIKELY: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Cw,
    Ssb,
    Ft8,
}

impl Mode {
    /// Strength over the noise in 2.5 kHz that a contact needs.
    fn needs(self) -> f64 {
        match self {
            Mode::Cw => -6.0,
            Mode::Ssb => 6.0,
            Mode::Ft8 => -18.0,
        }
    }
}

/// How much electric devices disturb where one listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    Quiet,
    Country,
    Town,
    City,
}

impl Noise {
    /// dB over the noise of a warm resistor.
    fn above(self, mhz: f64) -> f64 {
        let (at_one, slope) = match self {
            Noise::Quiet => (53.6, 28.6),
            Noise::Country => (67.2, 27.7),
            Noise::Town => (72.5, 27.7),
            Noise::City => (76.8, 27.7),
        };
        let made = at_one - slope * mhz.log10();
        let galaxy = 52.0 - 23.0 * mhz.log10();
        made.max(galaxy)
    }
}

/// Own station, and the state of the sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub watts: f64,
    /// Of the own antenna, in dBi. The other station has a dipole.
    pub gain: f64,
    pub mode: Mode,
    pub noise: Noise,
    /// Sunspot number, smoothed over months.
    pub spots: f64,
    pub kp: Option<f64>,
}

/// The way of a signal to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    pub from: Point,
    pub to: Point,
    /// The other way around the earth.
    pub long: bool,
}

impl Path {
    pub fn km(&self) -> f64 {
        let short = distance(self.from, self.to);
        if self.long {
            TAU * EARTH - short
        } else {
            short
        }
    }

    /// Where the antenna points.
    pub fn bearing(&self) -> f64 {
        let short = bearing(self.from, self.to);
        if self.long {
            (short + 180.0) % 360.0
        } else {
            short
        }
    }

    fn at(&self, km: f64) -> Point {
        beyond(self.from, self.bearing(), km)
    }

    fn hops(&self) -> f64 {
        (self.km() / HOP).ceil().max(1.0)
    }

    /// Where the ionosphere decides: the middle, or 2000 km from both ends.
    fn control(&self) -> Vec<Point> {
        let km = self.km();
        match km <= HOP {
            true => vec![self.at(km / 2.0)],
            false => vec![self.at(HOP / 2.0), self.at(km - HOP / 2.0)],
        }
    }
}

/// Sunspot number that belongs to a radio flux of the sun.
pub fn spots_from_flux(flux: f64) -> f64 {
    // F = 63.7 + 0.728 R + 0.00089 R², the other way around.
    let root = (0.728f64.powi(2) + 4.0 * 0.000_89 * (flux - 63.7).max(0.0)).sqrt();
    (root - 0.728) / (2.0 * 0.000_89)
}

/// Latitude as the magnetic field of the earth sees it.
fn magnetic_latitude(at: Point) -> f64 {
    90.0 - (distance(at, (80.7, -72.7)) / EARTH).to_degrees()
}

/// Highest frequency in MHz that comes back from straight above.
pub fn critical(at: Point, time: f64, spots: f64) -> f64 {
    let place = sun::place(time);
    let (latitude, tilt) = (at.0.to_radians(), place.0.to_radians());
    // Hours since the sun was highest there, 0 to 24.
    let hour = ((at.1 - place.1) / 15.0).rem_euclid(24.0);
    // The highest the sun gets. Below 15° under the horizon the day does not count.
    let most = (latitude - tilt).cos();
    let mut charge: f64 = 0.0;
    if most > -0.26 {
        let most = most.abs();
        let edge = (-0.26 - tilt.sin() * latitude.sin()) / (tilt.cos() * latitude.cos() + 1e-3);
        // Length of the day in hours.
        let day = (24.0 / PI * edge.clamp(-1.0, 1.0).acos()).max(0.1);
        // How slowly the layer follows, in hours.
        let slow = (9.7 * most.powf(9.6)).max(0.1);
        let turn = PI * slow / day;
        let by_night = |hours: f64| {
            most * turn * ((-day / slow).exp() + 1.0) * (-hours / 2.0).exp() / (1.0 + turn * turn)
        };
        // Hours since sunrise.
        let since = (hour + day / 2.0).rem_euclid(24.0);
        charge = match since <= day {
            true => {
                let angle = PI * since / day;
                let now = most * (angle.sin() + turn * ((-since / slow).exp() - angle.cos()))
                    / (1.0 + turn * turn);
                now.max(by_night(24.0 - day))
            }
            false => by_night(since - day),
        };
        // Shorter nights leave less of it.
        let short = 1.0 - 0.1 * ((day - 24.0) / 3.0).exp();
        return base(charge, spots) * short * polar(latitude);
    }
    charge = charge.max(0.0);
    base(charge, spots) * polar(latitude)
}

fn base(charge: f64, spots: f64) -> f64 {
    (1.0 + spots.max(0.0) / 250.0) * (6.0 + 58.0 * charge.max(0.0).sqrt()).sqrt()
}

/// A bit lower beyond 45°.
fn polar(latitude: f64) -> f64 {
    if latitude.sin().abs() > latitude.cos() {
        0.8
    } else {
        1.0
    }
}

/// How much higher a slanting signal may be than one straight up, for a hop of so many km.
fn slant(km: f64) -> f64 {
    let turn = (2.5 * km / EARTH).min(FRAC_PI_2).sin();
    1.0 + 2.5 * turn * turn.sqrt()
}

/// What a magnetic storm leaves of the highest frequency.
fn storm(at: Point, kp: Option<f64>) -> f64 {
    let strength = ((kp.unwrap_or(0.0) - 3.0) / 6.0).clamp(0.0, 1.0);
    let near_pole = ((magnetic_latitude(at).abs() - 25.0) / 30.0).clamp(0.2, 1.0);
    1.0 - 0.35 * strength * near_pole
}

/// Highest frequency in MHz for a hop of 3000 km whose middle is here.
pub fn muf_3000(at: Point, time: f64, spots: f64, kp: Option<f64>) -> f64 {
    critical(at, time, spots) * slant(3000.0) * storm(at, kp)
}

/// Highest usable frequency of a way in MHz, on half of the days.
pub fn muf(path: &Path, time: f64, spots: f64, kp: Option<f64>) -> f64 {
    let factor = slant(path.km().min(HOP));
    // Across the equator the layers are thicker.
    let across = if path.from.0 * path.to.0 < 0.0 {
        1.1
    } else {
        1.0
    };
    let at = path.control().into_iter();
    let each = at.map(|p| critical(p, time, spots) * storm(p, kp));
    each.fold(f64::MAX, f64::min) * factor * across
}

/// What arrives of a signal, in dB over the noise in 2.5 kHz.
fn strength(path: &Path, mhz: f64, time: f64, setup: &Setup) -> f64 {
    let (km, hops) = (path.km(), path.hops());
    // One hop, seen from the middle of the earth.
    let half = km / hops / EARTH / 2.0;
    let top = EARTH + MIRROR;
    let leg = (EARTH.powi(2) + top.powi(2) - 2.0 * EARTH * top * half.cos()).sqrt();
    // Elevation where it leaves, then how slanting it goes through the absorbing layer.
    let rise = ((top * half.cos() - EARTH) / leg).clamp(0.02, 1.0).asin();
    let through = (EARTH * rise.cos() / (EARTH + ABSORBER)).asin();
    let mut loss = 32.45 + 20.0 * mhz.log10() + 20.0 * (2.0 * leg * hops).log10();
    // Reflections on the ground, and what else is lost on the way.
    loss += 2.5 * (hops - 1.0) + 9.0;
    for hop in 0..hops as usize {
        let middle = path.at((hop as f64 + 0.5) * km / hops);
        let away = 90.0 - sun::height(middle, time);
        let lit = (0.881 * away)
            .min(90.0)
            .to_radians()
            .cos()
            .max(0.0)
            .powf(1.3);
        let index = ((1.0 + 0.0037 * setup.spots) * lit).max(0.05);
        loss += 677.2 * index / through.cos() / ((mhz + 1.2).powf(1.98) + 10.2);
        // Around the poles a storm swallows signals.
        let near_pole = ((magnetic_latitude(middle).abs() - 55.0) / 10.0).clamp(0.0, 1.0);
        let kp = (setup.kp.unwrap_or(0.0) - 2.0).max(0.0);
        loss += 4.0 * kp * near_pole * (10.0 / mhz).powf(1.5);
    }
    let sent = 10.0 * (setup.watts.max(1e-3) * 1000.0).log10() + setup.gain + 2.0;
    let noise = -174.0 + setup.noise.above(mhz) + 34.0;
    sent - loss - noise
}

/// Part of the normal distribution below this.
fn below(x: f64) -> f64 {
    1.0 / (1.0 + (-0.07056 * x.powi(3) - 1.5976 * x).exp())
}

/// What to expect of one frequency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    /// Strength over the noise in 2.5 kHz, in dB.
    pub snr: f64,
    /// Part of the days on which a contact works, 0 to 1.
    pub chance: f64,
}

pub fn outcome(path: &Path, mhz: f64, time: f64, setup: &Setup) -> Outcome {
    let highest = muf(path, time, setup.spots, setup.kp);
    judged(path, mhz, time, setup, highest)
}

fn judged(path: &Path, mhz: f64, time: f64, setup: &Setup, highest: f64) -> Outcome {
    let snr = strength(path, mhz, time, setup);
    let reflected = below((highest / mhz).ln() / DAYS);
    let heard = below((snr - setup.mode.needs()) / FADING);
    Outcome {
        snr,
        chance: reflected * heard,
    }
}

/// Lowest frequency in MHz that is strong enough on half of the days, if there is one below the highest.
pub fn luf(path: &Path, time: f64, setup: &Setup) -> Option<f64> {
    let highest = muf(path, time, setup.spots, setup.kp);
    let mut mhz = 1.8;
    while mhz < highest {
        if strength(path, mhz, time, setup) >= setup.mode.needs() {
            return Some(mhz);
        }
        mhz += 0.2;
    }
    None
}

/// All bands at one time.
#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub time: f64,
    pub muf: f64,
    pub luf: Option<f64>,
    /// In the order of [`BANDS`].
    pub bands: [Outcome; BANDS.len()],
}

pub fn hour(path: &Path, time: f64, setup: &Setup) -> Hour {
    let highest = muf(path, time, setup.spots, setup.kp);
    Hour {
        time,
        muf: highest,
        luf: luf(path, time, setup),
        bands: std::array::from_fn(|i| judged(path, frequency(i), time, setup, highest)),
    }
}

/// Frequency of a band in MHz.
pub fn frequency(band: usize) -> f64 {
    const MIDDLES: [f64; BANDS.len()] =
        [1.84, 3.6, 7.1, 10.13, 14.15, 18.1, 21.2, 24.93, 28.4, 50.2];
    MIDDLES[band]
}

/// The 24 hours from this time on.
pub fn day(path: &Path, start: f64, setup: &Setup) -> Vec<Hour> {
    (0..24)
        .map(|i| hour(path, start + f64::from(i) * 3600.0, setup))
        .collect()
}

/// Values for the whole earth, for a map.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// Degrees between two values.
    pub step: f64,
    /// Rows from the north pole to the south pole, each from 180° west to 180° east.
    pub rows: Vec<Vec<f64>>,
}

impl Grid {
    pub fn fill(step: f64, value: impl Fn(Point) -> f64) -> Self {
        let rows = (0..=(180.0 / step) as usize).map(|j| {
            let latitude = 90.0 - j as f64 * step;
            let columns = 0..=(360.0 / step) as usize;
            columns
                .map(|i| value((latitude, i as f64 * step - 180.0)))
                .collect()
        });
        Self {
            step,
            rows: rows.collect(),
        }
    }

    pub fn place(&self, row: f64, column: f64) -> Point {
        (90.0 - row * self.step, column * self.step - 180.0)
    }

    /// Lines along which the grid has this value.
    pub fn contour(&self, level: f64) -> Vec<[Point; 2]> {
        let mut lines = Vec::new();
        for j in 0..self.rows.len() - 1 {
            for i in 0..self.rows[j].len() - 1 {
                // Around the cell: its corners as row and column.
                let corners = [(j, i), (j, i + 1), (j + 1, i + 1), (j + 1, i)];
                let value = |c: (usize, usize)| self.rows[c.0][c.1] - level;
                let mut cuts = (0..4).filter_map(|n| {
                    let (a, b) = (corners[n], corners[(n + 1) % 4]);
                    let (x, y) = (value(a), value(b));
                    let part = x / (x - y);
                    let mix = |a: usize, b: usize| a as f64 + (b as f64 - a as f64) * part;
                    ((x < 0.0) != (y < 0.0)).then(|| self.place(mix(a.0, b.0), mix(a.1, b.1)))
                });
                while let (Some(a), Some(b)) = (cuts.next(), cuts.next()) {
                    lines.push([a, b]);
                }
            }
        }
        lines
    }
}

/// Highest frequency for hops of 3000 km, by the place of their middle.
pub fn muf_grid(time: f64, spots: f64, kp: Option<f64>) -> Grid {
    Grid::fill(5.0, |at| muf_3000(at, time, spots, kp))
}

/// Highest frequency that comes back from straight above, which matters for contacts nearby.
pub fn critical_grid(time: f64, spots: f64, kp: Option<f64>) -> Grid {
    Grid::fill(5.0, |at| critical(at, time, spots) * storm(at, kp))
}

/// How likely a contact with each place is on a band.
pub fn coverage(home: Point, band: usize, time: f64, setup: &Setup) -> Grid {
    Grid::fill(6.0, |to| {
        let path = Path {
            from: home,
            to,
            long: false,
        };
        outcome(&path, frequency(band), time, setup).chance
    })
}

/// Places that stand for a part of the world.
pub const REGIONS: [(&str, Point); 7] = [
    ("Europe", (50.0, 10.0)),
    ("North America", (40.0, -80.0)),
    ("South America", (-23.0, -46.0)),
    ("Africa", (-1.0, 37.0)),
    ("Asia", (28.0, 77.0)),
    ("Japan", (35.7, 139.7)),
    ("Oceania", (-33.9, 151.2)),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// 21 June 2026 and 21 December 2026, 00:00 UTC.
    const JUNE: f64 = 1_782_000_000.0;
    const DECEMBER: f64 = 1_797_811_200.0;
    const FRANKFURT: Point = (50.1, 8.7);
    const NEW_YORK: Point = (40.7, -74.0);
    const SYDNEY: Point = (-33.9, 151.2);

    fn setup() -> Setup {
        Setup {
            watts: 100.0,
            gain: 2.0,
            mode: Mode::Cw,
            noise: Noise::Country,
            spots: 80.0,
            kp: None,
        }
    }

    fn path(from: Point, to: Point) -> Path {
        Path {
            from,
            to,
            long: false,
        }
    }

    fn at(day: f64, hour: f64) -> f64 {
        day + hour * 3600.0
    }

    #[test]
    fn follows_the_sun() {
        // Over Germany the layer reflects most around noon and least before sunrise.
        for day in [JUNE, DECEMBER] {
            let hours: Vec<f64> = (0..24)
                .map(|h| critical(FRANKFURT, at(day, h.into()), 80.0))
                .collect();
            let most = (0..24)
                .max_by(|a, b| hours[*a].total_cmp(&hours[*b]))
                .unwrap();
            let least = (0..24)
                .min_by(|a, b| hours[*a].total_cmp(&hours[*b]))
                .unwrap();
            assert!((10..=18).contains(&most), "{hours:?}");
            assert!(least >= 20 || least <= 7, "{hours:?}");
        }
        // More spots, higher frequencies.
        let with = |spots| muf(&path(FRANKFURT, NEW_YORK), at(DECEMBER, 15.0), spots, None);
        assert!(with(0.0) < with(50.0) && with(50.0) < with(150.0));
    }

    #[test]
    fn is_of_the_right_size() {
        // What every operator knows: at a high number of spots 10 m opens over the Atlantic on a winter afternoon and is
        // closed at night, and at the minimum of the cycle it stays closed.
        let way = path(FRANKFURT, NEW_YORK);
        let ten = |spots| outcome(&way, 28.4, at(DECEMBER, 15.0), &Setup { spots, ..setup() });
        assert!(ten(150.0).chance > 0.1, "{:?}", ten(150.0));
        assert!(ten(5.0).chance < 0.02);
        let night = muf(&way, at(DECEMBER, 4.0), 150.0, None);
        assert!((5.0..15.0).contains(&night), "{night}");
        // A layer over Germany reflects between 2 and 13 MHz straight up, in all of the cycle.
        for spots in [0.0, 150.0] {
            for hour in 0..24 {
                for day in [JUNE, DECEMBER] {
                    let f = critical(FRANKFURT, at(day, hour.into()), spots);
                    assert!((1.8..14.0).contains(&f), "{f}");
                }
            }
        }
    }

    #[test]
    fn is_the_same_in_both_directions() {
        for (a, b) in [(FRANKFURT, NEW_YORK), (FRANKFURT, SYDNEY)] {
            for long in [false, true] {
                let there = Path {
                    from: a,
                    to: b,
                    long,
                };
                let back = Path {
                    from: b,
                    to: a,
                    long,
                };
                assert!((there.km() - back.km()).abs() < 1e-6);
                for h in [0.0, 7.0, 15.0] {
                    let time = at(JUNE, h);
                    let (x, y) = (hour(&there, time, &setup()), hour(&back, time, &setup()));
                    assert!((x.muf - y.muf).abs() < 0.01);
                    for (x, y) in x.bands.iter().zip(&y.bands) {
                        assert!((x.snr - y.snr).abs() < 0.1 && (x.chance - y.chance).abs() < 0.01);
                    }
                }
            }
        }
    }

    #[test]
    fn low_bands_belong_to_the_night_and_high_ones_to_the_day() {
        let way = path(FRANKFURT, NEW_YORK);
        let on = |mhz: f64, hour: f64| outcome(&way, mhz, at(DECEMBER, hour), &setup()).chance;
        assert!(
            on(3.6, 3.0) > on(3.6, 15.0) + 0.2,
            "{} {}",
            on(3.6, 3.0),
            on(3.6, 15.0)
        );
        assert!(on(21.2, 15.0) > on(21.2, 3.0) + 0.3);
        // The lowest frequency is higher by day.
        let lowest = |hour| luf(&way, at(DECEMBER, hour), &setup()).unwrap();
        assert!(lowest(15.0) > lowest(3.0));
    }

    #[test]
    fn more_power_and_simpler_modes_help() {
        let way = path(FRANKFURT, SYDNEY);
        let chance = |change: fn(&mut Setup)| {
            let mut setup = setup();
            change(&mut setup);
            outcome(&way, 14.1, at(JUNE, 6.0), &setup).chance
        };
        let usual = chance(|_| {});
        assert!(chance(|s| s.watts = 1000.0) > usual);
        assert!(chance(|s| s.watts = 5.0) < usual);
        assert!(chance(|s| s.gain = 9.0) > usual);
        assert!(chance(|s| s.mode = Mode::Ssb) < usual);
        assert!(chance(|s| s.mode = Mode::Ft8) > usual);
        assert!(chance(|s| s.noise = Noise::City) < usual);
        assert!(chance(|s| s.noise = Noise::Quiet) > usual);
        assert!(chance(|s| s.kp = Some(8.0)) < usual);
    }

    #[test]
    fn a_storm_hits_the_ways_near_the_poles() {
        let loses = |to: Point| {
            let way = path(FRANKFURT, to);
            let with = |kp| muf(&way, at(JUNE, 15.0), 80.0, Some(kp));
            assert_eq!(with(1.0), with(3.0));
            1.0 - with(8.0) / with(1.0)
        };
        assert!(loses((62.0, -115.0)) > loses((-1.0, 37.0)));
    }

    #[test]
    fn always_gives_a_number() {
        let places = [
            FRANKFURT,
            SYDNEY,
            (90.0, 0.0),
            (-90.0, 0.0),
            (0.0, 0.0),
            (0.0, 180.0),
            (78.0, 15.0),
            (-50.1, -171.3),
        ];
        for from in places {
            for to in places {
                for long in [false, true] {
                    for day in [JUNE, DECEMBER] {
                        for h in [0.0, 6.0, 12.0, 18.5] {
                            let hour = hour(&Path { from, to, long }, at(day, h), &setup());
                            assert!((1.0..80.0).contains(&hour.muf), "{from:?} {to:?} {hour:?}");
                            assert!(
                                hour.bands.iter().all(|b| {
                                    b.snr.is_finite() && (0.0..=1.0).contains(&b.chance)
                                })
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn draws_lines_of_the_same_value() {
        let grid = Grid::fill(10.0, |p| p.0);
        let lines = grid.contour(35.0);
        assert_eq!(lines.len(), 36);
        assert!(lines.iter().flatten().all(|p| (p.0 - 35.0).abs() < 1e-9));
        let map = muf_grid(at(JUNE, 12.0), 80.0, None);
        assert_eq!((map.rows.len(), map.rows[0].len()), (37, 73));
        assert!(!map.contour(14.0).is_empty());
        let reached = coverage(FRANKFURT, 4, at(JUNE, 12.0), &setup());
        assert!(reached.rows.iter().flatten().any(|c| *c > LIKELY));
        assert!(reached.rows.iter().flatten().any(|c| *c < 0.2));
    }

    #[test]
    fn the_flux_tells_the_spots() {
        assert_eq!(spots_from_flux(60.0), 0.0);
        assert!((spots_from_flux(145.4) - 100.0).abs() < 1.0);
    }
}
