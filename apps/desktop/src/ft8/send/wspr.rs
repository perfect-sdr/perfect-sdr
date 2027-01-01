// SPDX-License-Identifier: MPL-2.0

//! WSPR on the screen of the quick contacts: a beacon that says callsign, place and power in two minutes, and can be
//! read far below the noise. Nobody answers it. Whoever hears it knows how far a signal gets.
//!
//! The engine reads all signals of a turn at once. The own signal goes out once for every press, the same ways as a
//! call in FT8.

use std::collections::VecDeque;

use perfect_sdr_engine::wspr::{self, Report};
use perfect_sdr_logbook::band_of;
use perfect_sdr_orbit::Location;

use super::super::{PROTOCOL, band_words};
use super::*;
use crate::logbook::distance;

/// The name among FT8 and FT4.
pub const NAME: &str = "WSPR";
/// The option: the power that the signal tells.
pub const POWER: &str = "WSPR power";
pub const POWERS: &[&str] = &[
    "0.2 W", "0.5 W", "1 W", "2 W", "5 W", "10 W", "20 W", "50 W", "100 W",
];

pub const HELP: &[(&str, &str)] = &[
    (
        "WSPR",
        "A beacon: it says your callsign, your grid locator and your power in two minutes, and can be read far below the noise. Nobody answers. The list shows whom you hear and from how far. Send once sends your own signal in the next turn, which begins with an even minute, so the clock of this device must be right to about a second. It goes the same way as a call in FT8: into a recording until sending is allowed.",
    ),
    (
        POWER,
        "The power that your signal tells to those who hear it. It does not change what the transmitter gives; set that at the radio and choose the nearest value here.",
    ),
];

/// The dial frequencies in USB on which WSPR is sent. The signals lie 1400 to 1600 Hz above them.
const PLACES: [f64; 15] = [
    136_000.0,
    474_200.0,
    1_836_600.0,
    3_568_600.0,
    5_287_200.0,
    7_038_600.0,
    10_138_700.0,
    14_095_600.0,
    18_104_600.0,
    21_094_600.0,
    24_924_600.0,
    28_124_600.0,
    50_293_000.0,
    70_091_000.0,
    144_489_000.0,
];

/// Signals that are kept.
const KEPT: usize = 2000;
/// The own signal begins up to so many seconds after its time; later it would be read badly.
const LATEST: f64 = 1.6;
/// Where own signals lie above the dial, in Hz: the lowest place and how many of them, 10 Hz apart.
const OWN: (f64, u64) = (1_420.0, 16);

/// A signal that was read.
#[derive(Clone, Debug)]
pub struct Seen {
    pub id: u64,
    /// Beginning of its turn, in seconds since 1970.
    pub start: f64,
    pub call: String,
    pub grid: String,
    pub dbm: u8,
    pub snr: f32,
    pub late: f32,
    /// On the air, in Hz.
    pub frequency: f64,
    pub tone: f64,
    pub km: Option<f64>,
    pub country: Option<String>,
}

impl Seen {
    /// The power in the usual way, such as `5 W` or `200 mW`.
    pub fn power(&self) -> String {
        let watts = 10f64.powf(f64::from(self.dbm) / 10.0) / 1000.0;
        // Two digits are all that the steps of 3 and 4 dB tell.
        let step = 10f64.powf(watts.log10().floor() - 1.0);
        match (watts / step).round() * step {
            w if w >= 1.0 => format!("{w:.0} W"),
            w if w >= 0.001 => format!("{:.0} mW", w * 1000.0),
            w => format!("{:.0} \u{b5}W", w * 1e6),
        }
    }
}

#[derive(Default)]
pub struct Wspr {
    /// The oldest first.
    heard: VecDeque<Seen>,
    /// The own signal goes out in the next turn.
    waits: bool,
    /// When what is being sent ends, and which way it goes.
    out: Option<(f64, Way)>,
    /// The last turn that was made up for a radio without an antenna.
    sample: Option<u64>,
    /// Seconds that the turns are moved, so that a test need not wait for an even minute.
    #[cfg(test)]
    moved: f64,
}

impl Station {
    pub fn is_wspr(&self) -> bool {
        self.option(PROTOCOL) == NAME
    }

    /// Seconds from one turn of the chosen mode to the next.
    pub fn quick_slot(&self) -> f64 {
        match self.is_wspr() {
            true => wspr::SLOT,
            false => self.ft8_protocol().slot(),
        }
    }

