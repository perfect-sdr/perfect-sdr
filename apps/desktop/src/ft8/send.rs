// SPDX-License-Identifier: MPL-2.0

//! Calls and answers in FT8 and FT4. A contact goes on by itself from message to message, but each begins with a press.
//!
//! What is sent goes through [`Station::send_message`] or, with a transceiver, [`Station::send_over`]. So it stays in a
//! recording until one of them is allowed to transmit.

pub mod wspr;

use perfect_sdr_engine::ft8::{Call, Contact, Contest, Message, Protocol, START, Step, sound};
use perfect_sdr_engine::{Message as Sent, Voice};
use serde_json::{Value, json};

use super::talk::Next;
use super::{Heard, READ, now};
use crate::choice::At;
use crate::station::*;
use crate::transceiver::send::ALLOWED;
use crate::transmit::is_ham;

/// The switch: whether a finished contact is written down without a press.
pub const LOG: &str = "Log FT8 contacts";
/// The option: who shall answer.
pub const CALL: &str = "FT8 call to";
pub const CALLS: &[&str] = &["All", "DX", "POTA", "SOTA"];
/// In which half of a minute a call goes out.
pub const TURN: &str = "FT8 turn";
pub const TURNS: &[&str] = &["By itself", "First", "Second"];

/// The option: a contest in which something else than the strength is exchanged, and the field for the own part.
pub const CONTEST: &str = "FT8 contest";
pub const CONTESTS: &[&str] = &["None", "Field Day", "RTTY Roundup"];
pub const GIVEN: &str = "FT8 contest exchange";

/// The switch: an expedition is called by its rules.
pub const HOUND: &str = "Hound for expeditions";
/// A hound calls above this tone, in Hz. Below it the expedition sends.
const HOUNDS: f64 = 1_000.0;

/// The field for a message of one's own.
pub const TEXT: &str = "FT8 own text";

pub const HELP: &[(&str, &str)] = &[
    (
        TEXT,
        "A message of your own, sent once in your next turn, such as TNX 73 GL. One message holds 13 characters: letters, digits, spaces and + - . / ?. A text in the usual form, such as Q1ABC Q2XYZ RR73, is sent as that message. It goes the same way as a call: into a recording until sending is allowed.",
    ),
    (
        "FT8 sending",
        "Call CQ calls everybody, Answer goes to the sender of the chosen message. What follows is sent by itself until the contact is complete. It ends after eight times without an answer. The tone lies where nobody was heard; a click on a free place of the waterfall moves it. It goes out with an SDR while \"Send on the air\" is on, or with the transceiver while \"Allow transmitting\" is on. Without both, one message goes into a recording.",
    ),
    (
        CALL,
        "Who shall answer your call: everybody, only stations far away (DX), or with POTA and SOTA a sign that you call from a park or a summit.",
    ),
    (
        TURN,
        "Stations take turns: one half sends in the first part of every half minute, the other half in the second. By itself begins a call as soon as it can. First and Second fix the turn of your call, so that you can listen to a rare station that sends in the other one. An answer always takes the turn in which the other station listens.",
    ),
    (
        "Call next",
        "While a contact runs, choose another station and press Then. As soon as the running contact has ended, that station is answered by itself. Stop sending also forgets it.",
    ),
    (
        CONTEST,
        "In some contests stations exchange something else than the strength. Field Day: your class and section, such as 1D EMA. RTTY Roundup: your state or province, such as MA; outside the USA and Canada a number that counts up, such as 0001, which goes up by itself after every logged contact. Your call then says CQ FD or CQ RU, and the logbook gets what was sent and received. Most other contests, such as the WW Digi, use the usual messages: leave this at None for them.",
    ),
    (
        HOUND,
        "For an expedition that works many stations at once, called Fox and Hound. It sends below 1000 Hz in the first part of every half minute and says on which frequency it is, away from the usual ones. With this on, your answer goes out above 1000 Hz. When the expedition gives you a report, your reply moves to its tone, where nobody else sends. Its RR73 ends the contact, and no 73 follows. Switch it off for everybody else.",
    ),
    (
        LOG,
        "Writes a contact into the logbook as soon as both stations have the report of the other. Tests are not written down.",
    ),
];

