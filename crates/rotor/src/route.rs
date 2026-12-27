// SPDX-License-Identifier: MPL-2.0

//! The way of an antenna through a satellite pass.
//!
//! A satellite that crosses the stop of the rotator would make it turn all the way back in the middle of the pass, and one
//! that passes nearly overhead is faster than it can turn. So every way that the rotator has is tried beforehand with a
//! rotator of the same speed, and the one that keeps the antenna closest to the satellite is taken.

use crate::{Aim, Limits};

/// A slower one would never get anywhere, in degrees a second.
const SLOWEST: f64 = 0.05;
/// A more complicated way has to be better by this factor, and by this many degrees.
const WORTH: f64 = 0.8;
const NOTICEABLE: f64 = 0.5;

/// Where a satellite is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    /// In seconds, like all times here.
    pub time: f64,
    pub azimuth: f64,
    pub elevation: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The antenna simply follows.
    Straight,
    /// It looks backwards over the top during the whole pass, so that the stop is on the other side.
    Flipped,
    /// It goes over the top in the middle of the pass and hardly turns.
    Over,
}

/// Where the rotator has to be at each moment of a pass.
#[derive(Clone, Debug)]
pub struct Route {
    points: Vec<(f64, Aim)>,
    pub way: Way,
    /// By how many degrees the antenna misses the satellite at the worst moment, with a rotator of this speed.
    pub worst: f64,
}

/// The angle between two directions.
fn between(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (a_sin, a_cos) = a.1.to_radians().sin_cos();
    let (b_sin, b_cos) = b.1.to_radians().sin_cos();
    let cos = a_sin * b_sin + a_cos * b_cos * (a.0 - b.0).to_radians().cos();
    cos.clamp(-1.0, 1.0).acos().to_degrees()
}

