// SPDX-License-Identifier: MPL-2.0

//! The FT8 screen: everybody who is heard in FT8 or FT4 at once, as a list and on a waterfall of the channel.
//!
//! The engine reads the messages at the frequency of this screen's receiver, also while another screen is open and
//! without sound. Reading is off at every start. Calls and answers are in [`send`].

pub mod needed;
pub mod reports;
mod sample;
pub mod send;
pub mod talk;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use gpui::{Bounds, Context, Pixels, Point, Stateful, canvas, div};
use perfect_sdr_engine::ft8::{self, Message, Protocol, Say, TONES};
use perfect_sdr_engine::{SLOT_ROW, Slot, SlotChannel};
use perfect_sdr_logbook::{band_of, new_id};
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::choice::At;
use crate::logbook::distance;
use crate::scope::{Note, Scope};
use crate::station::*;
use crate::theme::hue;
use crate::words::prelude::*;
use needed::Worth;
use reports::{Reports, Spot};

/// The switches. The first is off at every start.
pub const READ: &str = "Read FT8";
pub const REPORT: &str = "Report to PSK Reporter";
/// The options.
pub const PROTOCOL: &str = "FT8 or FT4";
pub const SHOWN: &str = "FT8 messages";
pub const SHOWN_CHOICES: &[&str] = &["All", "CQ", "For me", needed::ONLY];
pub const PROTOCOLS: &[&str] = &["FT8", "FT4", send::wspr::NAME];

pub const HELP: &[(&str, &str)] = &[
    (
        "FT8 tab",
        "Reads the short messages of FT8 and FT4, the most used modes on shortwave. They get through where voices are lost in the noise.",
    ),
    (
        READ,
        "Reads everybody in a channel of 4 kHz at once, without sound and also while another screen is open. All stations send at the same moments, so the clock of this device must be right to about a second. It is off at every start.",
    ),
    (
        "FT8 bands",
        "The frequencies on which most stations send. One click tunes the receiver of this screen, in USB, and begins to read.",
    ),
    (
        PROTOCOL,
        "FT8 sends for 13 seconds and reaches further. FT4 needs half of the time, but a signal that is about 3 dB stronger. Each has its own frequencies.",
    ),
    (
        SHOWN,
        "All messages, only calls to everybody, only those for your callsign, or only stations that you need. The list shows the time in UTC, the strength in dB compared with the noise, the tone in Hz and the message. \"In log\" is somebody you worked on this band in this mode, \"before\" on another one.",
    ),
    (
        REPORT,
        "Tells the site pskreporter.info who you hear, every five minutes. On its map everybody sees how far they are received. It gets your callsign, your grid locator, the name of this app and the stations with frequency, strength and time. Recordings are not reported.",
    ),
];

/// Messages that are kept, and so many of them are drawn.
const KEPT: usize = 3000;
pub const DRAWN: usize = 300;
/// The part of the height that the spectrum above the waterfall takes.
const SPECTRUM: f32 = 0.16;
/// Rows of the waterfall that are kept, about four minutes.
const PAST: Duration = Duration::from_secs(240);
/// From this difference on, in seconds, the clock of this computer is said to be wrong, if so many stations agree.
const WRONG: f32 = 1.0;
const AGREE: usize = 4;
/// A contact with the same station on the same band in so many seconds is the same one.
const SAME: f64 = 1200.0;

/// Whether there is a contact with a station in the logbook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worked {
    No,
    /// On another band or in another mode.
    Before,
    /// On this band in this mode.
    Same,
}

/// A contact that is to be written down. A report that is not known is empty.
struct Done {
    call: String,
    grid: String,
    start: f64,
    protocol: Protocol,
    frequency: f64,
    sent: String,
    received: String,
}

/// A message, with what the screen shows of it.
#[derive(Clone, Debug)]
pub struct Heard {
    pub id: u64,
    /// Beginning of its slot, in seconds since 1970.
    pub start: f64,
    protocol: Protocol,
    /// Where the receiver was, in Hz.
    dial: f64,
    /// The lowest tone in the sound, and where that is on the air, in Hz.
    pub tone: f32,
    pub frequency: f64,
    pub snr: f32,
    pub late: f32,
    message: Message,
    pub text: String,
    /// Who sent it, if that is known.
    pub call: Option<String>,
    /// The country of the callsign.
    pub country: Option<String>,
    pub km: Option<f64>,
    pub for_me: bool,
    pub cq: bool,
    pub worked: Worked,
    pub worth: Worth,
}