/// A message is sent so often without an answer.
const MOST: u32 = 8;
/// The tones that every transmitter lets through, and the one to begin the search for a free place with.
const SENT: (f64, f64) = (300.0, 2_700.0);
const USUAL: f64 = 1_500.0;
/// Free space on both sides of a signal, in Hz.
const APART: f64 = 15.0;
/// Before everything that is sent there is silence for the filters, in seconds.
const LEAD: f64 = 0.1;
/// If less than this is missing at the end, it was sent to the end.
const SHORT: f64 = 0.7;
/// A message that is not over so many seconds after its end is ended.
const LATE: f64 = 1.0;
/// A signal that begins in the middle rises within so many samples.
const RISE: usize = 480;
/// Of finished sound.
const RATE: u32 = 48_000;

/// The sound card of a transceiver is opened and the radio is keyed in this time, in seconds.
const KEYED: f64 = 0.4;
/// The names that radios have for USB with sound from a computer, the usual first.
pub const DATA: [&str; 6] = ["USB-D", "DATA-U", "PKTUSB", "DIGU", "DATA-USB", "DIG-U"];

/// Where the messages go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Into a recording.
    Test,
    /// To the antenna of an SDR.
    Air,
    /// To the transceiver.
    Radio,
}

/// How far into a slot one waits for what was read in the slot before, and until when it is worth it to begin.
fn waits(protocol: Protocol) -> (f64, f64) {
    match protocol {
        Protocol::Ft8 => (1.5, 2.5),
        Protocol::Ft4 => (0.9, 1.3),
    }
}

/// The number of the slot at this time, and the seconds since its beginning.
fn slot_at(protocol: Protocol, time: f64) -> (u64, f64) {
    let number = (time / protocol.slot()).floor();
    (number as u64, time - number * protocol.slot())
}

#[derive(Default)]
pub struct Sending {
    run: Option<Run>,
    /// The lowest tone of the own signal in Hz, once there is one.
    tone: Option<f64>,
    /// The station that is answered when the running contact has ended.
    then: Option<String>,
    /// A message of this screen was cut off and its sound is still ending. What comes next waits for that by itself,
    /// so it is not in the way of a new call.
    fading: bool,
    /// The own tone before it moved to that of an expedition.
    before: Option<f64>,
}

/// How far the contact is that is being made, for the contact guide.
pub struct Present {
    pub step: Step,
    /// Whether our message is out, and the other station has its turn.
    pub waits: bool,
    pub with: Option<String>,
    pub their_grid: Option<String>,
    /// How strong the other station is here, and we are there.
    pub reports: (Option<i32>, Option<i32>),
}

/// A contact, or the wish for one.
struct Run {
    contact: Contact,
    protocol: Protocol,
    /// Where the receiver stands.
    dial: f64,
    /// Whether the slots with even numbers are ours.
    even: bool,
    /// The last slot in which something was sent, and how often without an answer.
    last: Option<u64>,
    tries: u32,
    /// Whether the other station waits for a message.
    owed: bool,
    /// When what is being sent ends.
    out: Option<f64>,
    way: Way,
    /// When the other station was first heard for us, or answered.
    since: Option<f64>,
}

/// The sound of a message that begins at [`START`] of its slot, when so many seconds of the slot are over.
fn part(whole: &[f32], into: f64) -> Vec<f32> {
    part_from(whole, into, START)
}

/// The same for a signal that begins `start` seconds after its turn.
fn part_from(whole: &[f32], into: f64, start: f64) -> Vec<f32> {
    let wait = start - LEAD - into;
    let samples = (wait.abs() * f64::from(RATE)) as usize;
    let mut part = match wait >= 0.0 {
        true => vec![0.0; samples],
        false => Vec::new(),
    };
    let from = if wait < 0.0 { samples } else { 0 };
    let from = from.min(whole.len());
    let rise = |i: usize| match from {
        0 => 1.0,
        _ => (i as f32 / RISE as f32).min(1.0),
    };
    let loud = whole[from..].iter().enumerate();
    part.extend(loud.map(|(i, x)| x * 0.95 * rise(i)));
    part
}

/// The place nearest to the usual tone in which nobody is.
#[cfg(test)]
fn free_tone(used: &[f64], width: f64) -> f64 {
    free_tone_from(used, width, SENT.0)
}

/// The same, but not below `low`.
fn free_tone_from(used: &[f64], width: f64, low: f64) -> f64 {
    let room = |tone: f64| {
        let nearest = used.iter().map(|u| (u - tone).abs());
        nearest.fold(f64::INFINITY, f64::min)
    };
    let steps = ((SENT.1 - low) / 10.0) as usize;
    let mut all: Vec<f64> = (0..=steps).map(|i| low + i as f64 * 10.0).collect();
    all.sort_by(|a, b| (a - USUAL).abs().total_cmp(&(b - USUAL).abs()));
    let free = all.iter().find(|t| room(**t) >= width + APART);
    let widest = || all.iter().max_by(|a, b| room(**a).total_cmp(&room(**b)));
    free.or_else(widest).copied().unwrap_or(USUAL)
}

