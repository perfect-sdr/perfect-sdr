// SPDX-License-Identifier: MPL-2.0

use crate::{Location, Orbit};

/// The time between a satellite's rise above the horizon and its set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub rise: f64,
    pub set: f64,
    /// When it is highest, and how high that is in degrees.
    pub top: f64,
    pub highest: f64,
    /// Where it rises, where it is highest and where it sets, clockwise from north.
    pub azimuths: [f64; 3],
}

/// A time during which something is the case.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub from: f64,
    pub to: f64,
}

/// The passes over a place that end after `from` and begin before `to`, in their order. The first may be running.
/// A satellite that stands still in the sky has none.
pub fn passes(orbit: &Orbit, place: &Location, from: f64, to: f64) -> Vec<Pass> {
    passes_above(orbit, place, from, to, 0.0)
}

/// The same with another height in degrees than the horizon: a pass begins and ends there.
pub fn passes_above(orbit: &Orbit, place: &Location, from: f64, to: f64, lowest: f64) -> Vec<Pass> {
    let mut found: Vec<Pass> = Vec::new();
    if orbit.stationary {
        return found;
    }
    let elevation = |time: f64| {
        orbit
            .at(time)
            .map_or(-90.0, |p| p.seen_from(place).elevation)
    };
    let azimuth = |time: f64| orbit.at(time).map_or(0.0, |p| p.seen_from(place).azimuth);
    // Fine enough that every pass has a highest point of its own between the samples.
    let step = (orbit.period / 90.0).min(120.0);
    let mut time = from - orbit.period;
    let mut around = [
        elevation(time - step),
        elevation(time),
        elevation(time + step),
    ];
    while time - step < to {
        if around[1] >= around[0] && around[1] > around[2] {
            let top = highest(elevation, time - step, time + step);
            let new = found.last().is_none_or(|p| p.set < top);
            if elevation(top) > lowest && new {
                let edge = |way: f64| {
                    let mut inside = top;
                    // Nothing stays up for longer than one turn, but a wrong orbit must not search forever.
                    while elevation(inside + way) > lowest && (inside - top).abs() < orbit.period {
                        inside += way;
                    }
                    let (mut up, mut down) = (inside, inside + way);
                    while (down - up).abs() > 0.05 {
                        let middle = (up + down) / 2.0;
                        *(if elevation(middle) > lowest {
                            &mut up
                        } else {
                            &mut down
                        }) = middle;
                    }
                    up
                };
                let (rise, set) = (edge(-step), edge(step));
                found.push(Pass {
                    rise,
                    set,
                    top,
                    highest: elevation(top),
                    azimuths: [rise, top, set].map(azimuth),
                });
            }
        }
        time += step;
        around = [around[1], around[2], elevation(time + step)];
    }
    found.retain(|p| p.set > from && p.rise < to);
    found
}

/// The next passes of one satellite, so many at most and none that begins after `until`.
pub fn next_passes(
    orbit: &Orbit,
    place: &Location,
    from: f64,
    until: f64,
    lowest: f64,
    count: usize,
) -> Vec<Pass> {
    const PART: f64 = 5.0 * 86_400.0;
    let mut found: Vec<Pass> = Vec::new();
    let mut start = from;
    while start < until && found.len() < count {
        let end = (start + PART).min(until);
        // One that runs over the end of a part is found in both.
        let last = found.last().map_or(from, |p| p.set);
        let part = passes_above(orbit, place, start, end, lowest);
        let new = part
            .into_iter()
            .filter(|p| found.is_empty() || p.rise > last);
        found.extend(new.collect::<Vec<_>>());
        start = end;
    }
    found.truncate(count);
    found
}

/// When a satellite is above this height in degrees for all places at once.
pub fn mutual(orbit: &Orbit, places: &[Location], from: f64, to: f64, lowest: f64) -> Vec<Window> {
    if places.is_empty() {
        return Vec::new();
    }
    let mut common = vec![Window { from, to }];
    for place in places {
        let seen: Vec<Window> = match orbit.stationary {
            true => {
                let view = orbit.at(from).map(|p| p.seen_from(place));
                let up = view.is_some_and(|v| v.elevation > lowest);
                up.then_some(Window { from, to }).into_iter().collect()
            }
            false => passes_above(orbit, place, from, to, lowest)
                .iter()
                .map(|p| Window {
                    from: p.rise,
                    to: p.set,
                })
                .collect(),
        };
        common = common
            .iter()
            .flat_map(|a| {
                seen.iter().map(|b| Window {
                    from: a.from.max(b.from),
                    to: a.to.min(b.to),
                })
            })
            .filter(|w| w.from < w.to)
            .collect();
    }
    common
}

/// The moment of the highest value between two times with only one peak between them.
fn highest(elevation: impl Fn(f64) -> f64, mut from: f64, mut to: f64) -> f64 {
    while to - from > 0.05 {
        let third = (to - from) / 3.0;
        if elevation(from + third) < elevation(to - third) {
            from += third;
        } else {
            to -= third;
        }
    }
    (from + to) / 2.0
}
