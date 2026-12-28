// SPDX-License-Identifier: MPL-2.0

//! The calendar: nets, contests and other appointments, with a reminder and with what the app does when their time comes.
//!
//! The appointments are kept in a file of iCalendar in the folder of the settings, see `calendar/ics.rs`. Planned
//! recordings and the passes of satellites that are recorded are shown with them, and stay where they are kept.
//!
//! Nothing here allows transmitting. A macro that transmits is held back like everywhere else as long as the person did not
//! allow it.

pub mod days;
mod ics;
mod repeat;
pub mod when;

use std::path::PathBuf;

use gpui::SystemNotification;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

pub use repeat::{Every, Rule, date as day_date, number as day_number};

use self::when::{read_date, read_time};
use crate::choice::At;
use crate::clock_check;
use crate::records::plural;
use crate::screen::mhz;
use crate::station::*;
use crate::{config, files};

pub const TITLE: &str = "Appointment name";
pub const DATE: &str = "Appointment date";
pub const TIME: &str = "Appointment start";
pub const MINUTES: &str = "Appointment minutes";
pub const NOTE: &str = "Appointment note";
pub const UNTIL: &str = "Appointment repeats until";
pub const FREQUENCY: &str = "Appointment MHz";
pub const RUN: &str = "Appointment macro";
/// The fields of the form, in the order of the Tab key.
pub const FIELDS: [&str; 8] = [TITLE, DATE, TIME, MINUTES, UNTIL, NOTE, FREQUENCY, RUN];

pub const ZONE: &str = "Appointment time zone";
pub const ZONES: &[&str] = &["UTC", "Local"];
pub const REPEAT: &str = "Appointment repeat";
pub const REPEATS: &[&str] = &[
    "Once",
    "Daily",
    "Weekly",
    "Chosen days",
    "Monthly",
    "Monthly, same weekday",
    "Yearly",
    "As it is",
];
pub const REMIND: &str = "Appointment reminder";
/// What can be chosen, in minutes before the start.
const REMINDERS: [(&str, Option<u32>); 10] = [
    ("None", None),
    ("At the start", Some(0)),
    ("5 min before", Some(5)),
    ("10 min before", Some(10)),
    ("15 min before", Some(15)),
    ("30 min before", Some(30)),
    ("1 h before", Some(60)),
    ("2 h before", Some(120)),
    ("1 day before", Some(1440)),
    ("As it was", None),
];
pub const TUNES: &str = "Appointment tunes";
pub const WITH: &[&str] = &["Nothing", "Receiver", "Transceiver", "Both"];
pub const MODE: &str = "Appointment mode";
pub const RECORD: &str = "Appointment recording";
pub const RECORDS: &[&str] = &["Nothing", "Sound", "Spectrum", "Sound and spectrum", "Stop"];
pub const OPENS: &str = "Appointment screen";
pub const VIEW: &str = "Calendar view";
pub const VIEWS: &[&str] = &["List", "Month"];

/// Whether the appointment in the form does something by itself.
pub const ACTS: &str = "Appointment acts by itself";
/// Whether a reminder can be heard.
pub const SOUND: &str = "Reminder sound";
pub const SWITCHES: [&str; 2] = [ACTS, SOUND];

pub const OPTIONS: [(&str, &str); 8] = [
    (ZONE, "UTC"),
    (REPEAT, "Once"),
    (REMIND, "10 min before"),
    (TUNES, "Nothing"),
    (MODE, "USB"),
    (RECORD, "Nothing"),
    (OPENS, "None"),
    (VIEW, "List"),
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Calendar tab",
        "Your appointments, such as nets and contests. The app reminds you, and can tune, record, run a macro or open a screen when the time \
         comes. It has to run for that. Planned recordings and the satellite passes that are recorded are shown too; they are changed on their own screens.",
    ),
    (
        ZONE,
        "UTC is the time that radio uses everywhere. A local time stays the same on your clock when summer time begins or ends.",
    ),
    (
        REPEAT,
        "How often it comes again. Monthly, same weekday means for example every first Saturday.",
    ),
    (
        REMIND,
        "When you are told about it, with a notification of the system and a short sound.",
    ),
    (
        SOUND,
        "Plays two short tones with a reminder, where the sound of the app goes.",
    ),
    (
        TUNES,
        "Tunes the receiver of the Listen screen, the connected transceiver or both when the time comes.",
    ),
    (
        RUN,
        "Runs one of your macros for the transceiver when the time comes. One that transmits only works while you allow transmitting.",
    ),
    (
        RECORD,
        "Starts to record when the time comes and stops after the minutes of the appointment. Stop ends what is being recorded.",
    ),
    (OPENS, "Opens this screen when the time comes."),
    (
        ACTS,
        "Without it you are only reminded. It is off for appointments from a file until you have looked at them.",
    ),
    (
        "Calendar files",
        "Reads and writes files of other calendars (.ics), for example with the dates of contests. What is there already is replaced and not doubled.",
    ),
];