impl Heard {
    /// As in the list of contacts, such as `20 m`.
    pub fn band(&self) -> String {
        band_words(self.frequency)
    }

    /// As it is written on the air and in logbooks.
    pub fn report(&self) -> String {
        format!("{:+03.0}", self.snr.clamp(-50.0, 49.0))
    }

    pub fn grid(&self) -> &str {
        self.message.grid().unwrap_or("")
    }
}

/// Where words were painted, and the message of each.
type Places = Vec<(Bounds<Pixels>, u64)>;

pub struct Ft8 {
    /// The oldest first.
    heard: VecDeque<Heard>,
    /// What was sent.
    own: talk::Own,
    /// How many there have ever been.
    count: u64,
    chosen: Option<u64>,
    pub scope: Rc<RefCell<Scope>>,
    /// Where the words on the waterfall stand.
    notes: Rc<RefCell<Places>>,
    /// How many slots were read, and how many messages were in the last one and when it began.
    slots: u64,
    last: Option<(f64, usize)>,
    /// The middle of how late the stations of the last slots were.
    pub late: Option<f32>,
    pub reports: Reports,
    pub sending: send::Sending,
    pub wspr: send::wspr::Wspr,
    sample: Option<Sample>,
    /// What counts as needed is shown in the place of the list.
    choosing: bool,
    rung: needed::Rung,
    #[cfg(test)]
    pub told: Vec<String>,
}

/// The made-up band: what was drawn of it, and up to when.
struct Sample {
    protocol: Protocol,
    frequency: f64,
    slot: sample::Slot,
    until: f64,
}

#[cfg(test)]
impl Ft8 {
    pub fn places(&self) -> Places {
        self.notes.borrow().clone()
    }
}

impl Default for Ft8 {
    fn default() -> Self {
        let mut scope = Scope::new();
        scope.set_row_time(SLOT_ROW);
        scope.keep(PAST);
        Self {
            heard: VecDeque::new(),
            own: talk::Own::default(),
            count: 0,
            chosen: None,
            scope: Rc::new(RefCell::new(scope)),
            notes: Rc::default(),
            slots: 0,
            last: None,
            late: None,
            reports: Reports::default(),
            sending: send::Sending::default(),
            wspr: Default::default(),
            sample: None,
            choosing: false,
            rung: Default::default(),
            #[cfg(test)]
            told: Vec::new(),
        }
    }
}

/// The band in the usual way to write it, such as `20 m`.
fn band_words(hz: f64) -> String {
    let band = band_of(hz).unwrap_or("");
    let end = band.find(|c: char| c.is_ascii_alphabetic());
    let (number, unit) = band.split_at(end.unwrap_or(band.len()));
    format!("{number} {unit}")
}

/// The usual frequencies of bands that receivers without a converter reach, with their names.
pub fn places(protocol: Protocol) -> Vec<(String, f64)> {
    let all = ft8::FREQUENCIES.iter().find(|f| f.0 == protocol);
    let all = all.map_or(&[][..], |f| f.1);
    let common = |hz: &&f64| **hz < 2e9 && band_of(**hz).is_some();
    all.iter()
        .filter(common)
        .map(|hz| (band_words(*hz), *hz))
        .collect()
}

/// The moment so many seconds ago, in the time that the waterfall uses.
fn instant(ago: f64) -> Instant {
    let now = Instant::now();
    let ago = Duration::try_from_secs_f64(ago).unwrap_or_default();
    now.checked_sub(ago).unwrap_or(now)
}

impl Station {
    pub fn ft8_protocol(&self) -> Protocol {
        Protocol::from_name(self.option(PROTOCOL)).unwrap_or_default()
    }

    /// Where this radio reads messages, if it does.
    pub fn slot_channel(&self, radio: &Radio) -> Option<SlotChannel> {
        let rx = self.receivers.get(self.selected_on(Screen::Ft8))?;
        (self.is_on(READ) && rx.device == radio.device).then(|| SlotChannel {
            frequency: rx.received(),
            protocol: self.ft8_protocol(),
            own: self.text("Callsign").trim().to_uppercase(),
            wspr: self.is_wspr(),
        })
    }

