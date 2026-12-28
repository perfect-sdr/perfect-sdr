// SPDX-License-Identifier: MPL-2.0

//! Alarms before a pass, and a voice that says what a satellite does.
//!
//! An alarm belongs to a satellite, to whichever one is followed, or to a single pass that got a bell in the list. All of
//! them are kept in one text, and the bells in another. The older option "Remind me before a pass" still tells about the
//! followed satellite and about passes that will be recorded; it has no sound.

mod speech;
mod voice;

use std::collections::{HashMap, VecDeque};

use gpui::SystemNotification;
use perfect_sdr_engine::Note;

use super::{Part, units};
use crate::dialogs::Item;
use crate::orbit::{self, Pass, SATELLITES};
use crate::passes::REMIND;
use crate::station::*;
use crate::words::t;

pub use voice::{HIGHEST, SETS, SOON, SPEAK, SPEECH, UP, VOICE_VOLUME, WHERE, WHOM};

/// The texts in which the alarms and the bells of single passes are kept.
const RULES: &str = "Satellite alarms";
const BELLS: &str = "Passes with a bell";
pub const VOLUME: &str = "Alarm volume";
/// The key of the explanation of the whole list.
pub const LIST: &str = "Alarms before a pass";
pub const BELL: &str = "Alarm for this pass";

const PERCENT: &[&str] = &["10 %", "25 %", "50 %", "75 %", "100 %"];
/// Minutes before the rise.
pub const LEADS: [u32; 7] = [1, 2, 5, 10, 15, 30, 60];
/// The lowest passes that ring, in degrees.
pub const LOWEST: [u32; 6] = [0, 10, 20, 30, 45, 60];

pub const NO_SOUND: &str = "No sound";
/// The sounds: pitch in Hz and seconds of each note.
pub const SOUNDS: [(&str, &[Note]); 7] = [
    ("Bell", &[(880.0, 0.9), (880.0, 0.9)]),
    (
        "Chime",
        &[(523.25, 0.3), (659.25, 0.3), (783.99, 0.3), (1046.5, 0.8)],
    ),
    (
        "Two tones",
        &[(660.0, 0.3), (880.0, 0.3), (660.0, 0.3), (880.0, 0.5)],
    ),
    (
        "Rising",
        &[
            (440.0, 0.15),
            (554.37, 0.15),
            (659.25, 0.15),
            (880.0, 0.15),
            (1108.7, 0.4),
        ],
    ),
    (
        "Beeps",
        &[
            (1000.0, 0.12),
            (0.0, 0.1),
            (1000.0, 0.12),
            (0.0, 0.1),
            (1000.0, 0.12),
            (0.0, 0.4),
            (1000.0, 0.12),
            (0.0, 0.1),
            (1000.0, 0.12),
            (0.0, 0.1),
            (1000.0, 0.12),
        ],
    ),
    (
        // SAT in Morse.
        "Morse",
        &[
            (700.0, 0.08),
            (0.0, 0.08),
            (700.0, 0.08),
            (0.0, 0.08),
            (700.0, 0.08),
            (0.0, 0.24),
            (700.0, 0.08),
            (0.0, 0.08),
            (700.0, 0.24),
            (0.0, 0.24),
            (700.0, 0.24),
        ],
    ),
    (NO_SOUND, &[]),
];