/// More than this many seconds late an appointment is only told about, for example after the computer slept.
const LATE: f64 = 120.0;
/// Longest appointment that can be typed, in minutes.
const LONGEST: u32 = 60 * 24 * 31;
/// Largest file that is read.
const LARGEST: u64 = 8 << 20;
/// So far ahead the list goes, in days.
pub const AHEAD: f64 = 60.0;
const DAY: f64 = 86_400.0;

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    FIELDS.into_iter().map(|f| (f, String::new()))
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        ZONE => ZONES.to_vec(),
        REPEAT => REPEATS.to_vec(),
        REMIND => REMINDERS.map(|r| r.0).to_vec(),
        TUNES => WITH.to_vec(),
        MODE => Mode::ALL.map(|m| m.label()).to_vec(),
        RECORD => RECORDS.to_vec(),
        OPENS => ["None"]
            .into_iter()
            .chain(Screen::ALL.map(Screen::label))
            .collect(),
        VIEW => VIEWS.to_vec(),
        _ => return None,
    })
}

/// Whether this belongs to the form and is not kept in the settings.
pub fn is_passing(name: &str) -> bool {
    FIELDS.contains(&name) || name == ACTS || OPTIONS.iter().any(|o| o.0 == name && name != VIEW)
}

/// The field after this one of the form, or the one before.
pub fn beside(field: &str, back: bool) -> Option<Option<&'static str>> {
    let place = FIELDS.iter().position(|f| *f == field)?;
    Some(crate::reader::beside(&FIELDS, place, back))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Zone {
    Utc,
    /// Where the person is.
    Here,
    /// A name of the IANA, from a file.
    Named(String),
}

/// What happens when the time comes.
#[derive(Clone, Debug, PartialEq)]
pub struct Deeds {
    /// On the air, in Hz.
    pub tune: Option<(f64, Mode)>,
    /// One of [`WITH`].
    pub with: &'static str,
    /// The name of a macro.
    pub run: String,
    /// One of [`RECORDS`].
    pub record: &'static str,
    pub screen: Option<Screen>,
}

impl Default for Deeds {
    fn default() -> Self {
        Self {
            tune: None,
            with: WITH[0],
            run: String::new(),
            record: RECORDS[0],
            screen: None,
        }
    }
}

