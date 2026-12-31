// SPDX-License-Identifier: MPL-2.0

//! The sun and the magnetic field in short, for every part of the app: one line of numbers, and alarms.

use gpui::{AnyElement, Context, Div, Stateful, SystemNotification, div, px, rgb};
use perfect_sdr_propagation::reports::{BANDS, Condition};
use perfect_sdr_propagation::vhf::{self, Chance};
use perfect_sdr_propagation::{Point, space, sun};

use crate::propagation::{VIEW, kilometres};
use crate::propagation_data::File;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;
use crate::{solar_layers, words};

/// The switch for the line below Listen and the logbook.
pub const LINE: &str = "Solar line";
/// The alarms, and the band of the first one.
pub const OPENS: &str = "Band opens";
pub const BAND: &str = "Band to watch";
pub const STORM: &str = "Magnetic storm begins";
pub const BLACKOUT: &str = "Radio blackout begins";
pub const AURORA: &str = "Aurora possible here";

/// The numbers that belong to a contact. None is older than two days.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Solar {
    pub flux: Option<f64>,
    pub spots: Option<f64>,
    pub a: Option<f64>,
    pub k: Option<f64>,
}

/// Which alarms went off and are not over yet.
#[derive(Default)]
pub struct Told {
    open: bool,
    /// The band that was meant.
    band: &'static str,
    storm: bool,
    blackout: bool,
    aurora: bool,
    #[cfg(test)]
    pub rung: Vec<String>,
}

/// Whether an alarm goes off: once, and again only after it was `over`. What is not known is neither.
fn begins(told: &mut bool, on: bool, there: bool, over: bool) -> bool {
    if !on || over {
        *told = false;
    }
    let new = on && there && !*told;
    *told |= new;
    new
}