pub const PART: Part = Part {
    help: &[
        (
            LIST,
            "Rings and shows a notice before a satellite rises. Each satellite can have its own times, its own sound and a lowest height, and can stay quiet at night. The bell in the list of passes switches a single pass on or off.",
        ),
        (
            BELL,
            "Switches the alarm for this one pass on or off, whatever is set for its satellite.",
        ),
        (
            VOLUME,
            "How loud the alarms are. It does not depend on the main volume, so an alarm is also heard while the radio is turned down.",
        ),
        (
            SPEAK,
            "Says aloud when a satellite is about to rise, is up, is at its highest point and sets, in the language of the app. It is quiet while you transmit.",
        ),
        (
            WHOM,
            "Whether only the satellite you follow is announced, or also every pass that has an alarm.",
        ),
        (
            voice::SOON,
            "How long before the rise of the followed satellite it is said. Passes with an alarm are announced when the alarm rings.",
        ),
        (
            UP,
            "Says when the satellite comes over the horizon, and where.",
        ),
        (
            HIGHEST,
            "Says when the satellite is as high as it gets in this pass.",
        ),
        (
            SETS,
            "Says it one minute before the satellite sets, and once more when it has set.",
        ),
        (
            WHERE,
            "Says azimuth and elevation again and again during a pass, to turn an antenna by hand without looking at the screen: after some time, or when the satellite has moved so far.",
        ),
        (VOICE_VOLUME, "How loud the voice is."),
        (
            SPEECH,
            "The voice comes with the system. On Linux it is a program that has to be installed: Speech Dispatcher or eSpeak NG.",
        ),
    ],
    options: &[
        (VOLUME, "50 %"),
        (WHOM, voice::FOLLOWED),
        (voice::SOON, "2 min"),
        (WHERE, "Every 2 min"),
        (VOICE_VOLUME, "100 %"),
    ],
    switches: &[(SPEAK, false), (UP, true), (HIGHEST, true), (SETS, true)],
    texts: &[(RULES, ""), (BELLS, "")],
    typed: &[],
    entries: |name| match name {
        VOLUME | VOICE_VOLUME => Some(PERCENT.to_vec()),
        WHOM => Some(vec![voice::FOLLOWED, voice::ALL]),
        voice::SOON => Some(vec!["Off", "1 min", "2 min", "5 min", "10 min", "15 min"]),
        WHERE => Some(voice::PLACES.iter().map(|p| p.0).collect()),
        _ => None,
    },
    settings: || {
        vec![
            ("Alarms", Item::Heading),
            (
                LIST,
                Item::State(Station::alarm_words, |_| {
                    Some(("Open", Station::show_alarms))
                }),
            ),
            (VOLUME, Item::Options),
            ("Announcements", Item::Heading),
            (SPEAK, Item::Check),
            (
                SPEECH,
                Item::State(Station::voice_words, |_| Some(("Try", Station::try_voice))),
            ),
            (WHOM, Item::Options),
            (voice::SOON, Item::Options),
            (UP, Item::Check),
            (HIGHEST, Item::Check),
            (SETS, Item::Check),
            (WHERE, Item::Options),
            (VOICE_VOLUME, Item::Options),
        ]
    },
    functions: &[
        ("Satellite alarms", "Satellites", LIST, Station::show_alarms),
        (
            "Alarm for the next pass",
            "Satellites",
            BELL,
            Station::toggle_next_alarm,
        ),
        ("Try the voice", "Satellites", SPEAK, Station::try_voice),
        ("Follow the next favorite", "Satellites", "", |s| {
            s.step_satellite(1)
        }),
        ("Follow the previous favorite", "Satellites", "", |s| {
            s.step_satellite(-1)
        }),
        (
            "Say where the satellite is",
            "Satellites",
            WHERE,
            Station::say_place,
        ),
    ],
    follow: Station::follow_voice,
};

/// What an alarm is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    /// Whichever satellite is followed.
    Followed,
    /// Its number in the catalog.
    Satellite(u64),
    /// Passes that got a bell in the list, if their satellite has no alarm.
    Single,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub of: Of,
    pub on: bool,
    /// Minutes before the rise, the longest first.
    pub leads: Vec<u32>,
    /// Passes that stay below are left out, in degrees.
    pub lowest: u32,
    /// Only for passes that rise from this hour to that one, in local time.
    pub hours: Option<(u32, u32)>,
    pub sound: &'static str,
}

fn sound(name: &str) -> Option<&'static (&'static str, &'static [Note])> {
    SOUNDS.iter().find(|s| s.0.eq_ignore_ascii_case(name))
}

impl Rule {
    pub fn new(of: Of) -> Self {
        Self {
            of,
            on: true,
            leads: vec![10],
            lowest: 0,
            hours: None,
            sound: SOUNDS[0].0,
        }
    }

    /// Such as `25544 on 10,2 20 8-22 Two tones`.
    fn read(text: &str) -> Option<Self> {
        let mut words = text.trim().splitn(6, ' ');
        let of = match words.next()? {
            "followed" => Of::Followed,
            "single" => Of::Single,
            number => Of::Satellite(number.parse().ok()?),
        };
        let on = words.next()? == "on";
        let leads = words.next()?.split(',').filter_map(|l| l.parse().ok());
        let mut rule = Self {
            on,
            leads: Vec::new(),
            lowest: words.next()?.parse().ok()?,
            hours: words.next()?.split_once('-').and_then(|(from, to)| {
                let hour = |t: &str| t.parse().ok().filter(|h| *h < 24);
                Some((hour(from)?, hour(to)?))
            }),
            sound: sound(words.next()?)?.0,
            of,
        };
        rule.set_leads(leads);
        Some(rule)
    }

