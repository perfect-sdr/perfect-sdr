// SPDX-License-Identifier: MPL-2.0

//! What is said about a satellite, and when.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use gpui::SharedString;

use super::speech::{self, Saying, Speaker};
use crate::orbit::{Pass, SATELLITES};
use crate::station::*;
use crate::words::{Language, language, raw, t};

pub const SPEAK: &str = "Spoken announcements";
pub const WHOM: &str = "Announce";
pub const SOON: &str = "Announce the rise";
pub const UP: &str = "Say when it is up";
pub const HIGHEST: &str = "Say the highest point";
pub const SETS: &str = "Say when it sets";
pub const WHERE: &str = "Say where it is";
pub const VOICE_VOLUME: &str = "Voice volume";
/// The key of what is said about the voice itself.
pub const SPEECH: &str = "Voice of the system";

pub const FOLLOWED: &str = "The followed satellite";
pub const ALL: &str = "All with an alarm";

/// How often the place is said.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Often {
    Never,
    Seconds(f64),
    Degrees(f64),
}

pub const PLACES: [(&str, Often); 8] = [
    ("Off", Often::Never),
    ("Every minute", Often::Seconds(60.0)),
    ("Every 2 min", Often::Seconds(120.0)),
    ("Every 5 min", Often::Seconds(300.0)),
    ("Every 5°", Often::Degrees(5.0)),
    ("Every 10°", Often::Degrees(10.0)),
    ("Every 20°", Often::Degrees(20.0)),
    ("Every 45°", Often::Degrees(45.0)),
];

/// What was missed for longer than this, because the computer slept, is not said any more. In seconds.
const LATE: f64 = 20.0;
/// Between two places of the same satellite, in seconds, so that a high pass is no endless stream of numbers.
const BREATH: f64 = 8.0;

/// Something that happens once in a pass.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Event {
    Soon,
    /// It was said that it rises in so many minutes.
    Rise(u32),
    Up,
    Highest,
    SetsSoon,
    Set,
}

/// Where and when a place was said last.
type Said = (f64, f64, f64);

#[derive(Default)]
pub struct Voice {
    speaker: Option<Speaker>,
    /// What was said last, the newest at the end.
    pub said: VecDeque<String>,
    done: HashSet<(usize, Event)>,
    /// When this was done last, in seconds since 1970.
    looked: f64,
    /// The passes that are announced. They stay a moment after the end, when nobody else knows them any more.
    passes: Vec<Pass>,
    places: HashMap<usize, Said>,
    /// The voices of this system, and when that was looked up.
    known: Option<(VecDeque<&'static str>, f64)>,
}

/// A direction as one says it.
fn toward(azimuth: f64) -> &'static str {
    [
        "north",
        "northeast",
        "east",
        "southeast",
        "south",
        "southwest",
        "west",
        "northwest",
    ][(azimuth / 45.0).round() as usize % 8]
}

/// The name of a satellite in a sentence. Only the sun and the moon have one in other languages, and the sentence is
/// translated around it.
fn spoken(satellite: usize) -> SharedString {
    raw(t(SATELLITES[satellite].name))
}

/// How far two directions are apart in degrees.
fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    let turn = (a.0 - b.0 + 180.0).rem_euclid(360.0) - 180.0;
    turn.abs().max((a.1 - b.1).abs())
}

fn minutes(count: u32) -> String {
    match count {
        1 => "1 minute".into(),
        n => format!("{n} minutes"),
    }
}

impl Station {
    /// Says something in the language of the app, unless somebody transmits. `text` is English and is translated here.
    pub fn say_aloud(&mut self, text: impl Into<String>, after: f32) {
        if self.transmits_now() {
            return;
        }
        let text = t(text.into()).to_string();
        let voice = &mut self.sat.alarms.voice;
        voice.said.push_back(text.clone());
        if voice.said.len() > 30 {
            voice.said.pop_front();
        }
        // The tests only read what would be said.
        if cfg!(test) || self.silent {
            return;
        }
        let saying = Saying {
            text,
            language: match language() {
                Language::English => "en",
                Language::German => "de",
                Language::Turkish => "tr",
            },
            volume: self.percent(VOICE_VOLUME),
            after: Duration::from_secs_f32(after),
        };
        let speaker = &mut self.sat.alarms.voice.speaker;
        speaker.get_or_insert_with(Speaker::start).say(saying);
    }