/// When the sun rises or sets next, within a day.
fn next_of_the_sun(at: Point, time: f64) -> Option<(&'static str, f64)> {
    let days = [sun::day(at, time), sun::day(at, time + 86_400.0)];
    days.iter()
        .flat_map(|d| [("Sunrise", d.rise), ("Sunset", d.set)])
        .filter_map(|(name, at)| Some((name, at?)))
        .filter(|(_, at)| (time..time + 86_400.0).contains(at))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

impl Station {
    /// The sun and the magnetic field of now.
    pub fn solar_now(&self) -> Solar {
        let (time, p) = (now(), &self.propagation);
        let (flux, spots) = p.sun_now(time);
        Solar {
            flux,
            spots,
            a: p.a_now(time),
            k: p.kp_now(time),
        }
    }

    /// Whether any window shows a part of the Propagation screen.
    pub fn shows_propagation(&self) -> bool {
        self.screen == Screen::Propagation || self.shows_one_of(Module::of(Screen::Propagation))
    }

    fn shows_one_of(&self, modules: &[Module]) -> bool {
        modules.iter().any(|m| self.is_out(*m))
    }

    /// Whether the charts of the sun are open.
    fn shows_the_sun(&self) -> bool {
        let here = self.screen == Screen::Propagation
            && match self.phone.on {
                true => self.phone_shows_the_sun(),
                false => self.option(VIEW) == "Sun",
            };
        here || self.shows_one_of(&[Module::SunChart, Module::SolarCycle])
    }

    fn shows_the_map(&self) -> bool {
        let here = self.screen == Screen::Propagation
            && match self.phone.on {
                true => self.phone_shows_the_air_map(),
                false => self.option(VIEW) == "Map",
            };
        here || self.shows_one_of(&[Module::PropagationMap])
    }

    /// The files that something needs now. The numbers of the sun are always among them, large ones only while they are
    /// shown.
    pub fn wanted_files(&self) -> Vec<File> {
        let mut files = File::NOW.to_vec();
        if self.shows_propagation() {
            files = File::BANDS.to_vec();
        } else if self.is_on(OPENS) || self.shows_open_bands() {
            files.push(File::Reports);
        }
        if self.shows_the_sun() {
            files.extend([
                File::Cycle,
                File::Expected,
                File::XraysNow,
                File::Flare,
                File::Wind,
                File::WindField,
            ]);
            // 2 MB. A phone has the last hours, which are 160 KB.
            if !self.phone.on {
                files.push(File::Xrays);
            }
        }
        let map = self.shows_the_map();
        if map && self.is_on(solar_layers::AURORA) {
            files.push(File::Aurora);
        }
        if map && self.is_on(solar_layers::ABSORPTION) {
            files.push(File::Absorption);
        }
        files
    }

    /// Whether 2 m can come back from an aurora, as seen from the own place.
    pub fn aurora_here(&self) -> Option<Chance> {
        let kp = self.propagation.kp_now(now())?;
        Some(vhf::aurora(self.home_point()?, kp))
    }

    /// What 6 m and 2 m can hope for.
    pub fn vhf_words(&self) -> [(&'static str, &'static str); 2] {
        let time = now();
        let aurora = match (self.home_point(), self.aurora_here()) {
            (None, _) => "Enter your location to see how likely it is",
            (_, None) => "Unknown",
            (_, Some(Chance::Unlikely)) => {
                "Unlikely. The magnetic field is too quiet for your place."
            }
            (_, Some(Chance::Possible)) => {
                "Possible. On 6 m and 2 m listen toward the pole for rough, hoarse signals in CW and SSB."
            }
            (_, Some(Chance::Likely)) => {
                "Likely. On 6 m and 2 m turn the antenna toward the pole. Signals sound rough and hoarse, CW gets through best."
            }
        };
        let open = self.propagation.openings(time).and_then(|o| {
            let six = BANDS.iter().position(|b| b.name == "6 m")?;
            Some(o.bands[six].condition())
        });
        let sporadic = self
            .home_point()
            .map_or("Enter your location to see how likely it is", |h| {
                vhf::sporadic_e(h, time, open)
            });
        [("Aurora", aurora), ("Sporadic E", sporadic)]
    }

    /// The numbers in short, such as SFI 92, A 5, K 1, Quiet. Sunset 16:42 UTC. Each part is shown and translated for itself.
    pub fn solar_parts(&self) -> Vec<String> {
        let (time, is) = (now(), self.solar_now());
        let number = |name: &str, v: Option<f64>| v.map(|v| format!("{name} {v:.0}"));
        let mut parts: Vec<String> = [
            number("SFI", is.flux),
            number("A", is.a),
            number("K", is.k),
            is.k.map(|k| space::field(k).to_string()),
        ]
        .into_iter()
        .flatten()
        .collect();
        if let Some(home) = self.home_point() {
            let next = next_of_the_sun(home, time);
            parts.extend(next.map(|(name, at)| format!("{name} {} UTC", &clock_at(at)[..5])));
            if sun::light(home, time).is_grey() {
                parts.push("Grey line now".into());
            }
        }
        parts
    }

    /// The same as a line that opens the charts, for the edge of any screen.
    pub fn solar_line(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let parts = self.solar_parts();
        if !self.is_on(LINE) || parts.is_empty() {
            return None;
        }
        let parts = parts.into_iter().map(|part| {
            let grey = part == "Grey line now";
            div()
                .flex_none()
                .when(grey, |d| d.text_color(rgb(hue().accent)))
                .child(part)
        });
        let line = row()
            .id("solar line")
            .flex_none()
            .h(px(tight(28.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(14.0)))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
            .children(parts)
            .on_click(Self::act(cx, Self::show_the_sun));
        Some(line)
    }

    /// The line below the two screens where contacts are made and written.
    pub fn solar_foot(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let here = matches!(self.screen, Screen::Receive | Screen::Logbook);
        let line = here.then(|| self.solar_line(cx));
        line.flatten().map(IntoElement::into_any_element)
    }

    /// Opens the charts, wherever they are on this device.
    pub fn show_the_sun(&mut self) {
        self.set_option(VIEW, "Sun");
        self.show(Screen::Propagation);
        if self.phone.on {
            self.phone_opens_the_sun();
        }
    }

    /// The alarms that were switched on.
    pub fn tell_of_the_sun(&mut self) {
        let time = now();
        let mut told = std::mem::take(&mut self.propagation.told);
        let mut news: Vec<(String, String)> = Vec::new();
        let p = &self.propagation;

        let band = self.option(BAND);
        if told.band != band {
            (told.band, told.open) = (band, false);
        }
        let state = p.openings(time).and_then(|o| {
            let i = BANDS.iter().position(|b| b.name == band)?;
            Some(&o.bands[i])
        });
        let condition = state.map(|s| s.condition());
        let open = condition.is_some_and(|c| c >= Condition::Good);
        let over = condition.is_some_and(|c| c <= Condition::Poor);
        if begins(&mut told.open, self.is_on(OPENS), open, over)
            && let Some(state) = state
        {
            let far = state
                .farthest()
                .map_or(String::new(), |km| format!(", farthest {}", kilometres(km)));
            news.push((
                format!("{band} is open"),
                format!("{} reports in the last hour{far}", state.count),
            ));
        }

        let kp = p.kp_now(time);
        let is = |test: fn(f64) -> bool| kp.is_some_and(test);
        if begins(
            &mut told.storm,
            self.is_on(STORM),
            is(|k| k >= 5.0),
            is(|k| k < 4.0),
        ) {
            news.push((
                "Magnetic storm".into(),
                format!(
                    "Kp {:.1}. Shortwave gets weaker, most of all in the north and south",
                    kp.unwrap_or_default()
                ),
            ));
        }

        let blackout = p.scales(time).map(|s| s.blackout);
        if begins(
            &mut told.blackout,
            self.is_on(BLACKOUT),
            blackout.is_some_and(|r| r >= 1),
            blackout == Some(0),
        ) {
            news.push((
                "Radio blackout".into(),
                format!(
                    "R{} of 5. Where it is day the lower shortwave bands are weak for up to some hours",
                    blackout.unwrap_or_default()
                ),
            ));
        }

        let aurora = self.aurora_here();
        if begins(
            &mut told.aurora,
            self.is_on(AURORA),
            aurora.is_some_and(|c| c > Chance::Unlikely),
            aurora == Some(Chance::Unlikely),
        ) {
            news.push((
                "Aurora possible".into(),
                format!(
                    "Kp {:.1}. Turn the antenna toward the pole on 6 m and 2 m",
                    kp.unwrap_or_default()
                ),
            ));
        }
        #[cfg(test)]
        told.rung
            .extend(news.iter().map(|(title, text)| format!("{title}. {text}")));
        self.propagation.told = told;
        for (title, text) in news {
            self.say(format!("{title}. {text}"));
            self.watch.news.push(SystemNotification {
                tag: format!("sun {title}").into(),
                title: words::t(title),
                body: words::t(text),
                actions: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alarm_goes_off_once() {
        let mut told = false;
        let mut step = |on, there, over| begins(&mut told, on, there, over);
        assert!(!step(true, false, true));
        assert!(step(true, true, false));
        assert!(!step(true, true, false));
        // Between the two marks, or when nothing is known, it is the same event.
        assert!(!step(true, false, false));
        assert!(!step(true, true, false));
        assert!(!step(true, false, true));
        assert!(step(true, true, false));
        // Switched off and on again it tells what is there.
        assert!(!step(false, true, false));
        assert!(step(true, true, false));
    }

    #[test]
    fn knows_what_the_sun_does_next() {
        // 27 December 2026, 12:00 UTC in Istanbul: it sets at about 14:42 UTC, and rises at about 05:27.
        let noon = 1_798_372_800.0;
        let istanbul = (41.0, 29.0);
        let (name, at) = next_of_the_sun(istanbul, noon).unwrap();
        assert_eq!((name, &clock_at(at)[..3]), ("Sunset", "14:"));
        let (name, at) = next_of_the_sun(istanbul, at + 60.0).unwrap();
        assert_eq!((name, &clock_at(at)[..3]), ("Sunrise", "05:"));
        // In the polar night it does neither.
        assert_eq!(next_of_the_sun((78.2, 15.6), noon), None);
    }
}