    /// Changes between FT8 and FT4. On a usual frequency of one it goes to that of the other.
    pub fn set_ft8_protocol(&mut self, name: &'static str) {
        let old = self.quick_places();
        // What is being sent belongs to the mode that is left.
        if name != self.option(PROTOCOL) {
            self.stop_ft8();
        }
        self.options.insert(PROTOCOL, name);
        self.unsaved = true;
        self.at(At::On(Screen::Ft8), |s| {
            let tuned = s.receiver().map(|r| r.frequency + s.lift());
            let place = old.iter().find(|p| tuned == Some(p.1));
            let new = place.and_then(|p| {
                let all = s.quick_places();
                all.into_iter().find(|n| n.0 == p.0)
            });
            match new {
                Some((_, hz)) => s.jump_with(hz, Mode::Usb),
                None => s.sync(),
            }
        });
    }

    /// Goes to one of the usual frequencies and begins to read there.
    pub fn read_ft8_at(&mut self, hz: f64) {
        self.at(At::On(Screen::Ft8), |s| {
            if s.receiver().is_none() {
                return s.say("Connect a radio first");
            }
            s.jump_with(hz, Mode::Usb);
            if s.receiver().is_some_and(|r| r.frequency == hz) && !s.is_on(READ) {
                s.toggle(READ);
            }
        });
    }

    /// Begins to read or ends it.
    pub fn read_ft8(&mut self) {
        let is_ready = self.at(At::On(Screen::Ft8), |s| s.receiver().is_some());
        if !is_ready && !self.is_on(READ) {
            return self.say("Connect a radio first");
        }
        self.toggle(READ);
    }

    fn ft8_radio(&self) -> Option<&Radio> {
        let rx = self.receivers.get(self.selected_on(Screen::Ft8))?;
        self.radio(rx.device)
    }

    /// Fetches what was read. Runs with every tick, whatever screen is open.
    pub fn follow_ft8(&mut self) {
        if !self.is_on(READ) {
            self.ft8.sample = None;
            self.ft8.last = None;
            return self.stop_ft8();
        }
        let (mut slots, mut rows) = (Vec::new(), Vec::new());
        let device = self.ft8_radio().map(|r| r.device);
        for radio in &self.radios {
            if let Source::Live { engine, .. } = &radio.source {
                let new = (engine.take_slots(), engine.take_slot_rows());
                // What is left of a radio that read before is not of this channel.
                if device == Some(radio.device) {
                    (slots, rows) = new;
                }
            }
        }
        if self.ft8_radio().is_some_and(Radio::is_sample) {
            match self.is_wspr() {
                true => self.follow_wspr_sample(),
                false => self.follow_ft8_sample(),
            }
        } else {
            self.ft8.sample = None;
        }
        let mut scope = self.ft8.scope.borrow_mut();
        rows.into_iter().for_each(|row| scope.push_row(row));
        drop(scope);
        for slot in slots {
            self.take_slot(slot);
        }
        self.follow_ft8_sending();
        // Contacts can come from other devices too.
        if self.ticks.is_multiple_of(80) {
            self.look_up_worked();
        }
    }

    /// The band that is made up for radios without an antenna. At first it looks as after some minutes.
    fn follow_ft8_sample(&mut self) {
        let protocol = self.ft8_protocol();
        let Some(rx) = self.receivers.get(self.selected_on(Screen::Ft8)) else {
            return;
        };
        let (frequency, slot, time) = (rx.frequency, protocol.slot(), self.true_now());
        let old = self.ft8.sample.take();
        let old = old.filter(|s| (s.protocol, s.frequency) == (protocol, frequency));
        let mut sample = old.unwrap_or_else(|| {
            let begin = ((time / slot).floor() - 5.0) * slot;
            Sample {
                protocol,
                frequency,
                slot: sample::Slot::new(protocol, (begin / slot) as u64),
                until: begin,
            }
        });
        let row = SLOT_ROW.as_secs_f64();
        while sample.until + row <= time {
            let number = (sample.until / slot).floor() as u64;
            if number != sample.slot.number() {
                let done = sample.slot.number();
                self.take_slot(Slot {
                    number: done,
                    start: UNIX_EPOCH + Duration::from_secs_f64(done as f64 * slot),
                    protocol,
                    frequency,
                    decodes: sample::decodes(done),
                    reports: Vec::new(),
                });
                sample.slot = sample::Slot::new(protocol, number);
            }
            let row_of = sample
                .slot
                .row(frequency, sample.until - number as f64 * slot);
            sample.until += row;
            let mut scope = self.ft8.scope.borrow_mut();
            scope.push_row_at(row_of, instant(time - sample.until));
        }
        self.ft8.sample = Some(sample);
    }