    fn write(&self) -> String {
        let of = match self.of {
            Of::Followed => "followed".to_string(),
            Of::Single => "single".into(),
            Of::Satellite(number) => number.to_string(),
        };
        let leads: Vec<String> = self.leads.iter().map(u32::to_string).collect();
        // A field must not be empty.
        let leads = match leads.is_empty() {
            true => "none".into(),
            false => leads.join(","),
        };
        let hours = self
            .hours
            .map_or("always".into(), |(from, to)| format!("{from}-{to}"));
        let on = if self.on { "on" } else { "off" };
        let (lowest, sound) = (self.lowest, self.sound);
        format!("{of} {on} {leads} {lowest} {hours} {sound}")
    }

    /// Only times that can be chosen, each once.
    pub fn set_leads(&mut self, leads: impl Iterator<Item = u32>) {
        self.leads = leads.filter(|l| LEADS.contains(l)).collect();
        self.leads.sort_by_key(|l| std::cmp::Reverse(*l));
        self.leads.dedup();
    }

    pub fn toggle_lead(&mut self, lead: u32) {
        let mut leads = self.leads.clone();
        match leads.iter().position(|l| *l == lead) {
            Some(index) => _ = leads.remove(index),
            None => leads.push(lead),
        }
        self.set_leads(leads.into_iter());
    }

    fn fits(&self, pass: &Pass) -> bool {
        self.on && pass.highest >= f64::from(self.lowest) && self.fits_hour(pass.rise)
    }

    fn fits_hour(&self, time: f64) -> bool {
        let Some((from, to)) = self.hours else {
            return true;
        };
        let hour = ((time + units::ahead(time)) / 3600.0).rem_euclid(24.0) as u32;
        match from.cmp(&to) {
            std::cmp::Ordering::Less => (from..to).contains(&hour),
            std::cmp::Ordering::Equal => true,
            // Over midnight.
            std::cmp::Ordering::Greater => hour >= from || hour < to,
        }
    }

    /// Everything that is set, in the language of the app.
    pub fn words(&self) -> String {
        let mut parts = Vec::new();
        let leads: Vec<String> = self.leads.iter().map(u32::to_string).collect();
        parts.push(match self.leads.is_empty() {
            true => t("Choose a time").to_string(),
            false => t(format!("{} min before", leads.join(" + "))).to_string(),
        });
        if self.lowest > 0 && self.of != Of::Single {
            parts.push(t(format!("from {}°", self.lowest)).to_string());
        }
        if let Some((from, to)) = self.hours.filter(|_| self.of != Of::Single) {
            parts.push(format!("{from}:00\u{2013}{to}:00"));
        }
        parts.push(t(self.sound).to_string());
        parts.join(", ")
    }
}

/// When a pass rings, and how.
#[derive(Clone, PartialEq, Debug)]
pub struct Alarm {
    /// Minutes before the rise, the longest first.
    pub leads: Vec<u32>,
    pub sound: &'static str,
}

/// The bells of single passes, on or off. Newer orbit data moves a pass a little; it is the same one within 20 minutes.
#[derive(Default)]
struct Bells(Vec<(u64, f64, bool)>);

impl Bells {
    fn read(text: &str) -> Self {
        let one = |word: &str| {
            let (satellite, rest) = word.split_once('@')?;
            let (rise, on) = rest.split_once('=')?;
            let rise = rise.parse().ok().filter(|r: &f64| r.is_finite())?;
            Some((satellite.parse().ok()?, rise, on == "on"))
        };
        Self(text.split_whitespace().filter_map(one).collect())
    }

    fn write(&self) -> String {
        let word = |(s, r, on): &(u64, f64, bool)| {
            format!("{s}@{r:.0}={}", if *on { "on" } else { "off" })
        };
        self.0.iter().map(word).collect::<Vec<_>>().join(" ")
    }

    fn is(bell: &(u64, f64, bool), pass: &Pass) -> bool {
        bell.0 == pass.satellite().number && (bell.1 - pass.rise).abs() < 1200.0
    }

    fn of(&self, pass: &Pass) -> Option<bool> {
        self.0.iter().find(|b| Self::is(b, pass)).map(|b| b.2)
    }