    /// The usual frequencies of the chosen mode, with the names of their bands.
    pub fn quick_places(&self) -> Vec<(String, f64)> {
        match self.is_wspr() {
            true => {
                let known = PLACES.iter().filter(|hz| band_of(**hz).is_some());
                known.map(|hz| (band_words(*hz), *hz)).collect()
            }
            false => super::super::places(self.ft8_protocol()),
        }
    }

    /// The time by which the turns of WSPR go.
    fn wspr_now(&self) -> f64 {
        #[cfg(test)]
        return self.true_now() + self.ft8.wspr.moved;
        #[cfg(not(test))]
        self.true_now()
    }

    /// As if a turn began a minute ago, so that the next one is a minute away whatever the clock says.
    #[cfg(test)]
    pub fn be_inside_wspr_turn(&mut self) {
        let into = self.true_now().rem_euclid(wspr::SLOT);
        self.ft8.wspr.moved = 60.0 - into;
    }

    /// As if a turn began just now.
    #[cfg(test)]
    pub fn begin_wspr_turn(&mut self) {
        let into = self.true_now().rem_euclid(wspr::SLOT);
        self.ft8.wspr.moved = 0.2 - into;
    }

    /// What was read in a turn of two minutes.
    pub(in crate::ft8) fn take_wspr(&mut self, slot: perfect_sdr_engine::Slot) {
        let start = slot.start.duration_since(std::time::UNIX_EPOCH);
        let start = start.unwrap_or_default().as_secs_f64();
        let home = Location::from_grid(self.text("Grid locator"));
        let shift = self.ft8_shift();
        self.ft8.slots += 1;
        self.ft8.last = Some((start, slot.reports.len()));
        self.ft8.late = None;
        let mut reports = slot.reports;
        reports.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        for read in reports {
            let country = {
                let countries = self.countries();
                let found = countries.find(&read.report.call);
                found.map(|p| p.entity.name.to_string())
            };
            let seen = Seen {
                id: self.ft8.count,
                start,
                km: home.and_then(|home| distance(&read.report.grid, home)),
                call: read.report.call,
                grid: read.report.grid,
                dbm: read.report.dbm,
                snr: read.snr,
                late: read.late,
                frequency: slot.frequency + shift + read.hz,
                tone: read.hz,
                country,
            };
            self.ft8.count += 1;
            if self.ft8.wspr.heard.len() == KEPT {
                self.ft8.wspr.heard.pop_front();
            }
            self.ft8.wspr.heard.push_back(seen);
        }
    }

    /// The newest first.
    pub fn wspr_heard(&self) -> impl Iterator<Item = &Seen> {
        self.ft8.wspr.heard.iter().rev()
    }

    pub(in crate::ft8) fn clear_wspr(&mut self) {
        self.ft8.wspr.heard.clear();
    }

    /// For a radio without an antenna: a few made-up stations in every turn, and at first those of the turn before.
    pub(in crate::ft8) fn follow_wspr_sample(&mut self) {
        let Some(rx) = self.receivers.get(self.selected_on(Screen::Ft8)) else {
            return;
        };
        let frequency = rx.received();
        let now = (self.wspr_now() / wspr::SLOT).floor() as u64;
        let done = match self.ft8.wspr.sample {
            Some(last) if last + 1 >= now => return,
            Some(_) | None => now - 1,
        };
        self.ft8.wspr.sample = Some(done);
        const MADE_UP: [(&str, &str, u8, f64); 7] = [
            ("Q1ABC", "IO91", 37, 1_412.0),
            ("Q2XYZ", "JO62", 23, 1_447.0),
            ("QD4JNT", "KN41", 30, 1_468.0),
            ("Q5LMN", "FN42", 37, 1_503.0),
            ("Q7RST", "PM95", 33, 1_531.0),
            ("Q8UVW", "QF56", 40, 1_556.0),
            ("Q9EFG", "GG87", 27, 1_584.0),
        ];
        // Not everybody sends in every turn, and the strength changes.
        let dice = |i: usize| (done.wrapping_mul(2_654_435_761) >> (3 * i + 4)) % 8;
        let stations = MADE_UP.iter().enumerate().filter(|(i, _)| dice(*i) < 5);
        let reports = stations.map(|(i, (call, grid, dbm, hz))| wspr::Decode {
            report: Report::new(call, grid, *dbm),
            hz: *hz,
            late: dice(i + 3) as f32 * 0.1 - 0.3,
            snr: -27.0 + (dice(i + 1) * 3) as f32,
        });
        self.take_wspr(perfect_sdr_engine::Slot {
            number: done,
            start: std::time::UNIX_EPOCH
                + std::time::Duration::from_secs_f64(done as f64 * wspr::SLOT),
            protocol: Protocol::default(),
            frequency,
            decodes: Vec::new(),
            reports: reports.collect(),
        });
    }