    fn ft8_worked(&self, call: &str, band: &str, protocol: Protocol) -> Worked {
        let mut all = self.contacts.iter().filter(|c| c.call == call).peekable();
        if all.peek().is_none() {
            return Worked::No;
        }
        match all.any(|c| c.band == band && c.mode == protocol.name()) {
            true => Worked::Same,
            false => Worked::Before,
        }
    }

    fn look_up_worked(&mut self) {
        let from = self.ft8.heard.len().saturating_sub(DRAWN);
        let known: Vec<(Worked, Worth)> = self
            .ft8
            .heard
            .range(from..)
            .map(|h| {
                let look = |call: &String| {
                    let old = &h.worth;
                    let worth = self.ft8_worth(call, &old.grid, &old.state, h.frequency);
                    (self.ft8_worked(call, &h.band(), h.protocol), worth)
                };
                h.call.as_ref().map_or((Worked::No, Worth::default()), look)
            })
            .collect();
        for (heard, known) in self.ft8.heard.range_mut(from..).zip(known) {
            (heard.worked, heard.worth) = known;
        }
    }

    /// As if these messages had been read in the first turn of this half minute: text, tone and strength.
    #[cfg(test)]
    pub fn hear_ft8_now(&mut self, texts: &[(&str, f32, f32)]) {
        let start = (self.true_now() / 30.0).floor() * 30.0;
        let decodes = texts.iter().map(|(text, hz, snr)| {
            // An expedition says goodbye to one station and gives a report to the next: "Q1ABC RR73; Q2XYZ <Q9FOX> -08".
            let message = match text.split_once(" RR73; ") {
                Some((done, rest)) => {
                    let mut rest = rest.split(' ');
                    let mut word = || rest.next().unwrap().to_string();
                    let (next, from, report) = (word(), word(), word());
                    Message::Two {
                        done: ft8::Call::Full(done.into()),
                        next: ft8::Call::Full(next),
                        from: ft8::Call::Hashed(from.trim_matches(['<', '>']).into()),
                        report: report.parse().unwrap(),
                    }
                }
                None => Message::parse(text).unwrap(),
            };
            ft8::Decode {
                bits: message.write().unwrap_or_default(),
                message,
                snr: *snr,
                late: 0.0,
                hz: *hz,
            }
        });
        let frequency = self.ft8_dial().unwrap();
        self.take_slot(Slot {
            number: 0,
            start: UNIX_EPOCH + Duration::from_secs_f64(start),
            protocol: self.ft8_protocol(),
            frequency,
            decodes: decodes.collect(),
            reports: Vec::new(),
        });
    }