impl Station {
    pub fn is_ft8_sending(&self) -> bool {
        self.ft8.sending.run.is_some()
    }

    /// Whether what is on its way now is of this screen.
    fn is_ft8_out(&self) -> bool {
        let run = self.ft8.sending.run.as_ref();
        run.is_some_and(|r| {
            let runs = match r.way {
                Way::Radio => self.is_over(),
                _ => self.is_testing(),
            };
            runs && r.out.is_some()
        })
    }

    /// Whether a transceiver is there that may transmit.
    fn is_radio_allowed(&self) -> bool {
        self.is_on(ALLOWED) && self.has_own_transceiver()
    }

    pub fn has_transceiver(&self) -> bool {
        self.is_on(crate::transceiver::SWITCH) && self.transceiver_hz().is_some()
    }

    /// Whether this device can key one. That of a remote station sends like an SDR.
    pub fn has_own_transceiver(&self) -> bool {
        self.has_transceiver()
            && self.option(crate::transceiver::WAY) != crate::transceiver::distant::STATION
    }

    fn transceiver_hz(&self) -> Option<f64> {
        let status = &self.transceiver.status;
        let is_there = status.connection == perfect_sdr_rig::Connection::Connected;
        status.frequency.filter(|_| is_there)
    }

    /// The way of the next message. An SDR that may send goes first.
    fn ft8_way(&self) -> Way {
        match (self.sends_on_air(), self.is_radio_allowed()) {
            (true, _) => Way::Air,
            (_, true) => Way::Radio,
            _ => Way::Test,
        }
    }

    /// The own signal, lowest tone and width in Hz, for the waterfall.
    pub(super) fn ft8_own_tone(&self) -> Option<(f64, f64)> {
        if self.is_wspr() {
            return Some((self.wspr_tone(), 4.0 * perfect_sdr_engine::wspr::spacing()));
        }
        let tone = self.ft8.sending.tone?;
        Some((tone, self.ft8_protocol().width()))
    }

    /// Puts the own signal there. Outside of what transmitters let through it goes to the edge.
    pub fn set_ft8_tone(&mut self, hz: f64) {
        self.ft8.sending.tone = Some(hz.clamp(SENT.0, SENT.1).round());
    }

    /// Looks for a place in which nobody was heard in the last minute.
    pub fn find_ft8_tone(&mut self) {
        let recent = self.true_now() - 60.0;
        let heard = self.ft8.heard.iter().rev();
        let used: Vec<f64> = heard
            .take_while(|h| h.start > recent)
            .map(|h| f64::from(h.tone))
            .collect();
        let low = match self.is_on(HOUND) {
            true => HOUNDS,
            false => SENT.0,
        };
        let tone = free_tone_from(&used, self.ft8_protocol().width(), low);
        self.ft8.sending.tone = Some(tone);
    }

    /// The own callsign and place, or why nobody can be called.
    fn ft8_own(&self) -> Result<(String, String), String> {
        let call = self.text("Callsign").trim().to_uppercase();
        let grid = self.text("Grid locator").trim().to_uppercase();
        if call.is_empty() || grid.len() < 4 {
            return Err("Type your callsign and grid locator in Settings first".into());
        }
        Ok((call, grid))
    }

    /// Calls everybody.
    pub fn call_ft8(&mut self) -> Result<(), String> {
        let (own, grid) = self.ft8_own()?;
        let word = Some(self.option(CALL)).filter(|w| *w != CALLS[0]);
        let contact = self.in_ft8_contest(Contact::cq(&own, &grid, word))?;
        self.begin_ft8(contact, None)
    }

    /// The contest that is chosen and the own part of its exchange, or why that cannot be sent.
    fn ft8_contest(&self) -> Result<Option<(Contest, String)>, String> {
        let (contest, probe, example) = match self.option(CONTEST) {
            "Field Day" => (Contest::FieldDay, "", "1D EMA"),
            "RTTY Roundup" => (Contest::Roundup, "579 ", "MA or 0001"),
            _ => return Ok(None),
        };
        let given = self.text(GIVEN).trim().to_uppercase();
        let message = Message::Contest {
            to: Call::Full("Q1ABC".into()),
            from: Call::Full("Q2XYZ".into()),
            thanks: false,
            rest: format!("{probe}{given}"),
        };
        match message.write() {
            Some(_) => Ok(Some((contest, given))),
            None if given.is_empty() => Err(format!(
                "Type what you give in the contest first, such as {example}"
            )),
            None => Err(format!(
                "\"{given}\" is not exchanged in this contest. Write it like this: {example}"
            )),
        }
    }