impl Deeds {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// In a few words.
    pub fn words(&self) -> String {
        let mut words = Vec::new();
        if let Some((hz, mode)) = self.tune {
            words.push(format!("{} MHz {}", mhz(hz), mode.label()));
        }
        if !self.run.is_empty() {
            words.push(format!("Macro {}", crate::words::raw(&self.run)));
        }
        match self.record {
            "Nothing" => {}
            "Stop" => words.push("Stops recording".into()),
            _ => words.push("Records".into()),
        }
        if let Some(screen) = self.screen {
            words.push(format!("Opens {}", screen.label()));
        }
        words.join(" \u{b7} ")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Appointment {
    pub uid: String,
    pub title: String,
    pub note: String,
    pub zone: Zone,
    /// On the clock of its zone.
    pub start: DateTime,
    pub minutes: u32,
    /// It has a date only.
    pub whole_day: bool,
    pub repeat: Option<Rule>,
    /// Days on which it does not come, counted from 1970.
    pub except: Vec<i64>,
    /// Minutes before the start.
    pub remind: Option<u32>,
    pub deeds: Deeds,
    /// What it does waits until the person agrees, because it came from a file.
    pub rests: bool,
}

impl Appointment {
    pub fn new(title: String) -> Self {
        Self {
            uid: String::new(),
            title,
            note: String::new(),
            zone: Zone::Utc,
            start: DateTime::constant(2000, 1, 1, 0, 0, 0, 0),
            minutes: 0,
            whole_day: false,
            repeat: None,
            except: Vec::new(),
            remind: None,
            deeds: Deeds::default(),
            rests: false,
        }
    }

    fn zone(&self) -> TimeZone {
        match &self.zone {
            Zone::Utc => TimeZone::UTC,
            Zone::Here => when::zone(),
            Zone::Named(name) => TimeZone::get(name).unwrap_or_else(|_| when::zone()),
        }
    }

    /// Every start in this time, in seconds since 1970.
    pub fn starts(&self, from: f64, to: f64) -> Vec<f64> {
        let zone = self.zone();
        let first = day_number(self.start.date());
        let on = |day: i64| when::moment(day_date(day).to_datetime(self.start.time()), &zone);
        let inside = |time: &f64| (from..to).contains(time);
        let Some(rule) = &self.repeat else {
            return Some(on(first)).filter(inside).into_iter().collect();
        };
        // A day around it, because the days of a zone begin at another time.
        let days = |time: f64| (time / DAY).floor() as i64;
        let (low, high) = ((days(from) - 1).max(first), days(to) + 1);
        (low..=high)
            .filter(|day| rule.holds(first, *day) && !self.except.contains(day))
            .map(on)
            .filter(inside)
            .collect()
    }

    /// The one that is on or comes next.
    pub fn next(&self, now: f64) -> Option<f64> {
        let length = f64::from(self.minutes) * 60.0;
        // The first one may be far away. After that most come again soon, and only a few after years.
        let from = (now - length).max(when::moment(self.start, &self.zone()));
        [40.0, 400.0, 366.0 * 9.0].into_iter().find_map(|ahead| {
            let all = self.starts(from, from + ahead * DAY);
            all.into_iter().find(|start| start + length >= now)
        })
    }

    /// How often it comes, in words.
    pub fn repeats(&self) -> &'static str {
        let Some(rule) = &self.repeat else {
            return "Once";
        };
        let plain = rule.step == 1 && rule.months.is_empty() && rule.dates.is_empty();
        let first = days::weekday(day_number(self.start.date()));
        let nth = |which: i8| which == (self.start.day() - 1) / 7 + 1;
        match (rule.every, &rule.days[..]) {
            _ if !plain => "As it is",
            (Every::Day, []) => "Daily",
            (Every::Week, []) => "Weekly",
            (Every::Week, [(0, day)]) if *day == first => "Weekly",
            (Every::Week, _) => "Chosen days",
            (Every::Month, []) => "Monthly",
            (Every::Month, [(which, day)]) if *day == first && nth(*which) => REPEATS[5],
            (Every::Year, []) => "Yearly",
            _ => "As it is",
        }
    }
}

/// A line of the calendar.
#[derive(Clone, Debug, PartialEq)]
pub struct Happening {
    pub start: f64,
    pub end: f64,
    pub title: String,
    pub about: String,
    pub what: What,
    pub whole_day: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Its UID.
    Appointment(String),
    Recording,
    /// Position of the satellite.
    Pass(usize),
}

/// A recording that ends with its appointment.
struct Records {
    end: f64,
    device: usize,
    /// Which of [`RECORDINGS`].
    made: Vec<usize>,
}

#[derive(Default)]
pub struct Calendar {
    all: Vec<Appointment>,
    /// Whether the file was read. One that cannot be read is not written over.
    begun: bool,
    broken: bool,
    /// When it was looked last what is due.
    pub last: f64,
    /// The appointment in the form, empty for a new one.
    pub form: Option<String>,
    /// Days of the week in the form. Bit 0 is Monday.
    pub weekdays: u8,
    /// The month that is shown, as months since the year 0, and the day.
    pub month: Option<i32>,
    pub day: Option<i64>,
    records: Option<Records>,
}

fn file() -> Option<PathBuf> {
    Some(config::folder()?.join("calendar.ics"))
}

fn new_uid() -> String {
    let random: Option<[u8; 12]> = ring::rand::generate(&ring::rand::SystemRandom::new())
        .ok()
        .map(|r| r.expose());
    let letters = random.map(|r| r.map(|b| format!("{b:02x}")).concat());
    let letters = letters.unwrap_or_else(|| format!("{:.0}", now() * 1e6));
    format!("{letters}@perfect-sdr")
}

/// `2026-12-24 19:30`, in the zone the person sees everything in.
pub fn when(time: f64, zone: &TimeZone) -> String {
    let at = when::there(time, zone);
    format!("{} {}", at.date(), when::hours(at))
}

impl Station {
    pub fn appointments(&self) -> &[Appointment] {
        &self.calendar.all
    }

    pub fn appointment(&self, uid: &str) -> Option<&Appointment> {
        self.calendar.all.iter().find(|a| a.uid == uid)
    }

