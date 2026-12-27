// SPDX-License-Identifier: MPL-2.0

//! Channels for the pass of a satellite.
//!
//! A satellite that comes closer is heard too high, one that goes away too low, and it hears a station on the earth in
//! the same way. A handheld radio cannot follow that, but it can have a row of channels: the person begins with the first
//! and goes on to the next one when its time has come.

/// Speed of light in km/s.
const LIGHT: f64 = 299_792.458;
/// No satellite in a low orbit comes or goes faster than this, in km/s.
const FASTEST: f64 = 7.2;
/// What every radio can be set to.
const FINE: f64 = 2500.0;

/// One place in the row.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Step {
    /// Both in Hz.
    pub receive: u32,
    pub send: Option<u32>,
    /// When it fits, in seconds since 1970. `None` if no pass is known.
    pub time: Option<(f64, f64)>,
}

/// The row for a signal. `down` and `up` are what the satellite sends and receives on in Hz, `width` is how far two
/// channels are from each other in the higher band, where the shift is larger. `speeds` has moments of the pass with how
/// fast the distance grows then, in km/s. Without it the row fits every pass, and has no times.
pub fn row(down: f64, up: Option<f64>, width: f64, speeds: &[(f64, f64)]) -> Vec<Step> {
    let known = !speeds.is_empty();
    let any: Vec<(f64, f64)> = (-100..=100)
        .map(|i| (f64::from(i), f64::from(i) / 100.0 * FASTEST))
        .collect();
    let speeds = if known { speeds } else { &any };
    let higher = up.filter(|up| *up > down).unwrap_or(down);
    // How many widths the signal is away, positive while the satellite comes closer.
    let place = |speed: f64| (-speed / LIGHT * higher / width).round() as i32;
    let mut parts: Vec<(i32, &[(f64, f64)])> = Vec::new();
    for part in speeds.chunk_by(|a, b| place(a.1) == place(b.1)) {
        parts.push((place(part[0].1), part));
    }
    let round = |hz: f64| ((hz / FINE).round() * FINE) as u32;
    let steps = parts.iter().map(|(place, part)| {
        let middle = (part[0].1 + part[part.len() - 1].1) / 2.0;
        let own = f64::from(*place) * width;
        let other = |hz: f64| -middle / LIGHT * hz;
        let (receive, send) = match up {
            Some(up) if up > down => (down + other(down), Some(up - own)),
            Some(up) => (down + own, Some(up - other(up))),
            None => (down + own, None),
        };
        Step {
            receive: round(receive),
            send: send.map(round),
            time: known.then(|| (part[0].0, part[part.len() - 1].0)),
        }
    });
    let mut steps: Vec<Step> = steps.collect();
    // Each ends where the next one begins.
    for i in 1..steps.len() {
        let next = steps[i].time.map(|t| t.0);
        if let (Some(time), Some(next)) = (&mut steps[i - 1].time, next) {
            time.1 = next;
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISS: (f64, Option<f64>) = (437.8e6, Some(145.99e6));

    #[test]
    fn the_five_channels_that_everybody_uses() {
        let steps = row(ISS.0, ISS.1, 5000.0, &[]);
        let receive: Vec<_> = steps.iter().map(|s| s.receive).collect();
        let usual = [
            437_810_000,
            437_805_000,
            437_800_000,
            437_795_000,
            437_790_000,
        ];
        assert_eq!(receive, usual);
        // One sends lower while it comes closer, and higher afterwards.
        let send: Vec<_> = steps.iter().filter_map(|s| s.send).collect();
        let sent = [
            145_987_500,
            145_987_500,
            145_990_000,
            145_992_500,
            145_992_500,
        ];
        assert_eq!(send, sent);
        assert!(steps.iter().all(|s| s.time.is_none()));
    }

    #[test]
    fn the_higher_band_decides() {
        // AO-91 is heard on 2 m and called on 70 cm.
        let steps = row(145.96e6, Some(435.25e6), 5000.0, &[]);
        let send: Vec<_> = steps.iter().filter_map(|s| s.send).collect();
        let sent = [
            435_240_000,
            435_245_000,
            435_250_000,
            435_255_000,
            435_260_000,
        ];
        assert_eq!(send, sent);
        assert_eq!(steps[0].receive, 145_962_500);
        assert_eq!(steps[4].receive, 145_957_500);
    }

    #[test]
    fn times_follow_each_other() {
        // Ten minutes, fastest in the middle, as in a real pass.
        let speeds: Vec<_> = (0..=600)
            .map(|t| {
                let t = f64::from(t);
                (1000.0 + t, 6.8 * ((t - 300.0) / 100.0).tanh())
            })
            .collect();
        let steps = row(ISS.0, None, 5000.0, &speeds);
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0].time.unwrap().0, 1000.0);
        assert_eq!(steps[4].time.unwrap().1, 1600.0);
        for pair in steps.windows(2) {
            assert_eq!(pair[0].time.unwrap().1, pair[1].time.unwrap().0);
            assert!(pair[0].receive > pair[1].receive);
        }
        // Never further off than half a step.
        for (time, speed) in &speeds {
            let real = ISS.0 * (1.0 - speed / LIGHT);
            let fits = |s: &&Step| s.time.is_some_and(|(a, b)| (a..=b).contains(time));
            let step = steps.iter().find(fits).unwrap();
            assert!((f64::from(step.receive) - real).abs() < 2600.0, "{time}");
        }
        assert_eq!(row(ISS.0, None, 2500.0, &speeds).len(), 9);
    }
}