    fn is_announced(&self, pass: &Pass) -> bool {
        pass.satellite == self.tracked
            || self.option(WHOM) == ALL && self.pass_alarm(pass).is_some()
    }

    /// An alarm rings, and its sound takes so many seconds.
    pub(super) fn announce_alarm(&mut self, pass: &Pass, now: f64, length: f32) {
        if !self.is_on(SPEAK) || self.option(WHOM) != ALL {
            return;
        }
        self.announce_rise(pass, now, length);
    }

    fn announce_rise(&mut self, pass: &Pass, now: f64, after: f32) {
        let left = ((pass.rise - now) / 60.0).round().max(1.0) as u32;
        // The alarm and the announcement may be set to the same time.
        let event = (pass.number, Event::Rise(left));
        if !self.sat.alarms.voice.done.insert(event) {
            return;
        }
        let (name, side) = (spoken(pass.satellite), toward(pass.azimuths[0]));
        self.say_aloud(format!("{name} rises in {}, {side}", minutes(left)), after);
    }

    /// Looks twice a second whether there is something to say.
    pub fn follow_voice(&mut self, now: f64) {
        let transmits = self.transmits_now();
        let voice = &mut self.sat.alarms.voice;
        if transmits && let Some(speaker) = voice.speaker.as_ref().filter(|s| s.is_busy()) {
            speaker.hush();
        }
        let before = voice.looked;
        if (0.0..0.5).contains(&(now - before)) {
            return;
        }
        voice.looked = now;
        let known = voice.known.as_ref();
        if known.is_none_or(|k| !(0.0..10.0).contains(&(now - k.1))) {
            voice.known = Some((speech::voices(), now));
        }
        if !self.is_on(SPEAK) {
            let voice = &mut self.sat.alarms.voice;
            (voice.passes, voice.places) = Default::default();
            return;
        }
        // Newer orbits move the times a little.
        let mut passes: Vec<Pass> = self.sky.passes(now).copied().collect();
        passes.retain(|p| p.rise < now + 3600.0 && self.is_announced(p));
        let old = std::mem::take(&mut self.sat.alarms.voice.passes);
        let gone = |p: &Pass| p.set <= now && now - p.set < LATE;
        let known = |p: &Pass| passes.iter().any(|q| q.number == p.number);
        let over: Vec<Pass> = old.into_iter().filter(|p| gone(p) && !known(p)).collect();
        passes.extend(over);
        for pass in &passes {
            self.announce_pass(pass, now);
        }
        let voice = &mut self.sat.alarms.voice;
        voice
            .places
            .retain(|s, _| passes.iter().any(|p| p.satellite == *s));
        voice.passes = passes;
        if voice.done.len() > 500 {
            voice.done.clear();
        }
    }

    fn announce_pass(&mut self, pass: &Pass, now: f64) {
        let soon = self.option(SOON).strip_suffix(" min");
        let soon = soon.and_then(|m| m.parse::<f64>().ok());
        let soon = soon.filter(|_| pass.satellite == self.tracked);
        let events = [
            soon.map(|m| (Event::Soon, pass.rise - m * 60.0)),
            self.is_on(UP).then_some((Event::Up, pass.rise)),
            self.is_on(HIGHEST).then_some((Event::Highest, pass.top)),
            self.is_on(SETS)
                .then_some((Event::SetsSoon, pass.set - 60.0)),
            self.is_on(SETS).then_some((Event::Set, pass.set)),
        ];
        let name = spoken(pass.satellite);
        let mut said = false;
        for (event, time) in events.into_iter().flatten() {
            if !(0.0..LATE).contains(&(now - time)) {
                continue;
            }
            if !self.sat.alarms.voice.done.insert((pass.number, event)) {
                continue;
            }
            said = true;
            let [rise, top, set] = pass.azimuths.map(toward);
            match event {
                Event::Soon | Event::Rise(_) => self.announce_rise(pass, now, 0.0),
                Event::Up => self.say_aloud(format!("{name} is above the horizon, {rise}"), 0.0),
                Event::Highest => {
                    let height = pass.highest;
                    let text =
                        format!("{name} is at its highest point, {height:.0} degrees, {top}");
                    self.say_aloud(text, 0.0);
                }
                Event::SetsSoon => self.say_aloud(format!("{name} sets in 1 minute, {set}"), 0.0),
                Event::Set => self.say_aloud(format!("{name} has set"), 0.0),
            }
        }
        self.announce_place(pass, now, said);
    }

