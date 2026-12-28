// SPDX-License-Identifier: MPL-2.0

//! The beacons on shortwave: hears by itself which of them arrive and how many of their dashes, notes it for a day, and
//! goes along with one of them from band to band.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver as Answers, Sender, channel};

use perfect_sdr_dsp::beacon::{self, FRAMES, Frame, Heard};
use perfect_sdr_propagation::beacons::{self, BEACONS, FREQUENCIES, LONE, TURN};
use perfect_sdr_propagation::distance;
use perfect_sdr_propagation::{Point, around};
use serde_json::{Value, json};

use crate::station::*;
use crate::{config, orbit_data};

/// Notices beacons whenever the receiver is on one of their frequencies.
pub const NOTICE: &str = "Notice beacons";
/// The page that says which of them are on the air.
pub const PAGE: &str = "https://www.ncdxf.org/beacon/beaconschedule.html";
/// About the beacon of the German radio club.
pub const LONE_PAGE: &str = "https://www.dk0wcy.de";

pub const HELP: &[(&str, &str)] = &[
    (
        NOTICE,
        "While your receiver is in CW on one of the five beacon frequencies, the app compares what it hears with the callsign of the beacon whose turn it is, and counts the dashes. The table keeps this for a day. Nothing is sent to anybody.",
    ),
    (
        "Follow the beacon",
        "Changes the band every ten seconds along with this beacon, so you hear it on all five bands within a minute. It stops as soon as you tune by yourself.",
    ),
    (
        "Dashes",
        "Each beacon sends its callsign and a dash with 100 watts, then a dash each with 10, 1 and 0.1 watts. If you hear two dashes, 10 watts are enough to get there. If you hear all four, a tenth of a watt is.",
    ),
    (
        "Other beacons",
        "DK0WCY in northern Germany sends reports about the magnetic field and aurora in Morse code. Whether it is on the air at the moment is on its web page.",
    ),
];

const FILE: &str = "beacons.tsv";
const DAY: f64 = 86_400.0;
/// So long after a turn the last sound of it has arrived, also from a radio far away.
const LATE: f64 = 2.0;
/// Less sound than this is not enough to say that a beacon was not there.
const ENOUGH: usize = 6 * FRAMES;
/// How far beside the frequency a receiver may be, in Hz.
const BESIDE: f64 = 150.0;

/// One turn that was listened to.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// When the turn began.
    pub time: f64,
    /// Positions in [`BEACONS`] and [`FREQUENCIES`].
    pub beacon: usize,
    pub frequency: usize,
    /// `None` if nothing was heard.
    pub heard: Option<Heard>,
}

impl Note {
    fn line(&self) -> String {
        let (call, band) = (BEACONS[self.beacon].call, FREQUENCIES[self.frequency].0);
        let heard = match self.heard {
            Some(h) => format!("{}\t{:.0}", h.dashes, h.snr),
            None => "-\t-".into(),
        };
        format!("{:.0}\t{call}\t{band}\t{heard}\n", self.time)
    }

    fn read(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.split('\t').collect();
        let [time, call, band, dashes, snr] = parts[..] else {
            return None;
        };
        let heard = match dashes {
            "-" => None,
            _ => Some(Heard {
                dashes: dashes.parse().ok().filter(|d| *d <= 4)?,
                snr: snr.parse().ok()?,
            }),
        };
        Some(Self {
            time: time.parse().ok()?,
            beacon: BEACONS.iter().position(|b| b.call == call)?,
            frequency: FREQUENCIES.iter().position(|f| f.0 == band)?,
            heard,
        })
    }
}

/// What was heard of the beacons, and the one that is followed.
pub struct Watch {
    notes: Vec<Note>,
    /// Position in [`BEACONS`], and the frequency it was tuned to last.
    following: Option<(usize, Option<f64>)>,
    /// The last turn that was looked at.
    turn: u64,
    /// Results that are still being worked out.
    answers: (Sender<Note>, Answers<Note>),
}

impl Default for Watch {
    fn default() -> Self {
        let text = folder().and_then(|f| std::fs::read_to_string(f.join(FILE)).ok());
        let notes = text.iter().flat_map(|t| t.lines()).filter_map(Note::read);
        Self {
            notes: notes.collect(),
            following: None,
            turn: 0,
            answers: channel(),
        }
    }
}

fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("propagation"))
}

impl Watch {
    /// The last time that one was heard on a frequency, at most a day ago.
    pub fn last_heard(&self, beacon: usize, frequency: usize, now: f64) -> Option<(&Note, Heard)> {
        let all = self.notes.iter().rev();
        all.filter(|n| (n.beacon, n.frequency) == (beacon, frequency) && now - n.time < DAY)
            .find_map(|n| Some((n, n.heard?)))
    }