/// The shorter turn from one direction to another, from -180 to 180.
fn turn(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

/// Goes from place to place without a detour as long as there is one, beginning at `start`.
fn joined(limits: &Limits, start: f64, aims: impl Iterator<Item = (f64, f64, f64)>) -> Route {
    let mut last = start;
    let points = aims.map(|(time, azimuth, elevation)| {
        last = limits
            .nearest(azimuth, Some(last))
            .unwrap_or_else(|| limits.closest_end(azimuth));
        let elevation = limits.elevation.map(|(l, h)| elevation.clamp(l, h));
        let aim = Aim {
            azimuth: last,
            elevation,
        };
        (time, aim)
    });
    Route {
        points: points.collect(),
        way: Way::Straight,
        worst: 0.0,
    }
}

impl Route {
    /// Finds the best way for a rotator that turns this many degrees a second, across and up. The sights are in the order
    /// of their time; there is none without any.
    pub fn plan(sights: &[Sight], limits: &Limits, speed: (f64, f64)) -> Option<Self> {
        let (first, last) = (sights.first()?, sights.last()?);
        let mut ways = Vec::new();
        for start in Self::starts(limits, first.azimuth) {
            let aims = sights.iter().map(|s| (s.time, s.azimuth, s.elevation));
            ways.push((Way::Straight, joined(limits, start, aims)));
        }
        if limits.flips() {
            for start in Self::starts(limits, first.azimuth + 180.0) {
                let aims = sights
                    .iter()
                    .map(|s| (s.time, s.azimuth + 180.0, 180.0 - s.elevation));
                ways.push((Way::Flipped, joined(limits, start, aims)));
            }
            // The rotator turns evenly from the rise to the opposite of the set, and the elevation does the rest. This works
            // in both directions: over the top away from the rise, or back to it.
            let swing = turn(first.azimuth, last.azimuth + 180.0);
            let time = (last.time - first.time).max(1e-3);
            for back in [0.0, 180.0] {
                for start in Self::starts(limits, first.azimuth + back) {
                    let aims = sights.iter().map(|s| {
                        let part = (s.time - first.time) / time;
                        let azimuth = first.azimuth + swing * part + back;
                        // Closest to the satellite on the half circle that the elevation reaches.
                        let (sin, cos) = s.elevation.to_radians().sin_cos();
                        let ahead = cos * (s.azimuth - azimuth).to_radians().cos();
                        (s.time, azimuth, sin.atan2(ahead).to_degrees())
                    });
                    ways.push((Way::Over, joined(limits, start, aims)));
                }
            }
        }
        let mut best: Option<(f64, Self)> = None;
        for (way, mut route) in ways {
            route.way = way;
            let cost = route.try_out(sights, limits, speed);
            let better = best.as_ref().is_none_or(|(least, b)| {
                // Of two equal ones the first is simpler. A second start of the same way needs no such lead.
                match b.way == way {
                    true => cost < least - 1e-6,
                    false => cost < least * WORTH - NOTICEABLE,
                }
            });
            if better {
                best = Some((cost, route));
            }
        }
        best.map(|b| b.1)
    }

    fn starts(limits: &Limits, azimuth: f64) -> Vec<f64> {
        let mut all: Vec<f64> = limits.places(azimuth).collect();
        if all.is_empty() {
            all.push(limits.closest_end(azimuth));
        }
        all
    }

    /// Lets a rotator of this speed follow and notes the worst moment. Returns how bad the way is: a short gap counts, and so does
    /// a small error for a long time.
    fn try_out(&mut self, sights: &[Sight], limits: &Limits, speed: (f64, f64)) -> f64 {
        let (fast_across, fast_up) = (speed.0.max(SLOWEST), speed.1.max(SLOWEST));
        let Some(&(mut before, mut at)) = self.points.first() else {
            return 0.0;
        };
        let mut sum = 0.0;
        for ((time, aim), sight) in self.points.iter().zip(sights) {
            let passed = time - before;
            before = *time;
            let (across, up) = at.turn_to(aim);
            at.azimuth += across.clamp(-fast_across * passed, fast_across * passed);
            at.elevation = at
                .elevation
                .map(|e| e + up.clamp(-fast_up * passed, fast_up * passed));
            let missed = match limits.elevation {
                Some(_) => between(at.looks(), (sight.azimuth, sight.elevation)),
                None => turn(at.azimuth, sight.azimuth).abs(),
            };
            self.worst = self.worst.max(missed);
            sum += missed;
        }
        self.worst + sum / self.points.len() as f64
    }

    /// Where the rotator has to be. Before the pass that is where it begins, after it where it ends.
    pub fn at(&self, time: f64) -> Aim {
        let next = self.points.partition_point(|p| p.0 <= time);
        let after = self.points[next.min(self.points.len() - 1)];
        let Some(before) = next.checked_sub(1).map(|i| self.points[i]) else {
            return after.1;
        };
        let (across, up) = before.1.turn_to(&after.1);
        // The rotator turns back at a stop, so between these two there is nothing.
        if after.0 <= before.0 || across.abs() > 180.0 {
            return before.1;
        }
        let part = (time - before.0) / (after.0 - before.0);
        Aim {
            azimuth: before.1.azimuth + across * part,
            elevation: before.1.elevation.map(|e| e + up * part),
        }
    }

    pub fn begins(&self) -> f64 {
        self.points[0].0
    }

    pub fn ends(&self) -> f64 {
        self.points[self.points.len() - 1].0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USUAL: (f64, f64) = (3.0, 2.0);

    fn limits(left: f64, right: f64, highest: f64) -> Limits {
        Limits {
            left,
            right,
            elevation: Some((0.0, highest)),
        }
    }

    /// A pass on a great circle that is highest in the direction `side`, moving clockwise.
    fn pass(side: f64, highest: f64) -> Vec<Sight> {
        (0..=600)
            .map(|time| {
                let along = (f64::from(time) * 0.3 - 90.0).to_radians();
                let (tilt_sin, tilt_cos) = highest.to_radians().sin_cos();
                let (forward, right) = (along.cos() * tilt_cos, along.sin());
                Sight {
                    time: f64::from(time),
                    azimuth: (side + right.atan2(forward).to_degrees()).rem_euclid(360.0),
                    elevation: (along.cos() * tilt_sin).asin().to_degrees().max(0.0),
                }
            })
            .collect()
    }

    /// As fast as the space station.
    fn fast(side: f64, highest: f64) -> Vec<Sight> {
        let faster = |s: Sight| Sight {
            time: s.time / 3.0,
            ..s
        };
        pass(side, highest).into_iter().map(faster).collect()
    }

    fn largest_step(route: &Route) -> f64 {
        let steps = route.points.windows(2);
        steps
            .map(|w| (w[1].1.azimuth - w[0].1.azimuth).abs())
            .fold(0.0, f64::max)
    }

    #[test]
    fn follows_an_easy_pass_directly() {
        let route = Route::plan(&pass(180.0, 40.0), &limits(0.0, 360.0, 180.0), USUAL).unwrap();
        assert_eq!(route.way, Way::Straight);
        assert!(route.worst < 1.0, "{}", route.worst);
        let top = route.at(300.0);
        assert!((top.azimuth - 180.0).abs() < 1.0);
        assert!((top.elevation.unwrap() - 40.0).abs() < 0.1);
        assert_eq!((route.begins(), route.ends()), (0.0, 600.0));
        assert_eq!(route.at(-50.0), route.at(0.0));
        assert_eq!(route.at(900.0), route.at(600.0));
    }

    #[test]
    fn a_pass_over_the_stop_is_flipped() {
        let north = pass(0.0, 40.0);
        // Without going over the top the rotator has to turn back once.
        let plain = Route::plan(&north, &limits(0.0, 360.0, 90.0), USUAL).unwrap();
        assert!(plain.worst > 60.0, "{}", plain.worst);
        assert!(largest_step(&plain) > 300.0);

        let route = Route::plan(&north, &limits(0.0, 360.0, 180.0), USUAL).unwrap();
        assert_eq!(route.way, Way::Flipped);
        assert!(route.worst < 2.0, "{}", route.worst);
        assert!(largest_step(&route) < 5.0);
        let (azimuth, elevation) = route.at(400.0).looks();
        let there = north[400];
        assert!(between((azimuth, elevation), (there.azimuth, there.elevation)) < 0.1);
    }

    #[test]
    fn the_overlap_is_used_where_there_is_one() {
        let route = Route::plan(&pass(0.0, 40.0), &limits(0.0, 450.0, 180.0), USUAL).unwrap();
        assert_eq!(route.way, Way::Straight);
        assert!(route.at(0.0).azimuth < 360.0 && route.at(600.0).azimuth > 360.0);
        assert!(route.worst < 2.0);
        // A stop in the south is no hindrance for a pass in the north.
        let route = Route::plan(&pass(0.0, 40.0), &limits(-180.0, 180.0, 90.0), USUAL).unwrap();
        assert!(route.worst < 2.0);
    }

    #[test]
    fn a_pass_overhead_goes_over_the_top() {
        for side in [90.0, 200.0] {
            let route = Route::plan(&fast(side, 86.0), &limits(0.0, 360.0, 180.0), USUAL).unwrap();
            assert_eq!(route.way, Way::Over, "{side}");
            assert!(route.worst < 5.0, "{side}: {}", route.worst);
            assert!(largest_step(&route) < 1.0, "{side}");
        }
        let plain = Route::plan(&fast(90.0, 86.0), &limits(0.0, 360.0, 90.0), USUAL).unwrap();
        assert_eq!(plain.way, Way::Straight);
        assert!(plain.worst > 10.0, "{}", plain.worst);
    }

    #[test]
    fn never_leaves_the_limits() {
        for limits in [
            limits(0.0, 360.0, 90.0),
            limits(0.0, 450.0, 180.0),
            limits(-180.0, 180.0, 180.0),
            limits(30.0, 200.0, 60.0),
            Limits {
                left: 90.0,
                right: 300.0,
                elevation: None,
            },
        ] {
            for side in (0..360).step_by(30) {
                for highest in [3.0, 30.0, 70.0, 89.9] {
                    let route =
                        Route::plan(&pass(f64::from(side), highest), &limits, USUAL).unwrap();
                    for time in 0..1200 {
                        let aim = route.at(f64::from(time) / 2.0);
                        assert!(aim.azimuth >= limits.left && aim.azimuth <= limits.right);
                        match limits.elevation {
                            Some((low, high)) => {
                                assert!((low..=high).contains(&aim.elevation.unwrap()))
                            }
                            None => assert_eq!(aim.elevation, None),
                        }
                    }
                }
            }
        }
        assert!(Route::plan(&[], &limits(0.0, 360.0, 90.0), USUAL).is_none());
    }
}