    fn in_ft8_contest(&self, contact: Contact) -> Result<Contact, String> {
        Ok(match self.ft8_contest()? {
            Some((contest, given)) => contact.in_contest(contest, &given),
            None => contact,
        })
    }

    /// Sends what stands in the field for a message of one's own, once.
    pub fn send_ft8_text(&mut self) -> Result<(), String> {
        let (own, _) = self.ft8_own()?;
        let text = self.text(TEXT).trim().to_string();
        if text.is_empty() {
            return Err("Type the message first".into());
        }
        let message = Message::parse(&text);
        let message =
            message.ok_or("This does not fit into one message. It holds 13 characters")?;
        self.begin_ft8(Contact::text(&own, message), None)?;
        self.texts.insert(TEXT, String::new());
        Ok(())
    }

    pub fn press_ft8_text(&mut self) {
        let result = self.send_ft8_text();
        self.say_ft8(result);
    }

    /// Answers the sender of a message.
    pub fn answer_ft8(&mut self, id: u64) -> Result<(), String> {
        let (own, grid) = self.ft8_own()?;
        let heard = self.ft8.heard.iter().find(|h| h.id == id).cloned();
        let heard = heard.ok_or("This message is gone")?;
        let dial = self.ft8_dial().ok_or("Connect a radio first")?;
        if heard.protocol != self.ft8_protocol() || (heard.dial - dial).abs() > NEAR {
            return Err("This station was heard on another frequency".into());
        }
        let contact = Contact::answer(&own, &grid, &heard.message, heard.snr);
        let contact = contact.ok_or("Nobody else sent this message")?;
        let contact = self.in_ft8_contest(contact)?;
        self.begin_ft8(contact, Some(&heard))
    }

    /// The button of the chosen message, and that for a call.
    pub fn press_ft8_answer(&mut self) {
        let result = match self.ft8.chosen {
            Some(id) => self.answer_ft8(id),
            None => Err("Choose a message first".into()),
        };
        self.say_ft8(result);
    }

    /// Whom the chosen message would make the next one: its sender, while a contact with somebody else runs.
    pub fn ft8_could_follow(&self) -> Option<String> {
        let run = self.ft8.sending.run.as_ref()?;
        let call = self.ft8_chosen()?.call.clone()?;
        (run.contact.with() != Some(call.as_str())).then_some(call)
    }

    /// The station that is answered after this contact.
    pub fn ft8_then(&self) -> Option<&str> {
        self.ft8.sending.then.as_deref()
    }

    /// Answers this station as soon as the running contact has ended. Without a contact it is answered at once.
    pub fn answer_ft8_then(&mut self, id: u64) -> Result<(), String> {
        if self.ft8.sending.run.is_none() {
            return self.answer_ft8(id);
        }
        let heard = self.ft8.heard.iter().find(|h| h.id == id);
        let call = heard.and_then(|h| h.call.clone());
        self.ft8.sending.then = Some(call.ok_or("This message has no sender to answer")?);
        Ok(())
    }

    /// The button beside Stop sending: the chosen station is next, or no longer.
    pub fn press_ft8_then(&mut self) {
        let call = self.ft8_could_follow();
        if call.is_some() && call.as_deref() == self.ft8_then() {
            self.ft8.sending.then = None;
            return;
        }
        let result = match self.ft8.chosen {
            Some(id) => self.answer_ft8_then(id),
            None => Err("Choose a message first".into()),
        };
        self.say_ft8(result);
    }

    /// Answers whoever waits, once nothing runs any more.
    fn follow_ft8_then(&mut self) {
        if self.ft8.sending.run.is_some() {
            return;
        }
        let Some(call) = self.ft8.sending.then.take() else {
            return;
        };
        // The newest message of that station is the one to answer.
        let newest = self
            .ft8
            .heard
            .iter()
            .filter(|h| h.call.as_deref() == Some(call.as_str()));
        let newest = newest
            .max_by(|a, b| a.start.total_cmp(&b.start))
            .map(|h| h.id);
        let result = match newest {
            Some(id) => self.answer_ft8(id),
            None => Err(format!("{call} is no longer in the list")),
        };
        self.say_ft8(result);
    }