    // Sending

    /// What the own signal says, if it can be said in WSPR.
    fn wspr_report(&self) -> Result<Report, String> {
        let call = self.text("Callsign").trim().to_uppercase();
        let grid = self.text("Grid locator").trim().to_uppercase();
        if call.is_empty() || grid.len() < 4 {
            return Err("Enter your callsign and your grid locator first".into());
        }
        let watts = self.option(POWER).trim_end_matches(" W").parse();
        let report = Report::new(&call, &grid[..4], Report::dbm_of(watts.unwrap_or(5.0)));
        match report.pack() {
            Some(_) => Ok(report),
            None => Err(format!(
                "{call} cannot be sent in WSPR: it takes a callsign with at most three letters after its digit and without a stroke"
            )),
        }
    }

    /// The lowest tone of the own signal, in Hz. It stays the same for a callsign, so that it can be found again.
    pub fn wspr_tone(&self) -> f64 {
        let call = self.text("Callsign").trim().to_uppercase();
        let sum = call.bytes().fold(7u64, |sum, b| sum * 31 + u64::from(b));
        OWN.0 + (sum % OWN.1) as f64 * 10.0
    }

    /// Whether the own signal waits for its turn or is on its way.
    pub fn is_wspr_sending(&self) -> bool {
        self.ft8.wspr.waits || self.ft8.wspr.out.is_some()
    }

    /// Sends the own signal once, in the next turn.
    pub fn send_wspr(&mut self) -> Result<(), String> {
        if !self.is_wspr() {
            return Err("Choose WSPR first".into());
        }
        let dial = self.ft8_dial().ok_or("Connect a radio first")?;
        self.wspr_report()?;
        if self.is_wspr_sending() {
            return Ok(());
        }
        if self.is_testing() || self.is_over() {
            return Err("Something is being sent already".into());
        }
        if self.ft8_way() == Way::Radio {
            self.tune_radio_for_ft8(dial + self.ft8_shift() - self.lift())?;
        }
        if !self.is_on(READ) {
            self.read_ft8();
        }
        self.ft8.wspr.waits = true;
        Ok(())
    }

    /// Forgets the turn that was asked for, and ends the signal that is on its way.
    pub fn stop_wspr(&mut self) {
        self.ft8.wspr.waits = false;
        match self.ft8.wspr.out.take() {
            Some((_, Way::Radio)) if self.is_over() => self.stop_over(),
            Some(_) if self.is_testing() => self.stop_sending(),
            _ => {}
        }
    }

    /// The button: sends once, or ends it.
    pub fn press_wspr(&mut self) {
        if self.is_wspr_sending() {
            return self.stop_wspr();
        }
        let result = self.send_wspr().map(|()| String::new());
        if result.is_err() {
            self.tell(result);
        }
    }

    /// Sends the own signal when its turn begins. Runs with every tick.
    pub(super) fn follow_wspr_sending(&mut self) {
        let time = self.wspr_now();
        let busy = self.is_testing() || self.is_over();
        if let Some((until, way)) = self.ft8.wspr.out {
            if busy {
                if time > until + LATE {
                    self.stop_wspr();
                }
                return;
            }
            self.ft8.wspr.out = None;
            if way == Way::Test && time > until - SHORT {
                self.say(
                    "The signal is in the recordings. \"Send on the air\" lets it leave the antenna",
                );
            }
            return;
        }
        if !self.ft8.wspr.waits {
            return;
        }
        if !self.is_on(READ) || !self.is_wspr() {
            self.ft8.wspr.waits = false;
            return;
        }
        let turn = (time / wspr::SLOT).floor() * wspr::SLOT;
        let into = time - turn;
        let way = self.ft8_way();
        if busy || into > LATEST || (way == Way::Radio && !self.transceiver.status.settled) {
            return;
        }
        self.ft8.wspr.waits = false;
        match self.send_wspr_now(way, into) {
            Ok(()) => self.ft8.wspr.out = Some((turn + wspr::START + wspr::length(), way)),
            Err(why) => self.say(why),
        }
    }