    fn take_slot(&mut self, slot: Slot) {
        if self.is_wspr() {
            return self.take_wspr(slot);
        }
        let start = slot.start.duration_since(UNIX_EPOCH).unwrap_or_default();
        let start = start.as_secs_f64();
        let own = self.text("Callsign").trim().to_uppercase();
        let home = Location::from_grid(self.text("Grid locator"));
        // Through a converter it is somewhere else on the air.
        let shift = self.ft8_shift();
        // A recording was sent at another time, and nobody sent the samples.
        let is_live = self
            .ft8_radio()
            .is_some_and(|r| !r.is_sample() && !r.is_recording());
        self.ft8.slots += 1;
        self.ft8.last = Some((start, slot.decodes.len()));
        self.hear_ft8_answer(&slot, start);
        if slot.decodes.len() >= AGREE && is_live {
            let mut late: Vec<f32> = slot.decodes.iter().map(|d| d.late).collect();
            late.sort_by(f32::total_cmp);
            self.ft8.late = Some(late[late.len() / 2]);
        } else if !is_live {
            self.ft8.late = None;
        }
        // Backwards the list then goes from low to high in each slot.
        let mut new = Vec::new();
        let mut decodes = slot.decodes;
        decodes.sort_by(|a, b| b.hz.total_cmp(&a.hz));
        for decode in decodes {
            let call = decode.message.from().map(str::to_uppercase);
            let frequency = slot.frequency + shift + f64::from(decode.hz);
            let band = band_words(frequency);
            let country = call.as_ref().and_then(|c| {
                let countries = self.countries();
                countries.find(c).map(|p| p.entity.name.to_string())
            });
            let km = decode.message.grid().and_then(|g| distance(g, home?));
            let worked = call.as_ref();
            let worked = worked.map_or(Worked::No, |c| self.ft8_worked(c, &band, slot.protocol));
            let worth = call.as_ref().map(|c| {
                let grid = match decode.message.grid() {
                    Some(grid) => grid.to_string(),
                    None => self.ft8_grid(c),
                };
                let state = self.ft8_state_of(c, &decode.message);
                self.ft8_worth(c, &grid, &state, frequency)
            });
            let heard = Heard {
                id: self.ft8.count,
                start,
                protocol: slot.protocol,
                dial: slot.frequency,
                tone: decode.hz,
                frequency,
                snr: decode.snr,
                late: decode.late,
                text: decode.message.to_string(),
                call,
                country,
                km,
                for_me: !own.is_empty() && decode.message.is_for(&own),
                cq: decode.message.is_cq(),
                worked,
                worth: worth.unwrap_or_default(),
                message: decode.message,
            };
            if is_live && self.is_on(REPORT) {
                self.report_heard(&heard, &own);
            }
            if is_live && heard.for_me {
                self.ring_for(crate::sounds::Kind::Message);
            }
            self.ft8.count += 1;
            if is_live && self.is_on(needed::ALARM) {
                new.push(heard.clone());
            }
            if self.ft8.heard.len() == KEPT {
                self.ft8.heard.pop_front();
            }
            self.ft8.heard.push_back(heard);
        }
        self.ring_ft8(&new);
    }

    /// Notes somebody for PSK Reporter. A message that was read wrongly mostly has a callsign that comes only once, so a
    /// station counts if it said where it is or was heard before.
    fn report_heard(&mut self, heard: &Heard, own: &str) {
        let Some(call) = heard.call.as_ref().filter(|c| *c != own) else {
            return;
        };
        let same = |h: &&Heard| h.call.as_ref() == Some(call);
        let before = self.ft8.heard.iter().rev().find(same);
        if heard.grid().is_empty() && before.is_none() {
            return;
        }
        let grid = match heard.grid() {
            "" => self.ft8_grid(call),
            grid => grid.to_string(),
        };
        let spot = Spot {
            call: call.clone(),
            grid,
            frequency: heard.frequency,
            snr: Some(heard.snr),
            mode: heard.protocol.name().into(),
            time: heard.start,
        };
        self.ft8.reports.add(spot, &heard.band());
    }

    /// Where a station said that it is.
    pub fn ft8_grid(&self, call: &str) -> String {
        let of = |h: &&Heard| h.call.as_deref() == Some(call) && !h.grid().is_empty();
        let last = self.ft8.heard.iter().rev().find(of);
        last.map_or(String::new(), |h| h.grid().to_string())
    }

    /// Whether a message is to be seen. An answer must never be out of sight.
    fn shows_heard(&self, h: &Heard) -> bool {
        match self.option(SHOWN) {
            "CQ" => h.cq && (h.for_me || self.is_ft8_wanted(h)) || h.for_me,
            "For me" => h.for_me,
            needed::ONLY => h.for_me || h.worth.reason.is_some() && self.is_ft8_wanted(h),
            _ => h.for_me || self.is_ft8_wanted(h),
        }
    }

    /// The messages that are to be seen, the newest first.
    pub fn ft8_heard(&self) -> impl Iterator<Item = &Heard> {
        self.ft8.heard.iter().rev().filter(|h| self.shows_heard(h))
    }

    pub fn ft8_chosen(&self) -> Option<&Heard> {
        let id = self.ft8.chosen?;
        self.ft8.heard.iter().find(|h| h.id == id)
    }