    /// Azimuth and elevation, if it is time for them. Not right behind something else.
    fn announce_place(&mut self, pass: &Pass, now: f64, said: bool) {
        let often = PLACES.iter().find(|p| p.0 == self.option(WHERE));
        let often = often.map_or(Often::Never, |p| p.1);
        if often == Often::Never || !(pass.rise..pass.set - 5.0).contains(&now) {
            return;
        }
        let view = self.sky.view(pass.satellite, now);
        let Some(view) = view.filter(|v| v.elevation >= 0.0) else {
            return;
        };
        let place = (now, view.azimuth, view.elevation);
        let places = &mut self.sat.alarms.voice.places;
        // The first look only starts the clock.
        let last = *places.entry(pass.satellite).or_insert(place);
        let due = match often {
            Often::Never => false,
            Often::Seconds(wait) => now - last.0 >= wait,
            Often::Degrees(far) => {
                now - last.0 >= BREATH && apart((last.1, last.2), (place.1, place.2)) >= far
            }
        };
        if said || !due {
            return;
        }
        places.insert(pass.satellite, place);
        self.speak_place(pass.satellite, now);
    }

    fn speak_place(&mut self, satellite: usize, now: f64) -> bool {
        let Some(view) = self.sky.view(satellite, now) else {
            return false;
        };
        let name = spoken(satellite);
        if view.elevation < 0.0 {
            let side = toward(view.azimuth);
            self.say_aloud(format!("{name} is below the horizon, {side}"), 0.0);
            return true;
        }
        let place = format!(
            "azimuth {:.0}, elevation {:.0}",
            view.azimuth.round() % 360.0,
            view.elevation
        );
        self.say_aloud(format!("{name}: {place}"), 0.0);
        true
    }

    /// Where the followed satellite is now, for whoever asks.
    pub fn say_place(&mut self) {
        if !self.speak_place(self.tracked, now()) {
            self.say("Its place is not known: orbit data or your location is missing");
        }
    }

    pub fn try_voice(&mut self) {
        if self.silent {
            return self.say("The app was started without sound (--mute)");
        }
        self.sat.alarms.voice.known = None;
        if self.voices().is_empty() {
            return self.say(speech::MISSING);
        }
        let name = spoken(self.tracked);
        self.say_aloud(format!("{name} rises in {}, {}", minutes(2), "west"), 0.0);
    }

    /// The programs or parts of the system that can speak. Looked up again every now and then.
    fn voices(&self) -> VecDeque<&'static str> {
        match &self.sat.alarms.voice.known {
            Some((voices, _)) => voices.clone(),
            None => speech::voices(),
        }
    }

    /// Which voice there is, or what is missing.
    pub fn voice_words(&self) -> String {
        let voice = &self.sat.alarms.voice;
        let problem = voice.speaker.as_ref().and_then(Speaker::problem);
        match (problem, self.voices().front()) {
            (Some(problem), _) => problem,
            (None, Some(name)) => name.to_string(),
            (None, None) => speech::MISSING.into(),
        }
    }

    /// Whether there is a voice at all.
    pub fn has_voice(&self) -> bool {
        !self.voices().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_across_the_north() {
        assert_eq!(apart((350.0, 10.0), (10.0, 12.0)), 20.0);
        assert_eq!(apart((10.0, 10.0), (12.0, 40.0)), 30.0);
        assert_eq!((toward(338.0), toward(180.0)), ("north", "south"));
        assert_eq!(
            (minutes(1), minutes(5)),
            ("1 minute".into(), "5 minutes".into())
        );
    }
}
