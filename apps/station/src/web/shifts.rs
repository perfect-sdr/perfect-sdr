// SPDX-License-Identifier: MPL-2.0

//! One radio that changes between bands by the clock, such as 40 m at night and 20 m by day.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use perfect_sdr_remote::View;

use super::choice::Choices;
use super::crowd::Crowd;
use super::hours::Hours;
use crate::room::Radio;

/// Now in seconds since 1970.
pub fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs_f64()
}

/// Which band the radio has at this time. Each has its times, and the one without any counts in all other hours.
pub fn active<'a>(bands: impl Iterator<Item = &'a [Hours]> + Clone, now: f64) -> usize {
    let is_now = |times: &[Hours]| times.iter().any(|t| t.is_now(now));
    let usual = bands.clone().position(<[Hours]>::is_empty);
    let own = bands.clone().position(is_now);
    own.or(usual).unwrap_or(0)
}

/// When the radio changes the next time, and to which band.
pub fn change<'a>(
    bands: impl Iterator<Item = &'a [Hours]> + Clone,
    now: f64,
) -> Option<(f64, usize)> {
    let here = active(bands.clone(), now);
    let mut at = now;
    // Where times overlap, the end of one changes nothing.
    for _ in 0..20 {
        let times = bands.clone().flatten().filter_map(|t| t.next(at));
        let edges = times.flat_map(|(from, to)| [from, to]).filter(|t| *t > at);
        at = edges.min_by(f64::total_cmp)?;
        let next = active(bands.clone(), at);
        if next != here {
            return Some((at, next));
        }
    }
    None
}

/// Those who listen with one radio, whatever band it has.
pub struct Shifts {
    bands: Vec<(Vec<Hours>, Crowd)>,
    active: usize,
    /// What visitors have chosen, and the name of this radio there.
    choices: Option<(Arc<Choices>, String)>,
}

impl Shifts {
    /// Each band with its times. At least one.
    pub fn new(bands: Vec<(Vec<Hours>, Crowd)>) -> Self {
        let active = active(bands.iter().map(|b| b.0.as_slice()), now());
        Self {
            bands,
            active,
            choices: None,
        }
    }

    /// Visitors may change the band. `radio` is the name of this one in the settings.
    pub fn with_choices(mut self, choices: Arc<Choices>, radio: &str) -> Self {
        self.choices = Some((choices, radio.to_string()));
        self
    }

    /// The band that the radio is to have now.
    fn wanted(&self) -> usize {
        let now = now();
        let clock = active(self.bands.iter().map(|b| b.0.as_slice()), now);
        let Some((choices, radio)) = &self.choices else {
            return clock;
        };
        let place = |band: usize| self.bands[band].1.place();
        let listeners = self.crowd().listeners();
        let chosen = choices.active(radio, place(clock), listeners, now);
        let found = (0..self.bands.len()).find(|band| place(*band) == chosen);
        found.unwrap_or(clock)
    }

    fn crowd(&self) -> &Crowd {
        &self.bands[self.active].1
    }

    /// Whether nobody needs the radio.
    pub fn is_empty(&self) -> bool {
        self.crowd().is_empty()
    }

    /// The detail of the picture that is needed.
    pub fn bins(&self) -> usize {
        self.crowd().bins()
    }

    /// See [`Crowd::follow`]. When it is time everybody comes along to the next band.
    pub fn follow(&mut self, radio: &mut dyn Radio, may_move: bool, is_used: bool) {
        if self.bands.len() > 1 {
            let active = self.wanted();
            let place = self.bands[active].1.place();
            if active != self.active {
                self.bands[self.active].1.leave(radio, place);
                self.active = active;
            }
            let others = self.bands.iter_mut().enumerate();
            let others = others.filter(|(i, _)| *i != active);
            others.for_each(|(_, (_, crowd))| crowd.refuse(place));
        }
        let crowd = &mut self.bands[self.active].1;
        crowd.follow(radio, may_move, is_used);
    }

    pub fn serve(&mut self, radio: &mut dyn Radio, views: &[View]) {
        self.bands[self.active].1.serve(radio, views);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radio_changes_by_the_clock() {
        let read = |text: &str| vec![Hours::read(text, None).unwrap()];
        let bands = [
            Vec::new(),
            read("18:00-06:00 UTC"),
            read("Sun 05:00-07:00 UTC"),
        ];
        let bands = || bands.iter().map(Vec::as_slice);
        // 2027-01-02, a Saturday, at midnight.
        let day = 1_798_848_000.0;
        let hour = |h: f64| day + h * 3600.0;
        assert_eq!(active(bands(), hour(5.9)), 1);
        assert_eq!(active(bands(), hour(12.0)), 0);
        assert_eq!(change(bands(), hour(5.0)), Some((hour(6.0), 0)));
        assert_eq!(change(bands(), hour(12.0)), Some((hour(18.0), 1)));
        // On Sunday the net begins while the night still runs, which stands before it.
        assert_eq!(change(bands(), hour(28.0)), Some((hour(30.0), 2)));
        assert_eq!(change(bands(), hour(30.5)), Some((hour(31.0), 0)));
        assert_eq!(change(bands().take(1), hour(1.0)), None);
    }
}