    /// Chooses a message, or none if it was chosen already.
    pub fn choose_heard(&mut self, id: u64) {
        self.ft8.chosen = (self.ft8.chosen != Some(id)).then_some(id);
    }

    pub fn clear_ft8(&mut self) {
        self.ft8.heard.clear();
        self.ft8.chosen = None;
        self.clear_wspr();
    }

    /// The last report that this station gave us.
    fn report_from(&self, call: &str) -> Option<String> {
        let of = |h: &&Heard| h.for_me && h.call.as_deref() == Some(call);
        let mut all = self.ft8.heard.iter().rev().filter(of);
        all.find_map(|h| match &h.message {
            Message::Contact {
                say: Say::Report(db, _),
                ..
            } => Some(format!("{db:+03}")),
            Message::Two { report, .. } => Some(format!("{report:+03}")),
            _ => None,
        })
    }

    /// Writes a contact with the sender of a message into the logbook.
    pub fn log_heard(&mut self, id: u64) -> Result<String, String> {
        let heard = self.ft8.heard.iter().find(|h| h.id == id).cloned();
        let heard = heard.ok_or("This message is gone")?;
        let call = heard.call.clone();
        let call = call.ok_or("Nobody knows who sent this message")?;
        self.log_ft8(Done {
            grid: self.ft8_grid(&call),
            start: heard.start,
            protocol: heard.protocol,
            frequency: heard.frequency,
            sent: heard.report(),
            received: self.report_from(&call).unwrap_or_default(),
            call,
        })
    }

    fn log_ft8(&mut self, done: Done) -> Result<String, String> {
        let call = done.call;
        let (date, time) = (date_at(done.start), clock_at(done.start));
        let entry = {
            let mut entry = self.new_entry(&call);
            entry.set("QSO_DATE", &date.replace('-', ""));
            entry.set("TIME_ON", &time.replace(':', ""));
            entry.set_mode(done.protocol.name());
            entry.set_frequency(done.frequency.round());
            entry.set("GRIDSQUARE", &done.grid);
            entry.set("RST_SENT", &done.sent);
            entry.set("RST_RCVD", &done.received);
            entry
        };
        let words = |time: f64| format!("{} {}", date_at(time), &clock_at(time)[..5]);
        let around = words(done.start - SAME)..=words(done.start + SAME);
        let band = band_words(done.frequency);
        let is_same = |c: &crate::records::Contact| {
            let before = (c.call.as_str(), c.band.as_str(), c.mode.as_str());
            before == (call.as_str(), band.as_str(), done.protocol.name())
                && around.contains(&format!("{} {}", c.date, c.time))
        };
        if self.contacts.iter().any(is_same) {
            return Err(format!("{call} is in the logbook already"));
        }
        self.save_entry(&new_id(), entry)?;
        self.look_up_worked();
        Ok(format!("{call} is saved in the logbook"))
    }

    /// The same for the message that is chosen, and says what happened.
    pub fn log_chosen(&mut self) {
        let result = match self.ft8.chosen {
            Some(id) => self.log_heard(id),
            None => Err("Choose a message first".into()),
        };
        self.tell(result);
    }

    /// What happens now, in a few words.
    pub fn ft8_words(&self) -> String {
        let Some(rx) = self.receivers.get(self.selected_on(Screen::Ft8)) else {
            return "No radio".into();
        };
        if !self.is_on(READ) {
            return "Not reading".into();
        }
        if let Some(problem) = self.radio(rx.device).and_then(Radio::problem) {
            return problem.to_string();
        }
        if !self.is_in_band(rx.device, rx.received(), Mode::Usb) {
            return "The radio is on another band now".into();
        }
        let late = self.ft8.late.or_else(|| self.clock_ahead());
        if let Some(late) = late.filter(|l| l.abs() > WRONG) {
            // Everybody seems late to somebody who is early.
            let how = if late > 0.0 { "ahead" } else { "behind" };
            return format!(
                "The clock of this device is {:.1} s {how}, set it",
                late.abs()
            );
        }
        match self.ft8.last {
            Some((_, count)) => {
                let slot = self.quick_slot();
                let left = slot - self.true_now().rem_euclid(slot);
                format!("{count} {}, next turn in {left:.0} s", plural(count))
            }
            None => {
                let slot = self.quick_slot();
                let left = (slot - self.true_now().rem_euclid(slot)).ceil();
                format!("next turn in {left:.0} s")
            }
        }
    }