    fn send_wspr_now(&mut self, way: Way, into: f64) -> Result<(), String> {
        let report = self.wspr_report()?;
        let whole = wspr::sound(&report, self.wspr_tone(), RATE).ok_or("This cannot be sent")?;
        if way == Way::Radio {
            let dial = self.ft8_dial().ok_or("Connect a radio first")?;
            let dial = dial + self.ft8_shift() - self.lift();
            if self
                .transceiver_hz()
                .is_none_or(|hz| (hz - dial).abs() > NEAR)
            {
                return Err("The transceiver is on another frequency than the receiver".into());
            }
            let late = (into + KEYED - wspr::START).max(0.0);
            // By the clock of this device, which the sound goes by.
            let at = now() - into + wspr::START + late;
            let sound = part_from(&whole, wspr::START - LEAD + late, wspr::START);
            return self.send_over(NAME, Voice::Samples(sound), Some(at));
        }
        self.at(At::On(Screen::Ft8), |s| {
            if s.receiver().is_none_or(|r| r.mode != Mode::Usb) {
                return Err("WSPR is sent in USB, choose it first".into());
            }
            s.send_message(Sent::Sound(part_from(&whole, into, wspr::START).into()))
        })
    }

    /// What happens with the own signal, in a few words.
    pub fn wspr_sending_words(&self) -> String {
        let tone = self.wspr_tone();
        let time = self.wspr_now();
        if let Some((until, way)) = self.ft8.wspr.out {
            let how = match way {
                Way::Test => "Into a recording",
                _ => "On the air",
            };
            let left = (until - time).max(0.0).ceil();
            return format!("{how} now at {tone:.0} Hz, {left:.0} s left");
        }
        if self.ft8.wspr.waits {
            let left = (wspr::SLOT - time.rem_euclid(wspr::SLOT)).ceil();
            return format!("In {left:.0} s at {tone:.0} Hz");
        }
        match self.ft8_way() {
            Way::Air => format!("On the air at {tone:.0} Hz"),
            Way::Radio => format!("With the transceiver at {tone:.0} Hz"),
            Way::Test => format!("Into a recording at {tone:.0} Hz"),
        }
    }

    /// What the own signal says or why it cannot be sent, and what happens with it.
    pub fn wspr_state_words(&self) -> (Result<String, String>, String) {
        let own = self.wspr_report().map(|r| r.to_string());
        (own, self.wspr_sending_words())
    }

    // Other programs

    pub(in crate::ft8) fn wspr_state(&self) -> Value {
        let report = self.wspr_report();
        json!({
            "signals": self.ft8.wspr.heard.len(),
            "own": report.as_ref().ok().map(|r| r.to_string()),
            "problem": report.err(),
            "waits": self.ft8.wspr.waits,
            "now": self.ft8.wspr.out.is_some(),
            "on_the_air": self.ft8_way() != Way::Test,
            "tone_hz": self.wspr_tone(),
            "status": self.wspr_sending_words(),
        })
    }

    pub(in crate::ft8) fn seen_state(&self, seen: &Seen) -> Value {
        json!({
            "number": seen.id,
            "time": format!("{}T{}Z", date_at(seen.start), clock_at(seen.start)),
            "mode": NAME,
            "text": format!("{} {} {}", seen.call, seen.grid, seen.dbm),
            "from": seen.call,
            "grid": seen.grid,
            "power_dbm": seen.dbm,
            "power": seen.power(),
            "country": seen.country,
            "km": seen.km.map(f64::round),
            "snr_db": seen.snr.round(),
            "late_s": (f64::from(seen.late) * 10.0).round() / 10.0,
            "tone_hz": seen.tone.round(),
            "frequency_hz": seen.frequency.round(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_power_is_said_in_the_usual_way() {
        let seen = |dbm| Seen {
            id: 0,
            start: 0.0,
            call: "Q1ABC".into(),
            grid: "IO91".into(),
            dbm,
            snr: 0.0,
            late: 0.0,
            frequency: 0.0,
            tone: 0.0,
            km: None,
            country: None,
        };
        let all = [0, 23, 27, 30, 37, 50].map(|dbm| seen(dbm).power());
        assert_eq!(all, ["1 mW", "200 mW", "500 mW", "1 W", "5 W", "100 W"]);
    }

    #[test]
    fn every_power_of_the_list_can_be_told() {
        for power in POWERS {
            let watts: f64 = power.trim_end_matches(" W").parse().unwrap();
            let report = Report::new("Q1ABC", "IO91", Report::dbm_of(watts));
            assert!(report.pack().is_some(), "{power}");
        }
    }
}