    pub fn press_ft8_call(&mut self) {
        if self.is_ft8_sending() {
            return self.stop_ft8();
        }
        let result = self.call_ft8();
        self.say_ft8(result);
    }

    fn say_ft8(&mut self, result: Result<(), String>) {
        if let Err(why) = result {
            self.say(why);
        }
    }

    pub fn ft8_dial(&self) -> Option<f64> {
        let rx = self.receivers.get(self.selected_on(Screen::Ft8))?;
        Some(rx.received())
    }

    fn begin_ft8(&mut self, contact: Contact, to: Option<&Heard>) -> Result<(), String> {
        if self.is_wspr() {
            return Err("WSPR makes no contacts, choose FT8 or FT4 first".into());
        }
        let protocol = self.ft8_protocol();
        let dial = self.ft8_dial().ok_or("Connect a radio first")?;
        let message = contact.message().ok_or("This contact is over")?;
        if sound(protocol, &message, USUAL, 12_000).is_none() {
            return Err(format!("\"{message}\" cannot be sent in FT8 or FT4"));
        }
        let busy = self.is_testing() || self.is_over();
        if busy && !self.is_ft8_out() && !self.ft8.sending.fading {
            return Err("Something is being sent already".into());
        }
        let way = self.ft8_way();
        self.stop_ft8();
        if way == Way::Radio {
            self.tune_radio_for_ft8(dial + self.ft8_shift() - self.lift())?;
        }
        if !self.is_on(READ) {
            self.read_ft8();
        }
        // A hound that calls where the expedition sends is not heard.
        let is_low = self.ft8.sending.tone.is_some_and(|t| t < HOUNDS);
        if self.ft8.sending.tone.is_none() || (self.is_on(HOUND) && to.is_some() && is_low) {
            self.find_ft8_tone();
        }
        // The other station listens while it does not send. A call begins as soon as it can.
        let even = match to {
            Some(heard) => !slot_at(heard.protocol, heard.start + 1.0)
                .0
                .is_multiple_of(2),
            None if self.option(TURN) == TURNS[1] => true,
            None if self.option(TURN) == TURNS[2] => false,
            None => {
                let (number, into) = slot_at(protocol, self.true_now());
                let is_late = into > START;
                (number + u64::from(is_late)).is_multiple_of(2)
            }
        };
        self.ft8.sending.run = Some(Run {
            since: to.map(|h| h.start),
            contact,
            protocol,
            dial,
            even,
            last: None,
            tries: 0,
            owed: true,
            out: None,
            way,
        });
        Ok(())
    }

    /// Brings the transceiver to the frequency of the receiver, in USB for the sound of a computer if it has that.
    fn tune_radio_for_ft8(&mut self, hz: f64) -> Result<(), String> {
        if !is_ham(hz) {
            return Err("Outside the ham bands, so nothing is sent".into());
        }
        self.set_transceiver(Some(hz), Some(Mode::Usb))?;
        let modes = &self.transceiver.status.portrait.modes;
        let has = |name: &&&str| modes.iter().any(|m| m.eq_ignore_ascii_case(name));
        match DATA.iter().find(has) {
            Some(name) => self.set_transceiver_mode(name),
            None => Ok(()),
        }
    }

    /// Ends calling and answering, and what is being sent for it at once.
    pub fn stop_ft8(&mut self) {
        self.stop_wspr();
        self.ft8.sending.then = None;
        if self.is_ft8_out() {
            self.silence_ft8();
        }
        self.end_ft8();
    }

    /// As if the message that is being sent should have ended long ago.
    #[cfg(test)]
    pub fn delay_ft8(&mut self) {
        let time = self.true_now();
        let run = self.ft8.sending.run.as_mut().unwrap();
        run.out = Some(time - 2.0 * LATE);
    }

    /// Ends what is being sent now, on whichever way it is.
    fn silence_ft8(&mut self) {
        self.ft8.sending.fading = true;
        match self.ft8.sending.run.as_ref().map(|r| r.way) {
            Some(Way::Radio) => self.stop_over(),
            _ => self.stop_sending(),
        }
    }