    /// Words on the waterfall, the newest first.
    fn ft8_notes(&self) -> (Vec<Note>, Vec<Instant>) {
        let time = self.true_now();
        let oldest = time - PAST.as_secs_f64();
        let mut starts: Vec<Instant> = Vec::new();
        let mut last = None;
        let notes = self
            .ft8_heard()
            .take_while(|h| h.start > oldest)
            .filter_map(|h| {
                if last != Some(h.start) {
                    last = Some(h.start);
                    starts.push(instant(time - h.start));
                }
                let from = *starts.last()?;
                Some(Note {
                    id: h.id,
                    hz: h.dial + f64::from(h.tone),
                    width: h.protocol.width(),
                    from,
                    to: from + Duration::from_secs_f64(h.protocol.slot()),
                    text: h.call.clone().unwrap_or_else(|| h.text.clone()),
                    color: match (h.for_me, h.cq) {
                        (true, _) => hue().accent,
                        _ if h.worth.reason.is_some() => hue().wanted,
                        (_, true) => hue().text_strong,
                        _ => hue().text_soft,
                    },
                    chosen: self.ft8.chosen == Some(h.id),
                })
            })
            .collect();
        (notes, starts)
    }

    pub fn has_ft8_waterfall(&self) -> bool {
        let is_empty = self.ft8.heard.is_empty() && !self.is_on(READ);
        self.ft8_radio().is_some() && !is_empty
    }

    /// Turns the reports to PSK Reporter on or off. They need to say who hears.
    pub fn toggle_report(&mut self) {
        let is_known = |name: &str| !self.text(name).trim().is_empty();
        let is_ready = is_known("Callsign") && is_known("Grid locator");
        if !self.is_on(REPORT) && !is_ready {
            self.say("Type your callsign and grid locator in Settings first");
        }
        self.toggle(REPORT);
    }