    fn open_calendar(&mut self) {
        if std::mem::replace(&mut self.calendar.begun, true) {
            return;
        }
        self.calendar.last = now();
        let Some(path) = file() else { return };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                self.calendar.broken = true;
                return self.complain("calendar", format!("Cannot read the calendar: {e}"));
            }
        };
        match ics::read(&text) {
            Ok(read) => self.calendar.all = read.all,
            Err(e) => {
                self.calendar.broken = true;
                self.complain("calendar", format!("Cannot read the calendar: {e}"));
            }
        }
    }

    fn keep_calendar(&mut self) -> Result<(), String> {
        let path = file().ok_or("There is no home folder")?;
        if self.calendar.broken {
            return Err(format!(
                "{} cannot be read, so it is left as it is",
                path.display()
            ));
        }
        let text = ics::write(&self.calendar.all, now());
        perfect_sdr_logbook::write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))
    }

    /// Adds an appointment, or puts it in the place of the one with the same UID.
    pub fn put_appointment(&mut self, mut new: Appointment) -> Result<String, String> {
        self.open_calendar();
        if new.title.trim().is_empty() {
            return Err("Give the appointment a name".into());
        }
        if new.uid.is_empty() {
            new.uid = new_uid();
        }
        let next = new.next(now()).ok_or("This time is over")?;
        let words = format!("{} at {} UTC", new.title, when(next, &TimeZone::UTC));
        let before = self.calendar.all.clone();
        match self.calendar.all.iter_mut().find(|a| a.uid == new.uid) {
            Some(there) => *there = new,
            None => self.calendar.all.push(new),
        }
        if let Err(e) = self.keep_calendar() {
            self.calendar.all = before;
            return Err(e);
        }
        Ok(words)
    }

    pub fn delete_appointment(&mut self, uid: &str) -> Result<String, String> {
        self.open_calendar();
        let title = self.appointment(uid).map(|a| a.title.clone());
        let title = title.ok_or("There is no such appointment")?;
        let before = self.calendar.all.clone();
        self.calendar.all.retain(|a| a.uid != uid);
        if let Err(e) = self.keep_calendar() {
            self.calendar.all = before;
            return Err(e);
        }
        if self.calendar.form.as_deref() == Some(uid) {
            self.calendar.form = None;
        }
        Ok(format!("{title} is deleted"))
    }

    /// Everything between two times: appointments, planned recordings and passes that are recorded.
    pub fn happenings(&self, from: f64, to: f64) -> Vec<Happening> {
        let mut all = Vec::new();
        for one in &self.calendar.all {
            let length = f64::from(one.minutes) * 60.0;
            for start in one.starts(from - length, to) {
                if start < from && start + length <= from {
                    continue;
                }
                let mut about = vec![];
                let deeds = one.deeds.words();
                if !deeds.is_empty() {
                    about.push(match one.rests {
                        true => format!("Only a reminder: {deeds}"),
                        false => deeds,
                    });
                }
                if !one.note.is_empty() {
                    about.push(crate::words::raw(one.note.replace('\n', " ")).to_string());
                }
                all.push(Happening {
                    start,
                    end: start + length,
                    title: one.title.clone(),
                    about: about.join(" \u{b7} "),
                    what: What::Appointment(one.uid.clone()),
                    whole_day: one.whole_day,
                });
            }
        }
        for plan in self.plans() {
            let every = match plan.repeat {
                "Daily" => Some(DAY),
                "Weekly" => Some(7.0 * DAY),
                _ => None,
            };
            let length = f64::from(plan.minutes) * 60.0;
            let mut start = plan.start;
            while start < to {
                if start + length > from {
                    all.push(Happening {
                        start,
                        end: start + length,
                        title: plan.what(),
                        about: "Planned recording".into(),
                        what: What::Recording,
                        whole_day: false,
                    });
                }
                let Some(every) = every else { break };
                start += every;
            }
        }
        for pass in self.sky.passes(now()).filter(|p| self.will_record(p)) {
            if pass.set > from && pass.rise < to {
                all.push(Happening {
                    start: pass.rise,
                    end: pass.set,
                    title: pass.satellite().name.into(),
                    about: "This pass is recorded".into(),
                    what: What::Pass(pass.satellite),
                    whole_day: false,
                });
            }
        }
        all.sort_by(|a, b| a.start.total_cmp(&b.start));
        all
    }

    /// Whether something of the user is on its way to the antenna, or to the speaker for a test.
    pub fn is_transmitting(&self) -> bool {
        self.is_over() || self.is_testing() || self.is_outgoing() || self.is_ft8_sending()
    }

    /// Looks once a second what is due.
    pub fn follow_calendar(&mut self) {
        self.open_calendar();
        let (last, now) = (self.calendar.last, now());
        // A clock that was put back begins again from there.
        if now < last {
            self.calendar.last = now;
        }
        if now - last < 1.0 {
            return;
        }
        self.calendar.last = now;
        if let Some(records) = self.calendar.records.take_if(|r| r.end <= now) {
            for index in records.made {
                if self.recording[index] == Some(records.device) {
                    self.stop_recording(index);
                }
            }
        }
        let (mut due, mut soon) = (Vec::new(), Vec::new());
        for one in &self.calendar.all {
            // Both ends a bit later, so that a full second belongs to one look only.
            let (from, to) = (last + 0.001, now + 0.001);
            due.extend(one.starts(from, to).into_iter().map(|t| (t, one.clone())));
            if let Some(before) = one.remind.filter(|m| *m > 0) {
                let before = f64::from(before) * 60.0;
                let starts = one.starts(from + before, to + before);
                soon.extend(starts.into_iter().map(|t| (t, one.clone())));
            }
        }
        for (start, one) in soon {
            self.remind(&one, start);
        }
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (start, one) in due {
            if now - start > LATE {
                let words = format!(
                    "Missed: {} at {} UTC",
                    one.title,
                    when(start, &TimeZone::UTC)
                );
                log::warn!(target: "calendar", "{words}");
                self.say(words);
                continue;
            }
            if one.remind.is_some() {
                self.remind(&one, start);
            }
            if !one.rests && !one.deeds.is_empty() {
                self.do_deeds(&one, start);
            }
        }
    }

    fn remind(&mut self, one: &Appointment, start: f64) {
        let left = ((start - now()) / 60.0).round();
        let mut words = match one.whole_day {
            true => when::there(start, &one.zone()).date().to_string(),
            false => format!("{} UTC", &clock_at(start)[..5]),
        };
        if left >= 1.0 {
            words += &match left {
                left if left >= 120.0 => format!(", in {:.0} h", left / 60.0),
                left => format!(", in {left:.0} min"),
            };
        }
        self.say(format!("{}: {words}", one.title));
        self.watch.news.push(SystemNotification {
            tag: format!("appointment {}", one.uid).into(),
            title: one.title.clone().into(),
            body: crate::words::t(words),
            actions: Vec::new(),
        });
        if self.is_on(SOUND)
            && !self.is_transmitting()
            && let Some(audio) = &self.audio
        {
            audio.test();
        }
    }

    fn do_deeds(&mut self, one: &Appointment, start: f64) {
        let mut problems: Vec<String> = Vec::new();
        let deeds = &one.deeds;
        // What is being sent goes on where it is.
        let sends = self.is_transmitting();
        if sends && (deeds.tune.is_some() || !deeds.run.is_empty() || deeds.screen.is_some()) {
            problems.push("nothing is changed while something is sent".into());
        }
        if let Some((hz, mode)) = deeds.tune.filter(|_| !sends) {
            if matches!(deeds.with, "Receiver" | "Both") {
                let done = self.at(At::On(Screen::Receive), |s| {
                    s.tune_for_appointment(hz, mode)
                });
                problems.extend(done.err());
            }
            if matches!(deeds.with, "Transceiver" | "Both") {
                problems.extend(self.set_transceiver(Some(hz), Some(mode)).err());
            }
        }
        if !deeds.run.is_empty() && !sends {
            problems.extend(self.run_macro(&deeds.run).err());
        }
        let wanted: &[usize] = match deeds.record {
            "Sound" => &[0],
            "Spectrum" => &[1],
            "Sound and spectrum" => &[0, 1],
            _ => &[],
        };
        if deeds.record == "Stop" {
            for index in 0..RECORDINGS.len() {
                self.stop_recording(index);
            }
        } else if !wanted.is_empty() {
            let end = start + f64::from(one.minutes) * 60.0;
            let done = self.at(At::On(Screen::Receive), |s| {
                s.record_appointment(wanted, end)
            });
            problems.extend(done.err());
        }
        if let Some(screen) = deeds.screen.filter(|_| !sends) {
            self.show(screen);
        }
        match problems.is_empty() {
            true => self.say(format!("{}: {}", one.title, deeds.words())),
            false => {
                let words = format!("{}: {}", one.title, problems.join(", "));
                self.complain("calendar", words);
            }
        }
    }

    fn tune_for_appointment(&mut self, hz: f64, mode: Mode) -> Result<(), String> {
        let before = self.receiver().ok_or("there is no receiver")?.frequency;
        let goal = self.at_radio(hz);
        if before != goal && (self.is_on("Frequency lock") || self.is_on("Center lock")) {
            return Err("the frequency is locked".into());
        }
        if !self.reaches(goal) {
            return Err("the radio cannot tune to it".into());
        }
        self.jump_with(hz, mode);
        Ok(())
    }

    fn record_appointment(&mut self, wanted: &[usize], end: f64) -> Result<(), String> {
        if wanted.iter().any(|i| self.recording[*i].is_some()) {
            return Err("something else is being recorded".into());
        }
        let radio = self.current().ok_or("no radio is connected")?;
        if radio.is_sample() || radio.is_recording() {
            return Err("the Receive screen has no real radio".into());
        }
        if !radio.running {
            return Err("the radio is stopped".into());
        }
        let device = radio.device;
        for index in wanted {
            self.start_recording(*index);
        }
        // Without a length it goes on until somebody stops it.
        if end > now() {
            self.calendar.records = Some(Records {
                end,
                device,
                made: wanted.to_vec(),
            });
        }
        Ok(())
    }

    // The form.

    /// Opens the form for a new appointment at the next full hour, or on the chosen day.
    pub fn new_appointment(&mut self) {
        let hour = (now() / 3600.0).floor() * 3600.0 + 3600.0;
        let mut one = Appointment::new(String::new());
        one.start = when::there(hour, &TimeZone::UTC);
        if self.option(VIEW) == "Month"
            && let Some(day) = self.calendar.day
        {
            one.start = day_date(day).to_datetime(one.start.time());
        }
        one.remind = Some(10);
        one.minutes = 60;
        if let Some((hz, mode)) = self.seen_at(At::On(Screen::Receive), |s| {
            s.receiver().map(|r| (s.on_air(r), r.mode))
        }) {
            one.deeds.tune = Some((hz, mode));
        }
        self.show_appointment(&one, true);
        self.edit(TITLE);
    }

    pub fn edit_appointment(&mut self, uid: &str) {
        if let Some(one) = self.appointment(uid).cloned() {
            self.show_appointment(&one, false);
        }
    }

    fn show_appointment(&mut self, one: &Appointment, new: bool) {
        self.show(Screen::Calendar);
        self.calendar.form = Some(one.uid.clone());
        let until = one.repeat.as_ref().and_then(|r| r.until);
        let mut set = |name: &'static str, text: String| self.texts.insert(name, text);
        set(TITLE, one.title.clone());
        // A name from a file stays what it is only as long as the zone is not chosen again.
        let local = one.zone != Zone::Utc;
        let start = match &one.zone {
            Zone::Named(_) => when::there(when::moment(one.start, &one.zone()), &when::zone()),
            _ => one.start,
        };
        set(DATE, start.date().to_string());
        set(TIME, when::hours(start));
        set(MINUTES, one.minutes.to_string());
        set(NOTE, one.note.replace('\n', " "));
        set(
            UNTIL,
            until.map_or(String::new(), |d| day_date(d).to_string()),
        );
        let tune = one.deeds.tune;
        set(
            FREQUENCY,
            tune.map_or(String::new(), |t| format!("{}", t.0 / 1e6)),
        );
        set(RUN, one.deeds.run.clone());
        self.options
            .insert(ZONE, if local { "Local" } else { "UTC" });
        self.options.insert(REPEAT, one.repeats());
        let remind = REMINDERS.iter().find(|r| r.1 == one.remind);
        self.options
            .insert(REMIND, remind.map_or("As it was", |r| r.0));
        self.options.insert(TUNES, one.deeds.with);
        let mode = tune.map_or(Mode::Usb, |t| t.1);
        self.options.insert(MODE, mode.label());
        self.options.insert(RECORD, one.deeds.record);
        self.options
            .insert(OPENS, one.deeds.screen.map_or("None", Screen::label));
        self.calendar.weekdays = match &one.repeat {
            Some(rule) if rule.every == Every::Week && !rule.days.is_empty() => {
                rule.days.iter().fold(0, |all, d| all | 1 << d.1)
            }
            _ => 1 << days::weekday(day_number(start.date())),
        };
        match one.rests && !new {
            true => self.on.remove(ACTS),
            false => self.on.insert(ACTS),
        };
    }

    pub fn close_appointment(&mut self) {
        self.calendar.form = None;
        self.editing = None;
    }

    /// What the form says.
    fn typed_appointment(&self) -> Result<Appointment, String> {
        let uid = self.calendar.form.clone().ok_or("No appointment is open")?;
        let before = self.appointment(&uid).cloned();
        let day = read_date(self.text(DATE))?;
        let minutes = match self.text(MINUTES).trim() {
            "" => 0,
            text => text
                .parse()
                .ok()
                .filter(|m| *m <= LONGEST)
                .ok_or("The length is no number of minutes")?,
        };
        let mut new = before
            .clone()
            .unwrap_or_else(|| Appointment::new(String::new()));
        new.uid = uid;
        new.title = self.text(TITLE).trim().into();
        new.note = self.text(NOTE).trim().into();
        // Breaks between lines are not seen in the field, and stay if nothing else was changed.
        if let Some(before) = &before
            && before.note.replace('\n', " ").trim() == new.note
        {
            new.note = before.note.clone();
        }
        new.start = day.to_datetime(read_time(self.text(TIME))?);
        new.zone = match self.option(ZONE) {
            "UTC" => Zone::Utc,
            _ => Zone::Here,
        };
        new.minutes = minutes;
        new.whole_day &= new.start.time() == Time::midnight() && minutes % 1440 == 0;
        new.repeat = self.typed_rule(&mut new.start, before.as_ref())?;
        new.remind = match self.option(REMIND) {
            "As it was" => before.as_ref().and_then(|b| b.remind),
            name => REMINDERS.iter().find(|r| r.0 == name).and_then(|r| r.1),
        };
        let with = self.option(TUNES);
        let tune = match with {
            "Nothing" => None,
            _ => {
                let text = self.text(FREQUENCY).trim().replace(',', ".");
                let hz = text.parse::<f64>().ok().map(|mhz| (mhz * 1e6).round());
                let hz = hz.filter(|hz| (1e3..=1e11).contains(hz));
                let mode = Mode::ALL
                    .into_iter()
                    .find(|m| m.label() == self.option(MODE));
                Some((
                    hz.ok_or("The frequency is no number in MHz")?,
                    mode.unwrap_or(Mode::Usb),
                ))
            }
        };
        let screen = Screen::ALL
            .into_iter()
            .find(|s| s.label() == self.option(OPENS));
        new.deeds = Deeds {
            tune,
            with,
            run: self.text(RUN).trim().into(),
            record: self.option(RECORD),
            screen,
        };
        new.rests = !self.is_on(ACTS) && !new.deeds.is_empty();
        Ok(new)
    }

    fn typed_rule(
        &self,
        start: &mut DateTime,
        before: Option<&Appointment>,
    ) -> Result<Option<Rule>, String> {
        let weekday = days::weekday(day_number(start.date()));
        let mut rule = match self.option(REPEAT) {
            "Daily" => Rule::new(Every::Day),
            "Weekly" => Rule::new(Every::Week),
            "Chosen days" => {
                let mut rule = Rule::new(Every::Week);
                let chosen = |d: &u32| self.calendar.weekdays >> d & 1 == 1;
                rule.days = (0..7).filter(chosen).map(|d| (0, d)).collect();
                if rule.days.is_empty() {
                    return Err("Choose at least one day of the week".into());
                }
                // It begins on the first of these days.
                let first = day_number(start.date());
                let first = (first..first + 7).find(|d| chosen(&days::weekday(*d)));
                *start = day_date(first.unwrap_or_default()).to_datetime(start.time());
                rule
            }
            "Monthly" => Rule::new(Every::Month),
            "Monthly, same weekday" => {
                let mut rule = Rule::new(Every::Month);
                rule.days = vec![((start.day() - 1) / 7 + 1, weekday)];
                rule
            }
            "Yearly" => Rule::new(Every::Year),
            "As it is" => match before.and_then(|b| b.repeat.clone()) {
                Some(rule) => rule,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        rule.until = match self.text(UNTIL).trim() {
            "" => None,
            text => Some(day_number(read_date(text)?)),
        };
        if rule
            .until
            .is_some_and(|until| until < day_number(start.date()))
        {
            return Err("It ends before it begins".into());
        }
        Ok(Some(rule))
    }

    pub fn save_appointment(&mut self) {
        let result = self.keep_typed_appointment();
        self.tell(result);
    }

    pub fn keep_typed_appointment(&mut self) -> Result<String, String> {
        let new = self.typed_appointment()?;
        let words = self.put_appointment(new)?;
        self.close_appointment();
        Ok(words)
    }

    // Files.

    /// Adds what is in a file of another calendar. What it wants to do waits until the person agrees.
    pub fn import_calendar(&mut self, text: &str) -> Result<String, String> {
        self.open_calendar();
        let read = ics::read(text)?;
        let before = self.calendar.all.clone();
        let (mut new, mut changed) = (0, 0);
        for mut one in read.all {
            one.rests = !one.deeds.is_empty();
            if one.uid.is_empty() {
                // Without a name of its own the same one is known by what it says.
                one.uid = format!("{}/{}", one.title, one.start);
            }
            match self.calendar.all.iter_mut().find(|a| a.uid == one.uid) {
                Some(there) => {
                    *there = one;
                    changed += 1;
                }
                None => {
                    self.calendar.all.push(one);
                    new += 1;
                }
            }
        }
        if let Err(e) = self.keep_calendar() {
            self.calendar.all = before;
            return Err(e);
        }
        let mut words = format!("{} added, {changed} changed", plural(new, "appointment"));
        for problem in &read.problems {
            log::warn!(target: "calendar", "Import: {problem}");
        }
        if let Some(first) = read.problems.first() {
            words += &format!(". {}: {first}", plural(read.problems.len(), "problem"));
        }
        Ok(words)
    }

    pub fn import_calendar_file(&mut self, path: &std::path::Path) -> Result<String, String> {
        let wrong = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        if path.metadata().map_err(wrong)?.len() > LARGEST {
            return Err("This file is too large for a calendar".into());
        }
        let bytes = std::fs::read(path).map_err(wrong)?;
        self.import_calendar(&crate::picked::decode(&bytes))
    }

    pub fn calendar_file(&mut self) -> String {
        self.open_calendar();
        ics::write(&self.calendar.all, now())
    }

    /// Writes all appointments into the folder for documents.
    pub fn export_calendar(&mut self) {
        let result = self.exported_calendar();
        self.tell(result.map(|path| format!("Saved: {}", path.display())));
    }

    pub fn exported_calendar(&mut self) -> Result<PathBuf, String> {
        let text = self.calendar_file();
        let name = format!("Calendar {}.ics", date());
        let path = files::folder(files::Folder::Documents)?.join(name);
        perfect_sdr_logbook::write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    // The month.

    /// Year and month that are shown.
    pub fn shown_month(&self) -> (i16, i8) {
        let today = when::there(now(), &self.calendar_zone());
        let usual = i32::from(today.year()) * 12 + i32::from(today.month()) - 1;
        let month = self.calendar.month.unwrap_or(usual);
        let small = |n: i32| i8::try_from(n).unwrap_or(1);
        (
            i16::try_from(month.div_euclid(12)).unwrap_or(2000),
            small(month.rem_euclid(12) + 1),
        )
    }

    pub fn turn_month(&mut self, by: i32) {
        let (year, month) = self.shown_month();
        let all = i32::from(year) * 12 + i32::from(month) - 1 + by;
        self.calendar.month = Some(all.clamp(1970 * 12, 9000 * 12));
        self.calendar.day = None;
    }

    pub fn show_today(&mut self) {
        let today = when::there(now(), &self.calendar_zone());
        (self.calendar.month, self.calendar.day) = (None, Some(day_number(today.date())));
    }

    /// In which zone the lists are: the one of the clock in the menu, UTC unless only the local time is wanted.
    pub fn calendar_zone(&self) -> TimeZone {
        match self.option(clock_check::SHOWN) {
            clock_check::LOCAL => when::zone(),
            _ => TimeZone::UTC,
        }
    }

    pub fn calendar_zone_name(&self) -> String {
        match self.option(clock_check::SHOWN) {
            clock_check::LOCAL => when::zone_name(now(), &when::zone()),
            _ => "UTC".into(),
        }
    }

    /// What happens on a day of that zone.
    pub fn on_day(&self, day: i64) -> Vec<Happening> {
        let zone = self.calendar_zone();
        let start = |day: i64| when::moment(day_date(day).to_datetime(Time::midnight()), &zone);
        self.happenings(start(day), start(day + 1))
    }

    /// The names of the macros, to choose from.
    pub fn calendar_macros(&self) -> Vec<String> {
        self.macros().into_iter().map(|m| m.name).collect()
    }
}

/// What Ctrl+K finds of the calendar and the lock: name, group, help and what it does.
pub fn functions()
-> impl Iterator<Item = (&'static str, &'static str, &'static str, fn(&mut Station))> {
    let all: [(&str, &str, &str, fn(&mut Station)); 6] = [
        (
            "New appointment",
            "Calendar",
            "Calendar tab",
            Station::new_appointment,
        ),
        ("Show the month", "Calendar", "Calendar tab", |s| {
            s.show(Screen::Calendar);
            s.set_option(VIEW, "Month");
            s.show_today();
        }),
        (
            "Import a calendar file",
            "Calendar",
            "Calendar files",
            |s| s.file_wish = Some(crate::records::FileWish::Calendar),
        ),
        (
            "Export the calendar",
            "Calendar",
            "Calendar files",
            Station::export_calendar,
        ),
        (
            "Lock the program",
            "Lock",
            "Lock the program",
            Station::lock_program,
        ),
        (
            "Choose a password for the lock",
            "Lock",
            "Lock the program",
            |s| s.open_settings(crate::lock::PAGE),
        ),
    ];
    all.into_iter()
}

/// The first day of a month, and how many it has.
pub fn month(year: i16, month: i8) -> (i64, i64) {
    let first = Date::new(year, month, 1).unwrap_or(Date::constant(2000, 1, 1));
    (day_number(first), first.days_in_month().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> f64 {
        when::moment(text.parse().unwrap(), &TimeZone::UTC)
    }

    fn one(start: &str, zone: Zone, repeat: Option<Every>) -> Appointment {
        Appointment {
            start: start.parse().unwrap(),
            zone,
            repeat: repeat.map(Rule::new),
            minutes: 60,
            ..Appointment::new("Net".into())
        }
    }

    #[test]
    fn keeps_the_local_time_when_summer_begins() {
        let zone = Zone::Named("Europe/Berlin".into());
        let net = one("2026-03-27T20:00", zone, Some(Every::Day));
        let all = net.starts(at("2026-03-27T00:00"), at("2026-03-31T00:00"));
        let all: Vec<String> = all.iter().map(|t| when(*t, &TimeZone::UTC)).collect();
        assert_eq!(
            all,
            [
                "2026-03-27 19:00",
                "2026-03-28 19:00",
                "2026-03-29 18:00",
                "2026-03-30 18:00"
            ]
        );
        // One shortly after midnight belongs to the day before in UTC.
        let zone = Zone::Named("Europe/Istanbul".into());
        let early = one("2026-12-24T01:00", zone, Some(Every::Week));
        let all = early.starts(at("2026-12-23T22:00"), at("2026-12-30T22:00:01"));
        assert_eq!(all, [at("2026-12-23T22:00"), at("2026-12-30T22:00")]);
    }

    #[test]
    fn finds_the_next_one() {
        let once = one("2026-12-24T20:00", Zone::Utc, None);
        assert_eq!(
            once.next(at("2026-12-24T20:59")),
            Some(at("2026-12-24T20:00"))
        );
        assert_eq!(once.next(at("2026-12-24T21:01")), None);
        let year = one("2026-12-24T20:00", Zone::Utc, Some(Every::Year));
        assert_eq!(
            year.next(at("2027-01-01T00:00")),
            Some(at("2027-12-24T20:00"))
        );
        let leap = one("2028-02-29T20:00", Zone::Utc, Some(Every::Year));
        assert_eq!(
            leap.next(at("2028-03-01T00:00")),
            Some(at("2032-02-29T20:00"))
        );
    }

    #[test]
    fn knows_how_the_form_calls_it() {
        // The fourth Thursday.
        let mut net = one("2026-12-24T20:00", Zone::Utc, Some(Every::Month));
        assert_eq!(net.repeats(), "Monthly");
        net.repeat.as_mut().unwrap().days = vec![(4, 3)];
        assert_eq!(net.repeats(), "Monthly, same weekday");
        net.repeat.as_mut().unwrap().days = vec![(-1, 3)];
        assert_eq!(net.repeats(), "As it is");
        net.repeat = None;
        assert_eq!(net.repeats(), "Once");
    }
}