    /// How often one was listened for, and how often it was heard.
    pub fn count(&self, beacon: usize, frequency: usize, now: f64) -> (usize, usize) {
        let all = self.notes.iter();
        let all = all.filter(|n| (n.beacon, n.frequency) == (beacon, frequency));
        let recent = all.filter(|n| now - n.time < DAY);
        recent.fold((0, 0), |(tried, heard), n| {
            (tried + 1, heard + usize::from(n.heard.is_some()))
        })
    }

    pub fn following(&self) -> Option<usize> {
        self.following.map(|f| f.0)
    }

    /// Looks for the beacon of a turn in what was received, in a thread of its own.
    pub fn examine(&self, frames: Vec<Frame>, frequency: usize, turn: f64) {
        if frames.len() < ENOUGH {
            return;
        }
        let call = beacons::sending(frequency, turn).call;
        let beacon = BEACONS.iter().position(|b| b.call == call);
        let beacon = beacon.expect("it is from the same list");
        let answer = self.answers.0.clone();
        std::thread::spawn(move || {
            let heard = beacon::listen(&frames, call);
            // Nobody waits for it any more if the app was closed.
            let _ = answer.send(Note {
                time: turn,
                beacon,
                frequency,
                heard,
            });
        });
    }

    /// Takes what was worked out by now. Returns whether there was anything.
    fn take(&mut self, now: f64) -> bool {
        let new: Vec<Note> = self.answers.1.try_iter().collect();
        if new.is_empty() {
            return false;
        }
        for note in &new {
            if let Some(h) = note.heard {
                let (call, band) = (BEACONS[note.beacon].call, FREQUENCIES[note.frequency].0);
                log::info!(target: "propagation", "{call} on {band}: {} dashes, {:.0} dB", h.dashes, h.snr);
            }
        }
        self.notes.extend(new);
        self.notes.retain(|n| now - n.time < DAY);
        let text: String = self.notes.iter().map(Note::line).collect();
        let kept = folder().ok_or("there is no home folder".to_string());
        let kept = kept.and_then(|f| {
            std::fs::create_dir_all(&f).map_err(|e| e.to_string())?;
            orbit_data::keep(&f, FILE, &text)
        });
        if let Err(e) = kept {
            log::warn!(target: "propagation", "what was heard of the beacons cannot be kept: {e}");
        }
        true
    }
}

/// Short, for a table: 3 dashes, 5 min ago.
pub fn heard_words((note, heard): (&Note, Heard), now: f64) -> String {
    let dashes = match heard.dashes {
        0 => "Callsign only".to_string(),
        1 => "1 dash".into(),
        n => format!("{n} dashes"),
    };
    format!("{dashes}, {}", crate::sync::ago(now - note.time))
}

impl Station {
    /// The beacon frequency that is received in CW now, and the last seconds of it.
    fn beacon_sound(&self) -> Option<(usize, Vec<Frame>)> {
        self.radios.iter().find_map(|radio| {
            let Source::Live { engine, .. } = &radio.source else {
                return None;
            };
            let heard = self.audible(radio.device)?;
            let hz = self.on_air(heard);
            let mut all = FREQUENCIES.iter();
            let index = all.position(|f| (f.1 - hz).abs() < BESIDE)?;
            let (frames, ago) = engine.tones();
            (heard.mode == Mode::Cw && ago < 1.0).then_some((index, frames))
        })
    }

    /// Runs all the time.
    pub fn follow_beacons(&mut self) {
        let time = now();
        if self.ticks.is_multiple_of(10) {
            self.air.beacons.take(time);
        }
        let turn = |time: f64| (time / TURN) as u64;
        if let Some((beacon, tuned)) = self.air.beacons.following {
            let hz = self.receiver().map(|r| self.on_air(r));
            let still = tuned.is_none_or(|t| hz.is_some_and(|hz| (hz - t).abs() < BESIDE));
            if !still {
                return self.stop_following_beacon();
            }
            let wanted = FREQUENCIES[beacons::follows(beacon, time)].1;
            if tuned != Some(wanted) {
                // After this the sound of the last turn is gone.
                if self.is_on(NOTICE)
                    && let Some((frequency, frames)) = self.beacon_sound()
                {
                    let last = (turn(time) - 1) as f64 * TURN;
                    self.air.beacons.examine(frames, frequency, last);
                }
                if self.reaches(wanted) {
                    self.jump(wanted);
                    if self.receiver().is_some_and(|r| r.mode != Mode::Cw) {
                        self.set_mode(Mode::Cw);
                    }
                }
                let hz = self.receiver().map(|r| self.on_air(r));
                let there = hz.filter(|hz| (hz - wanted).abs() < BESIDE);
                // A band that the radio does not have is left out.
                self.air.beacons.following = Some((beacon, there.map(|_| wanted)));
            }
            return;
        }
        // The turn that ended a moment ago.
        let ended = turn(time - LATE);
        if ended != self.air.beacons.turn {
            let is_first = self.air.beacons.turn == 0;
            self.air.beacons.turn = ended;
            if !is_first
                && self.is_on(NOTICE)
                && let Some((frequency, frames)) = self.beacon_sound()
            {
                let last = (ended - 1) as f64 * TURN;
                self.air.beacons.examine(frames, frequency, last);
            }
        }
    }