    /// Nothing more follows. What is complete is written down.
    fn end_ft8(&mut self) {
        let used = self.ft8.sending.tone;
        // The next call is not made where the expedition sends.
        if let Some(before) = self.ft8.sending.before.take() {
            self.ft8.sending.tone = Some(before);
        }
        let Some(run) = self.ft8.sending.run.take() else {
            return;
        };
        if run.way == Way::Test || !run.contact.is_complete() || !self.is_on(LOG) {
            return;
        }
        let Some(call) = run.contact.with().map(str::to_string) else {
            return;
        };
        let words = |db: Option<i32>| db.map_or(String::new(), |db| format!("{db:+03}"));
        let (sent, received) = run.contact.reports();
        let (mut sent, mut received) = (words(sent), words(received));
        if let Some((own, theirs)) = run.contact.exchanges() {
            (sent, received) = (own, theirs.unwrap_or_default().into());
            // A number that is given goes up with every contact.
            let given = self.text(GIVEN).trim().to_string();
            if let Ok(number) = given.parse::<u32>() {
                self.texts
                    .insert(GIVEN, format!("{:04}", (number + 1).min(7_999)));
                self.unsaved = true;
            }
        }
        let grid = match run.contact.their_grid() {
            Some(grid) => grid.to_string(),
            None => self.ft8_grid(&call),
        };
        let shift = self.ft8_shift();
        let result = self.log_ft8(super::Done {
            call,
            grid,
            start: run.since.unwrap_or_else(now),
            protocol: run.protocol,
            frequency: run.dial + shift + used.unwrap_or(USUAL),
            sent,
            received,
        });
        self.tell(result);
    }

    /// Looks whether somebody answered. Gets what was read in a slot, before it is in the list.
    pub(super) fn hear_ft8_answer(&mut self, slot: &perfect_sdr_engine::Slot, start: f64) {
        let own = self.text("Callsign").trim().to_uppercase();
        let hound = self.is_on(HOUND);
        let mut fox = None;
        let Some(run) = &mut self.ft8.sending.run else {
            return;
        };
        let is_ours = slot_at(run.protocol, start + 1.0).0.is_multiple_of(2) == run.even;
        if slot.protocol != run.protocol || is_ours || (slot.frequency - run.dial).abs() > NEAR {
            return;
        }
        // If several answer, the strongest is the first.
        let mut all: Vec<_> = slot.decodes.iter().collect();
        all.sort_by(|a, b| b.snr.total_cmp(&a.snr));
        for decode in all {
            let is_new = run.contact.hear(&decode.message, decode.snr);
            let with = run.contact.with();
            if decode.message.is_for(&own) && decode.message.from() == with && with.is_some() {
                run.owed = true;
                run.since.get_or_insert(start);
            }
            if is_new {
                run.tries = 0;
            }
            if is_new && hound {
                match run.contact.step() {
                    // The reply goes where the expedition sent, which it keeps free.
                    Step::ReportBack => fox = Some(f64::from(decode.hz)),
                    // Its RR73 is the end, it does not wait for a goodbye.
                    Step::Bye => run.contact.sent(),
                    _ => {}
                }
            }
        }
        if let Some(tone) = fox {
            let sending = &mut self.ft8.sending;
            sending.before = sending.before.or(sending.tone);
            sending.tone = Some(tone.round());
        }
    }

    /// Sends what is next when its slot begins. Runs with every tick.
    pub(super) fn follow_ft8_sending(&mut self) {
        self.follow_wspr_sending();
        let time = self.true_now();
        let (reads, way) = (self.is_on(READ), self.ft8_way());
        let (dial, protocol) = (self.ft8_dial(), self.ft8_protocol());
        let busy = self.is_testing() || self.is_over();
        let read = self.ft8.last.map(|l| l.0);
        if !busy {
            self.ft8.sending.fading = false;
        }
        self.follow_ft8_then();
        let Some(run) = &mut self.ft8.sending.run else {
            return;
        };
        if let Some(until) = run.out {
            if busy {
                // On a busy computer the signal can fall behind. It never reaches into the slot of the others.
                if time > until + LATE {
                    self.silence_ft8();
                }
                return;
            }
            run.out = None;
            let (cut, tested) = (time < until - SHORT, run.way == Way::Test);
            run.contact.sent();
            if tested {
                self.ft8.sending.run = None;
                return self.say(
                    "The message is in the recordings. \"Send on the air\" lets it leave the antenna",
                );
            }
            // Whoever ended it does not want the next one either.
            if cut {
                return self.end_ft8();
            }
        }
        let moved = dial.is_none_or(|d| (d - run.dial).abs() > NEAR) || protocol != run.protocol;
        if moved || !reads || run.way != way || run.contact.step() == Step::Done {
            return self.end_ft8();
        }
        let (number, into) = slot_at(run.protocol, time);
        let (wait, latest) = waits(run.protocol);
        let is_ours = number.is_multiple_of(2) == run.even;
        if busy || !is_ours || run.last == Some(number) || into > latest {
            return;
        }
        // The answer to the last message may still be read.
        let before = (number - 1) as f64 * run.protocol.slot();
        if into < wait && read.is_none_or(|r| r < before - 1.0) {
            return;
        }
        // The goodbye is only said again if the other station asks again.
        if run.contact.step() == Step::Received && run.last.is_some() && !run.owed {
            return self.end_ft8();
        }
        if run.tries >= MOST {
            let who = run.contact.with().map(str::to_string);
            self.end_ft8();
            return self.say(match who {
                Some(call) => format!("{call} does not answer"),
                None => "Nobody answered".into(),
            });
        }
        let Some(message) = run.contact.message() else {
            return self.end_ft8();
        };
        if way == Way::Radio && !self.transceiver.status.settled {
            return;
        }
        if let Err(why) = self.send_ft8(&message, protocol, into) {
            self.end_ft8();
            return self.say(why);
        }
        let start = number as f64 * protocol.slot();
        let with = self.ft8_worked_now();
        self.ft8.own.note(start, with.as_deref(), &message);
        if let Some(run) = &mut self.ft8.sending.run {
            run.last = Some(number);
            run.tries += 1;
            run.owed = false;
            let slot = number as f64 * run.protocol.slot();
            run.out = Some(slot + START + run.protocol.length());
        }
    }