    /// Spectrum and waterfall of the channel with the callsigns that were read. A click chooses a message.
    pub fn ft8_waterfall(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let (scope, places) = (self.ft8.scope.clone(), self.ft8.notes.clone());
        let (notes, starts) = self.ft8_notes();
        let own = self.ft8_own_tone();
        let look = self.ft8_radio().map(|radio| {
            let rx = self.receivers.get(self.selected_on(Screen::Ft8));
            let dial = rx.map_or(radio.center, |r| r.received());
            let (width, mut look) = (TONES.1, self.look(radio, dial, TONES.1, true));
            look.center = dial + width / 2.0;
            (look.marks, look.names) = (Vec::new(), Vec::new());
            (look.part, look.relief) = (SPECTRUM, false);
            look.transmitting = false;
            look.wave = self.wave(radio);
            look
        });
        div()
            .id("ft8 waterfall")
            .named("Waterfall")
            .size_full()
            .overflow_hidden()
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        let Some(look) = look else { return };
                        let mut scope = scope.borrow_mut();
                        scope.paint(bounds, &look, window, cx);
                        if let Some((tone, width)) = own {
                            let dial = look.center - TONES.1 / 2.0;
                            scope.paint_place(dial + tone, width, window, cx);
                        }
                        *places.borrow_mut() = scope.paint_notes(&notes, &starts, window, cx);
                    },
                )
                .size_full(),
            )
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                this.touch_ft8(event.position());
                cx.notify();
            }))
    }

    fn touch_ft8(&mut self, place: Point<Pixels>) {
        let found = self.ft8.notes.borrow().iter().find_map(|(bounds, id)| {
            // A finger is less exact.
            let near = bounds.dilate(gpui::px(3.0));
            near.contains(&place).then_some(*id)
        });
        let hz = self.ft8.scope.borrow().hz_at(place);
        match (found, hz, self.ft8_radio().map(|r| r.device)) {
            (Some(id), ..) => self.choose_heard(id),
            (None, Some(hz), Some(_)) => {
                let rx = self.receivers.get(self.selected_on(Screen::Ft8));
                let tone = rx.map(|rx| hz - rx.received());
                // The signal lies around the place that was touched.
                if let Some(tone) = tone {
                    self.set_ft8_tone(tone - self.ft8_protocol().width() / 2.0);
                }
            }
            _ => {}
        }
    }

    // Other programs

    /// Frequency, mode and what is read, for the state.
    pub fn ft8_state(&self) -> Value {
        let rx = self.receivers.get(self.selected_on(Screen::Ft8));
        json!({
            "reading": self.is_on(READ),
            "mode": self.option(PROTOCOL),
            "wspr": self.is_wspr().then(|| self.wspr_state()),
            "radio": rx.map(|r| r.device),
            "frequency_hz": rx.map(|r| self.on_air(r)),
            "status": self.ft8_words(),
            "slots": self.ft8.slots,
            "messages": self.ft8.heard.len(),
            "reported": self.ft8.reports.sent,
            "report_problem": self.ft8.reports.problem(),
            "sending": self.ft8_sending_state(),
            "needed": self.needed_state(),
            "screen": self.digital_map_state(),
        })
    }

    fn heard_state(&self, heard: &Heard) -> Value {
        json!({
            "number": heard.id,
            "time": format!("{}T{}Z", date_at(heard.start), clock_at(heard.start)),
            "mode": heard.protocol.name(),
            "text": heard.text,
            "from": heard.call,
            "grid": heard.message.grid(),
            "country": heard.country,
            "km": heard.km.map(f64::round),
            "snr_db": heard.snr.round(),
            "late_s": (f64::from(heard.late) * 10.0).round() / 10.0,
            "tone_hz": heard.tone.round(),
            "frequency_hz": heard.frequency.round(),
            "cq": heard.cq,
            "for_me": heard.for_me,
            "worked": match heard.worked {
                Worked::No => "never",
                Worked::Before => "before",
                Worked::Same => "on this band and mode",
            },
            "needed": heard.worth.needed(),
            "brings": self.worth_of(heard),
            "state": heard.worth.state,
            "member_of": self.member_words(&heard.worth.members),
        })
    }

    /// The tool `ft8`. `after` is the number of the last message that is known already.
    pub fn ft8_command(
        &mut self,
        action: Option<&str>,
        (mode, frequency): (Option<&'static str>, Option<f64>),
        (number, after, count): (Option<u64>, Option<u64>, usize),
    ) -> Result<Value, String> {
        if let Some(mode) = mode {
            self.set_ft8_protocol(mode);
        }
        let on = self.is_on(READ);
        match action.unwrap_or("list") {
            "list" => {}
            "start" => {
                if !on {
                    self.read_ft8();
                }
                if !self.is_on(READ) {
                    return Err("Connect a radio first".into());
                }
            }
            "stop" if on => self.toggle(READ),
            "stop" => {}
            "clear" => self.clear_ft8(),
            "call" => self.call_ft8()?,
            "answer" => {
                let number = number.ok_or("number is missing, it is in the list")?;
                self.answer_ft8(number)?;
            }
            "answer_then" => {
                let number = number.ok_or("number is missing, it is in the list")?;
                self.answer_ft8_then(number)?;
            }
            "stop_sending" => self.stop_ft8(),
            "beacon" => self.send_wspr()?,
            "log" => {
                let number = number.ok_or("number is missing, it is in the list")?;
                return Ok(json!({"message": self.log_heard(number)?}));
            }
            other => {
                return Err(format!(
                    "There is no action \"{other}\". Possible: list, start, stop, clear, log, call, answer, answer_then, stop_sending, beacon"
                ));
            }
        }
        if let Some(hz) = frequency {
            self.at(At::On(Screen::Ft8), |s| s.jump_with(hz, Mode::Usb));
        }
        self.follow_ft8();
        let all: Vec<Value> = if self.is_wspr() {
            let new = |s: &&send::wspr::Seen| after.is_none_or(|a| s.id > a);
            let all = self.wspr_heard().filter(new).take(count);
            all.map(|s| self.seen_state(s)).collect()
        } else {
            let new = |h: &&Heard| after.is_none_or(|a| h.id > a);
            let all = self.ft8_heard().filter(new).take(count);
            all.map(|h| self.heard_state(h)).collect()
        };
        let mut state = self.ft8_state();
        state["heard"] = all.into();
        Ok(state)
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "message" } else { "messages" }
}