    /// Goes along with a beacon from band to band.
    pub fn follow_beacon(&mut self, beacon: usize) -> Result<(), String> {
        if self.receiver().is_none() {
            return Err("Connect a radio first".into());
        }
        if !FREQUENCIES.iter().any(|f| self.reaches(f.1)) {
            return Err("This radio does not reach the beacons".into());
        }
        self.air.beacons.following = Some((beacon, None));
        self.say(format!(
            "Following {} from band to band",
            BEACONS[beacon].call
        ));
        Ok(())
    }

    /// One that is on the air and near, for those who do not name one.
    pub fn follow_nearest_beacon(&mut self) {
        let home = self.home_point().unwrap_or_default();
        let near = |i: &usize| distance(home, BEACONS[*i].at());
        let active = (0..BEACONS.len()).filter(|i| BEACONS[*i].active);
        let nearest = active.min_by(|a, b| near(a).total_cmp(&near(b)));
        let result = self.follow_beacon(nearest.unwrap_or(0));
        if let Err(e) = result {
            self.say(e);
        }
    }

    pub fn stop_following_beacon(&mut self) {
        if let Some((beacon, _)) = self.air.beacons.following.take() {
            self.say(format!("No longer following {}", BEACONS[beacon].call));
        }
    }

    /// Tunes to one of the [`LONE`] beacons.
    pub fn listen_to_lone(&mut self, index: usize) -> Result<(), String> {
        let hz = LONE[index].hz;
        if !self.reaches(hz) {
            return Err(format!("This radio does not reach {} MHz", hz / 1e6));
        }
        self.jump_with(hz, Mode::Cw);
        Ok(())
    }

    pub fn turn_to_point(&mut self, at: Point, long: bool) {
        let Some(home) = self.home_point() else {
            return self.say("Enter the grid locator of your station first");
        };
        let bearing = (around::bearing(home, at) + if long { 180.0 } else { 0.0 }) % 360.0;
        let result = self.turn_antenna(bearing, None);
        self.tell(result.map(|()| format!("The antenna turns to {bearing:.0}°")));
    }

    /// Distance, and the direction of the short and of the long path.
    pub fn beacon_way(&self, at: Point) -> Option<(f64, f64, f64)> {
        let home = self.home_point()?;
        let bearing = around::bearing(home, at);
        Some((distance(home, at), bearing, (bearing + 180.0) % 360.0))
    }

    /// For other programs.
    pub fn beacons_state(&self) -> Value {
        let time = now();
        let watch = &self.air.beacons;
        let all = BEACONS.iter().enumerate().map(|(i, b)| {
            let way = self.beacon_way(b.at());
            let bands = FREQUENCIES.iter().enumerate().map(|(f, (band, hz))| {
                let wait = beacons::until(i, f, time);
                let (tried, heard) = watch.count(i, f, time);
                let last = watch.last_heard(i, f, time).map(|(note, heard)| {
                    json!({"utc": clock_at(note.time), "dashes": heard.dashes, "snr_db": heard.snr.round()})
                });
                json!({
                    "band": band, "frequency_hz": hz, "sends_now": wait == 0.0, "sends_in_s": wait.ceil(),
                    "listened_24_h": tried, "heard_24_h": heard, "last_heard": last,
                })
            });
            json!({
                "call": b.call, "place": b.place, "on_the_air": b.active, "km": way.map(|w| w.0.round()),
                "bearing": way.map(|w| w.1.round()), "bearing_long_path": way.map(|w| w.2.round()),
                "bands": bands.collect::<Vec<_>>(),
            })
        });
        let others = LONE.iter().map(
            |b| json!({"call": b.call, "place": b.place, "frequency_hz": b.hz, "about": b.about}),
        );
        json!({
            "beacons": all.collect::<Vec<_>>(),
            "others": others.collect::<Vec<_>>(),
            "next_turn_in_s": beacons::remaining(time).ceil(),
            "following": watch.following().map(|i| BEACONS[i].call),
            "notices_by_itself": self.is_on(NOTICE),
            "dashes": "4 dashes: 0.1 W is enough, 3: 1 W, 2: 10 W, 1: 100 W",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_come_back_from_the_file() {
        let note = |heard| Note {
            time: 1_798_070_400.0,
            beacon: 13,
            frequency: 2,
            heard,
        };
        let heard = Heard {
            dashes: 3,
            snr: 12.0,
        };
        for note in [note(None), note(Some(heard))] {
            assert_eq!(Note::read(note.line().trim_end()), Some(note));
        }
        for wrong in ["", "1\tOH2B\t15 m\t9\t3", "1\tXX\t15 m\t1\t3", "nonsense"] {
            assert_eq!(Note::read(wrong), None);
        }
    }
}