    fn send_ft8(&mut self, message: &Message, protocol: Protocol, into: f64) -> Result<(), String> {
        let tone = self.ft8.sending.tone.unwrap_or(USUAL);
        let whole = sound(protocol, message, tone, RATE).ok_or("This cannot be sent")?;
        if self.ft8_way() == Way::Radio {
            return self.send_ft8_over(whole, into);
        }
        self.at(At::On(Screen::Ft8), |s| {
            if s.receiver().is_none_or(|r| r.mode != Mode::Usb) {
                return Err("FT8 and FT4 are sent in USB, choose it first".into());
            }
            s.send_message(Sent::Sound(part(&whole, into).into()))
        })
    }

    /// Sends with the transceiver. If there is no time to key it before the signal has to begin, the beginning is missing.
    fn send_ft8_over(&mut self, whole: Vec<f32>, into: f64) -> Result<(), String> {
        let dial = self.ft8_dial().ok_or("Connect a radio first")?;
        let dial = dial + self.ft8_shift() - self.lift();
        let there = self.transceiver_hz();
        if there.is_none_or(|hz| (hz - dial).abs() > NEAR) {
            return Err("The transceiver is on another frequency than the receiver".into());
        }
        let late = (into + KEYED - START).max(0.0);
        // By the clock of this device, which the sound goes by.
        let at = now() - into + START + late;
        // No silence before it: the radio begins at the right moment.
        let sound = part(&whole, START - LEAD + late);
        self.send_over("FT8", Voice::Samples(sound), Some(at))
    }

    /// The station of the contact that is being made.
    pub fn ft8_worked_now(&self) -> Option<String> {
        let run = self.ft8.sending.run.as_ref()?;
        run.contact.with().map(String::from)
    }

    /// How far that contact is.
    pub fn ft8_present(&self) -> Option<Present> {
        let run = self.ft8.sending.run.as_ref()?;
        Some(Present {
            step: run.contact.step(),
            waits: run.out.is_none() && run.tries > 0 && !run.owed,
            with: run.contact.with().map(String::from),
            their_grid: run.contact.their_grid().map(String::from),
            reports: run.contact.reports(),
        })
    }

    /// The message that is being sent or comes next.
    pub fn ft8_next(&self) -> Option<Next> {
        let run = self.ft8.sending.run.as_ref()?;
        let logs = run.way != Way::Test && self.is_on(LOG);
        let [_, about] = self.ft8_sending_words();
        let message = run.contact.message()?;
        Some(Next::of(
            &message,
            run.contact.step(),
            logs,
            self.is_ft8_out(),
            about,
        ))
    }

    /// Where the messages go, in a few words.
    pub fn ft8_way_words(&self) -> String {
        match self.ft8_way() {
            Way::Test => "Nothing leaves the antenna, it becomes a recording".into(),
            Way::Air => format!("Sends with the SDR, {}", self.power_words()),
            Way::Radio => format!(
                "Sends with the transceiver, {:.0} %",
                self.value(Slider::Sent)
            ),
        }
    }