    fn set(&mut self, pass: &Pass, on: bool, now: f64) {
        self.0
            .retain(|b| !Self::is(b, pass) && b.1 > now - 86_400.0);
        self.0.push((pass.satellite().number, pass.rise, on));
    }
}

/// An alarm that rang.
#[derive(Clone, Debug)]
pub struct Rang {
    pub time: f64,
    pub text: String,
    pub sound: &'static str,
}

#[derive(Default)]
pub struct Alarms {
    /// The shortest time before the rise at which a pass has rung.
    rung: HashMap<usize, u32>,
    /// The last ones, the newest at the end.
    pub last: VecDeque<Rang>,
    /// The alarm whose settings are open in the list.
    pub open: Option<Of>,
    /// The satellites that can get one are shown.
    pub adding: bool,
    pub voice: voice::Voice,
}

impl Station {
    /// All alarms. The one for single passes is always there and comes last.
    pub fn alarm_rules(&self) -> Vec<Rule> {
        let all = self.text(RULES).split(';').filter_map(Rule::read);
        let mut all: Vec<Rule> = all.collect();
        let single = all.iter().position(|r| r.of == Of::Single);
        let single = single.map_or_else(|| Rule::new(Of::Single), |i| all.remove(i));
        all.push(single);
        all
    }

    fn keep_rules(&mut self, rules: &[Rule]) {
        let rules: Vec<String> = rules.iter().map(Rule::write).collect();
        self.texts.insert(RULES, rules.join(";"));
        self.unsaved = true;
    }

    /// Changes an alarm, and makes it first if there is none yet.
    pub fn change_alarm(&mut self, of: Of, change: impl FnOnce(&mut Rule)) {
        let mut rules = self.alarm_rules();
        match rules.iter_mut().find(|r| r.of == of) {
            Some(rule) => change(rule),
            None => {
                let mut rule = Rule::new(of);
                change(&mut rule);
                rules.insert(rules.len() - 1, rule);
            }
        }
        self.keep_rules(&rules);
    }

    pub fn remove_alarm(&mut self, of: Of) {
        let mut rules = self.alarm_rules();
        rules.retain(|r| r.of != of);
        self.keep_rules(&rules);
    }

    /// The name of what an alarm is about.
    pub fn alarm_name(&self, of: Of) -> String {
        match of {
            Of::Followed => "The followed satellite".into(),
            Of::Single => "Single passes with a bell".into(),
            Of::Satellite(number) => SATELLITES
                .iter()
                .find(|s| s.number == number)
                .map_or_else(|| format!("Satellite {number}"), |s| s.name.to_string()),
        }
    }

    /// The satellites that have no alarm yet: those in the list, the followed one, and the sun and the moon.
    pub fn alarm_choices(&self) -> Vec<Of> {
        let rules = self.alarm_rules();
        let mut shown = self.satellites_wanted();
        shown.push(self.tracked);
        shown.extend((0..SATELLITES.len()).filter(|i| SATELLITES[*i].is_body()));
        let mut all = vec![Of::Followed];
        for i in shown {
            let of = Of::Satellite(SATELLITES[i].number);
            // It never rises.
            if !all.contains(&of) && !crate::qo100::is_it(i) {
                all.push(of);
            }
        }
        all.retain(|of| rules.iter().all(|r| r.of != *of));
        all
    }

    /// When and how this pass rings, if it does.
    pub fn pass_alarm(&self, pass: &Pass) -> Option<Alarm> {
        let bell = Bells::read(self.text(BELLS)).of(pass);
        if bell == Some(false) {
            return None;
        }
        let number = pass.satellite().number;
        let rules = self.alarm_rules();
        let of = |of: Of| rules.iter().find(|r| r.of == of);
        let followed = pass.satellite == self.tracked;
        // Its own one counts before the one for whatever is followed.
        let rule = of(Of::Satellite(number)).or_else(|| of(Of::Followed).filter(|_| followed));
        let rule = rule.filter(|r| r.fits(pass) && !r.leads.is_empty());
        let rule = rule.or_else(|| of(Of::Single).filter(|_| bell == Some(true)));
        let mut leads = rule.map_or(Vec::new(), |r| r.leads.clone());
        if bell == Some(true) && leads.is_empty() {
            leads.push(10);
        }
        let reminds = self.will_record(pass) || followed && pass.highest >= self.lowest_pass();
        let reminder = self.option(REMIND).strip_suffix(" min");
        let reminder = reminder.and_then(|m| m.parse::<u32>().ok());
        leads.extend(reminder.filter(|_| reminds));
        leads.sort_by_key(|l: &u32| std::cmp::Reverse(*l));
        leads.dedup();
        (!leads.is_empty()).then(|| Alarm {
            leads,
            sound: rule.map_or(NO_SOUND, |r| r.sound),
        })
    }