    /// What is or would be sent, and when.
    pub fn ft8_sending_words(&self) -> [String; 2] {
        let tone = match self.ft8.sending.tone {
            Some(tone) => format!("{tone:.0} Hz"),
            None => "a free tone".into(),
        };
        let Some(run) = &self.ft8.sending.run else {
            let about = match self.ft8_way() {
                Way::Air => format!("On the air at {tone}"),
                Way::Radio => format!("With the transceiver at {tone}"),
                Way::Test => format!("Into a recording, at {tone}"),
            };
            return ["Nothing is being sent".into(), about];
        };
        let message = run.contact.message().map(|m| m.to_string());
        let message = message.unwrap_or_default();
        if self.is_ft8_out() {
            let how = match run.way {
                Way::Test => "Into a recording",
                _ => "On the air",
            };
            return [message, format!("{how} now, at {tone}")];
        }
        let (number, into) = slot_at(run.protocol, self.true_now());
        let is_ours = number.is_multiple_of(2) == run.even && into < waits(run.protocol).1;
        let slots = match number.is_multiple_of(2) == run.even {
            _ if is_ours && run.last != Some(number) => 0.0,
            true => 2.0,
            false => 1.0,
        };
        let left = (slots * run.protocol.slot() - into).max(0.0).ceil();
        [message, format!("In {left:.0} s at {tone}")]
    }

    /// Callsign and place of the station that is worked, and of the one that is chosen if that is another.
    pub fn ft8_partners(&self) -> Vec<(String, String)> {
        let run = self.ft8.sending.run.as_ref();
        let worked = run.and_then(|r| r.contact.with()).map(String::from);
        let chosen = self.ft8_chosen().and_then(|h| h.call.clone());
        let chosen = chosen.filter(|c| Some(c) != worked.as_ref());
        let both = worked.into_iter().chain(chosen);
        both.map(|call| (call.clone(), self.ft8_grid(&call)))
            .collect()
    }

    pub(super) fn ft8_sending_state(&self) -> Value {
        let run = self.ft8.sending.run.as_ref();
        let words = self.ft8_sending_words();
        json!({
            "running": run.is_some(),
            "message": run.and_then(|r| r.contact.message()).map(|m| m.to_string()),
            "with": run.and_then(|r| r.contact.with()),
            "now": self.is_ft8_out(),
            "on_the_air": self.ft8_way() != Way::Test,
            "tries": run.map(|r| r.tries),
            "turn": run.map(|r| if r.even { TURNS[1] } else { TURNS[2] }),
            "then": self.ft8_then(),
            "hound": self.is_on(HOUND),
            "contest": self.option(CONTEST),
            "contest_exchange": run.and_then(|r| r.contact.exchanges()).map(|e| e.0),
            "tone_hz": self.ft8.sending.tone,
            "status": words[1],
        })
    }

    /// Where the frequency on the air lies above the received one, with a converter.
    pub(super) fn ft8_shift(&self) -> f64 {
        let rx = self.receivers.get(self.selected_on(Screen::Ft8));
        rx.map_or(0.0, |rx| self.on_air(rx) - rx.received())
    }
}

/// The receiver may move by so many Hz during a contact.
const NEAR: f64 = 20.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_place_where_nobody_is() {
        assert_eq!(free_tone(&[], 50.0), 1_500.0);
        let tone = free_tone(&[1_480.0, 1_560.0, 1_400.0], 50.0);
        assert!(
            [1_480.0, 1_560.0, 1_400.0]
                .iter()
                .all(|u: &f64| (u - tone).abs() >= 65.0)
        );
        assert!((tone - 1_500.0).abs() < 200.0, "{tone}");
        // In a full band it is still inside.
        let full: Vec<f64> = (0..300).map(|i| f64::from(i) * 10.0).collect();
        assert!((SENT.0..=SENT.1).contains(&free_tone(&full, 50.0)));
    }

    #[test]
    fn a_late_message_begins_in_the_middle() {
        let whole = vec![1.0; 48_000];
        let early = part(&whole, 0.1);
        assert_eq!(early.len(), 48_000 + 14_400);
        assert!(early[..14_399].iter().all(|x| *x == 0.0) && early[14_400] > 0.9);
        let late = part(&whole, 0.9);
        assert_eq!((late.len(), late[0]), (24_000, 0.0));
        assert!(late[RISE] > 0.9);
        assert!(part(&whole, 5.0).is_empty());
    }

    #[test]
    fn slots_begin_with_the_minute() {
        assert_eq!(slot_at(Protocol::Ft8, 61.0), (4, 1.0));
        assert_eq!(slot_at(Protocol::Ft4, 61.0), (8, 1.0));
    }
}