    pub fn set_pass_alarm(&mut self, number: usize, on: bool) {
        let Some(pass) = self.sky.pass(number).copied() else {
            return;
        };
        let mut bells = Bells::read(self.text(BELLS));
        bells.set(&pass, on, now());
        self.texts.insert(BELLS, bells.write());
        self.unsaved = true;
    }

    pub fn toggle_pass_alarm(&mut self, number: usize) {
        if let Some(on) = self.sky.pass(number).map(|p| self.pass_alarm(p).is_some()) {
            self.set_pass_alarm(number, !on);
        }
    }

    /// The bell of the next pass of the followed satellite.
    pub fn toggle_next_alarm(&mut self) {
        let now = now();
        let next = |p: &&Pass| p.satellite == self.tracked && p.rise > now;
        let next = self.sky.passes(now).find(next).map(|p| p.number);
        let Some(number) = next else {
            return self.say("No pass of this satellite is known");
        };
        self.toggle_pass_alarm(number);
        let on = self.sky.pass(number).and_then(|p| self.pass_alarm(p));
        self.say(match on {
            Some(_) => "The next pass has an alarm",
            None => "The next pass has no alarm",
        });
    }

    /// The passes that will ring, with their alarms.
    pub fn coming_alarms(&self) -> Vec<(Pass, Alarm)> {
        let now = now();
        let coming = self.sky.passes(now).filter(|p| p.rise > now);
        coming
            .filter_map(|p| Some((*p, self.pass_alarm(p)?)))
            .collect()
    }

    /// The next one, for the settings.
    fn alarm_words(&self) -> String {
        match self.coming_alarms().first() {
            Some((pass, _)) => {
                let time = self.sat_minute(pass.rise);
                format!("Next: {} at {time}", pass.satellite().name)
            }
            None => "No pass has an alarm".into(),
        }
    }

    /// Whether the person or the app transmits, or is about to. Then the loudspeaker stays quiet.
    pub fn transmits_now(&self) -> bool {
        let status = &self.transceiver.status;
        self.is_testing() || self.is_over() || status.sending || status.keyed
    }

    /// Plays one of [`SOUNDS`], and returns how long it is in seconds.
    fn sound_alarm(&self, name: &str) -> f32 {
        let volume = self.percent(VOLUME);
        let notes = sound(name).map_or(&[][..], |s| s.1);
        if self.silent || self.transmits_now() || notes.is_empty() {
            return 0.0;
        }
        if let Some(audio) = &self.audio {
            audio.chime(notes, volume);
        }
        notes.iter().map(|n| n.1).sum()
    }

    /// An option such as "50 %" from 0 to 1.
    fn percent(&self, option: &str) -> f32 {
        let number = self.option(option).trim_end_matches(" %").parse::<f32>();
        number.unwrap_or(50.0) / 100.0
    }

    /// Lets one hear a sound.
    pub fn try_alarm(&mut self, name: &'static str) {
        if self.silent {
            return self.say("The app was started without sound (--mute)");
        }
        if let Some(problem) = &self.audio_error {
            return self.say(problem.clone());
        }
        self.sound_alarm(name);
    }

    /// Tells about every pass whose time has come. Runs once a second.
    pub fn ring_alarms(&mut self, now: f64) {
        let mut due = Vec::new();
        for pass in self.sky.passes(now).filter(|p| p.rise > now) {
            let left = pass.rise - now;
            if left > 3600.0 {
                continue;
            }
            let Some(alarm) = self.pass_alarm(pass) else {
                continue;
            };
            // Of several that are due at once, because the app was only just started, the last one counts.
            let reached = |lead: &&u32| left <= f64::from(**lead) * 60.0;
            let Some(lead) = alarm.leads.iter().rfind(reached) else {
                continue;
            };
            let rung = self.sat.alarms.rung.get(&pass.number);
            if rung.is_none_or(|r| lead < r) {
                due.push((*pass, *lead, alarm.sound));
            }
        }
        for (pass, lead, sound) in due {
            self.sat.alarms.rung.insert(pass.number, lead);
            let side = |time: f64| {
                let view = self.sky.view(pass.satellite, time);
                view.map_or("", |v| orbit::compass(v.azimuth))
            };
            let minutes = ((pass.rise - now) / 60.0).ceil();
            let title = format!("{} rises in {minutes:.0} min", pass.satellite().name);
            let mut text = format!(
                "From {} to {}, {:.0}° at the highest.",
                side(pass.rise),
                side(pass.set),
                pass.highest
            );
            if self.will_record(&pass) {
                text += " It will be recorded.";
            }
            self.say(format!("{title}. {text}"));
            let length = self.sound_alarm(sound);
            self.announce_alarm(&pass, now, length);
            let last = &mut self.sat.alarms.last;
            last.push_back(Rang {
                time: now,
                text: format!("{title}. {text}"),
                sound,
            });
            if last.len() > 20 {
                last.pop_front();
            }
            self.watch.news.push(SystemNotification {
                tag: format!("pass {}", pass.number).into(),
                title: t(title),
                body: t(text),
                actions: Vec::new(),
            });
        }
        let sky = &self.sky;
        self.sat.alarms.rung.retain(|n, _| sky.pass(*n).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(rise: f64, highest: f64) -> Pass {
        Pass {
            number: 1,
            satellite: 0,
            rise,
            set: rise + 600.0,
            top: rise + 300.0,
            highest,
            azimuths: [0.0; 3],
        }
    }

    #[test]
    fn an_alarm_survives_a_restart() {
        let mut rule = Rule::new(Of::Satellite(25544));
        assert_eq!(rule.write(), "25544 on 10 0 always Bell");
        rule.toggle_lead(2);
        rule.toggle_lead(60);
        rule.toggle_lead(10);
        rule.toggle_lead(7);
        (rule.lowest, rule.hours, rule.sound) = (20, Some((8, 22)), "Two tones");
        assert_eq!(rule.write(), "25544 on 60,2 20 8-22 Two tones");
        assert_eq!(Rule::read(&rule.write()), Some(rule.clone()));
        rule.leads.clear();
        (rule.on, rule.of) = (false, Of::Followed);
        assert_eq!(Rule::read(&rule.write()), Some(rule));
        for wrong in ["", "x on 1 0 always Bell", "1 on 1 0 always Drum", "1 on"] {
            assert_eq!(Rule::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn low_passes_and_hours_are_left_out() {
        // Midnight on the wall, wherever this runs.
        let day = 1_798_070_400.0;
        let midnight = day - units::ahead(day);
        let at = |hour: f64| pass(midnight + hour * 3600.0, 30.0);
        let mut rule = Rule::new(Of::Followed);
        assert!(rule.fits(&at(3.0)));
        rule.hours = Some((8, 22));
        assert!(rule.fits(&at(8.5)) && rule.fits(&at(21.5)));
        assert!(!rule.fits(&at(7.5)) && !rule.fits(&at(22.5)));
        rule.hours = Some((22, 6));
        assert!(rule.fits(&at(23.5)) && rule.fits(&at(5.5)));
        assert!(!rule.fits(&at(12.0)));
        rule.hours = None;
        rule.lowest = 45;
        assert!(!rule.fits(&at(12.0)));
        rule.on = false;
        rule.lowest = 0;
        assert!(!rule.fits(&at(12.0)));
    }

    #[test]
    fn a_bell_belongs_to_one_pass() {
        let mut bells = Bells::default();
        let first = pass(1_798_085_106.4, 30.0);
        bells.set(&first, true, first.rise - 600.0);
        assert_eq!(bells.write(), "25544@1798085106=on");
        let mut bells = Bells::read(&bells.write());
        assert_eq!(bells.of(&pass(first.rise + 20.0, 30.0)), Some(true));
        assert_eq!(bells.of(&pass(first.rise + 5600.0, 30.0)), None);
        bells.set(&first, false, first.rise - 600.0);
        assert_eq!((bells.0.len(), bells.of(&first)), (1, Some(false)));
        // What is long over is forgotten.
        let later = pass(first.rise + 200_000.0, 30.0);
        bells.set(&later, true, later.rise);
        assert_eq!(bells.0.len(), 1);
        assert!(Bells::read("x@1=on 2 3@nan=on").0.is_empty());
    }

    #[test]
    fn every_sound_is_short() {
        for (name, notes) in SOUNDS {
            let length: f32 = notes.iter().map(|n| n.1).sum();
            assert!(length < 3.0, "{name}");
            assert_eq!(notes.is_empty(), name == NO_SOUND);
        }
    }
}
