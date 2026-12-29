// SPDX-License-Identifier: MPL-2.0

//! A pass with a handheld radio: which ones come next, which channel fits when, the same on paper, and a guide that says
//! outside when it is time for the next channel.

use perfect_sdr_orbit::next_passes;

use super::*;
use crate::orbit::{Pass, compass};
use crate::sat::tables::{Column, Sheet};
use crate::tablet::handheld_sky::compass_word;

/// Whether the guide says the channels aloud.
pub const VOICE: &str = "Channels aloud";
pub const VOICES: &[&str] = &["Aloud", "Silent"];

const DAY: f64 = 86_400.0;
/// So far ahead passes are looked for, and so many of them are shown.
const AHEAD: f64 = 10.0 * DAY;
const MOST: usize = 14;
/// Lower ones, in degrees, are not worth going outside for: houses and trees are in the way.
const LOWEST: f64 = 5.0;
const GOOD: f64 = 10.0;

/// What a timetable was made with: the step in Hz, the first channel and what the memory has.
pub type Made = (f64, usize, Vec<(usize, Channel)>);

#[derive(Default)]
pub struct Plan {
    /// The next passes, and what they were calculated from: satellite, date of the elements and place.
    passes: Vec<Pass>,
    from: Option<(usize, [u64; 3])>,
    until: f64,
    /// The pass that the person chose.
    wanted: Option<Pass>,
    /// Which signal of the satellite: talking comes first, then listening.
    row: usize,
    guide: Option<Guide>,
}

/// It accompanies one pass.
struct Guide {
    said: Option<Stage>,
}

/// What is to be done now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// The satellite is not there yet.
    Before,
    /// This turn of the row.
    Turn(usize),
    Over,
}

/// A line of the timetable with where the satellite is then.
pub struct Line {
    pub turn: Turn,
    pub elevation: f64,
    pub azimuth: f64,
}

/// Minutes and seconds, or also hours.
pub fn countdown(seconds: f64) -> String {
    let left = seconds.max(0.0).ceil() as u64;
    let (hours, minutes, seconds) = (left / 3600, left / 60 % 60, left % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// What is to be done at a time.
fn stage(row: &[Turn], time: f64) -> Stage {
    let (Some(first), Some(last)) = (row.first(), row.last()) else {
        return Stage::Over;
    };
    match time {
        t if t < first.from => Stage::Before,
        t if t >= last.until => Stage::Over,
        t => Stage::Turn(row.iter().rposition(|r| r.from <= t).unwrap_or(0)),
    }
}

/// What a signal is for, by the letter in the names of its channels.
pub fn purpose(row: &[Turn]) -> &'static str {
    let name = row.first().and_then(|t| t.name.split(' ').next_back());
    match name.and_then(|n| n.chars().next()) {
        Some('R') => "Repeater",
        Some('P') => "Pictures",
        _ => "Voice",
    }
}

impl Station {
    fn handheld_satellite(&self) -> Option<usize> {
        let name = self.option(SATELLITE);
        SATELLITES.iter().position(|s| s.name == name)
    }

    pub fn handheld_passes(&self) -> &[Pass] {
        &self.handheld.plan.passes
    }

    /// Looks for the next passes when the old ones are over or something else has changed.
    fn find_handheld_passes(&mut self, satellite: usize, now: f64) {
        let orbit = self.sky.orbit(satellite);
        let (Some(home), Some(orbit)) = (self.sky.home(), orbit) else {
            self.handheld.plan.passes.clear();
            self.handheld.plan.from = None;
            return;
        };
        let key = [orbit.epoch, home.latitude, home.longitude].map(f64::to_bits);
        let from = Some((satellite, key));
        let plan = &self.handheld.plan;
        if plan.from != from || now >= plan.until {
            let all = match orbit.stationary {
                true => Vec::new(),
                false => next_passes(orbit, &home, now, now + AHEAD, LOWEST, MOST),
            };
            let mut passes: Vec<Pass> = all
                .into_iter()
                .enumerate()
                .map(|(i, p)| Pass::new(i, satellite, p))
                .collect();
            // The one that is running began before now.
            if let Outlook::Pass(pass) = self.sky.outlook(satellite, now)
                && pass.rise <= now
                && pass.highest >= LOWEST
                && !passes.iter().any(|p| p.is_same(pass))
            {
                passes.insert(0, *pass);
            }
            let plan = &mut self.handheld.plan;
            plan.until = passes.first().map_or(now + 600.0, |p| p.set);
            plan.passes = passes;
            plan.from = from;
        }
        self.handheld.plan.passes.retain(|p| p.set > now);
    }

    /// The pass that is shown: the chosen one, or the next that is high enough.
    pub fn handheld_pass(&self, now: f64) -> Option<Pass> {
        let plan = &self.handheld.plan;
        if let Some(wanted) = plan.wanted {
            // It may have been calculated again from newer elements.
            let known = plan.passes.iter().find(|p| p.is_same(&wanted));
            if known.is_some() {
                return known.copied();
            }
            if wanted.set > now || plan.guide.is_some() {
                return Some(wanted);
            }
        }
        let good = plan.passes.iter().find(|p| p.highest >= GOOD);
        good.or(plan.passes.first()).copied()
    }

    pub fn choose_handheld_pass(&mut self, pass: Pass) {
        self.handheld.plan.wanted = Some(pass);
        self.plan_handheld(now());
    }

    /// As if this were the only pass, whatever comes by while the tests run.
    #[cfg(test)]
    pub fn pretend_handheld_pass(&mut self, pass: Pass) {
        self.handheld.plan.passes = vec![pass];
        self.choose_handheld_pass(pass);
    }

    /// Works out which channel fits when in the pass.
    pub fn plan_handheld(&mut self, now: f64) {
        let Some(index) = self.handheld_satellite() else {
            self.handheld.timetable = None;
            return;
        };
        self.find_handheld_passes(index, now);
        if self
            .handheld
            .plan
            .wanted
            .is_some_and(|p| p.satellite != index)
        {
            self.handheld.plan.wanted = None;
            self.handheld.plan.guide = None;
        }
        let Some(pass) = self.handheld_pass(now) else {
            self.handheld.timetable = None;
            return;
        };
        let name = SATELLITES[index].name;
        let width = self.handheld_width();
        let first = self.first_channel().unwrap_or(100);
        let short = short(name);
        // The memory may have been made with the other step.
        let there = self
            .handheld
            .wanted
            .as_ref()
            .map_or(Vec::new(), |i| channels_of(&SATELLITES[index], i));
        let made = (width, first, there);
        let same = |t: &Timetable| {
            t.pass.satellite == index
                && (t.rise - pass.rise).abs() < 0.5
                && (t.set - pass.set).abs() < 0.5
                && t.made == made
        };
        if self.handheld.timetable.as_ref().is_some_and(same) {
            return;
        }
        let satellite = &SATELLITES[index];
        let seconds = (pass.set - pass.rise).max(1.0) as usize;
        let speeds: Vec<(f64, f64)> = (0..=seconds.min(7200))
            .filter_map(|i| {
                let time = pass.rise + i as f64;
                Some((time, self.sky.view(index, time)?.speed))
            })
            .collect();
        if speeds.is_empty() {
            self.handheld.timetable = None;
            return;
        }
        // A radio that cannot use it still shows when it comes.
        let family = match signals(satellite, self.handheld.family()).is_empty() {
            true => Family::default(),
            false => self.handheld.family(),
        };
        let general = channels_for(satellite, width, family);
        let there = &made.2;
        let rows = signals(satellite, family).into_iter().map(|signal| {
            let kind = format!("{short} {}", signal.kind);
            let own = |c: &Channel| c.name.starts_with(&kind);
            let known: Vec<&(usize, Channel)> = there.iter().filter(|c| own(&c.1)).collect();
            let planned = general.iter().enumerate().filter(|(_, c)| own(c));
            let planned: Vec<(usize, Channel)> =
                planned.map(|(i, c)| (first + i, c.clone())).collect();
            let is_there = !known.is_empty();
            let row = match is_there {
                true => known.into_iter().cloned().collect(),
                false => planned,
            };
            timetable(&signal, &row, is_there, &speeds)
        });
        let rows: Vec<Vec<Turn>> = rows.filter(|r| !r.is_empty()).collect();
        self.handheld.timetable = Some(Timetable {
            pass,
            rise: pass.rise,
            set: pass.set,
            highest: pass.highest,
            rows,
            made,
        });
    }

    /// The signal that is shown, by its place among those of the satellite.
    pub fn handheld_row(&self) -> usize {
        let rows = self.handheld.timetable.as_ref().map_or(0, |t| t.rows.len());
        self.handheld.plan.row.min(rows.saturating_sub(1))
    }

    pub fn choose_handheld_row(&mut self, row: usize) {
        self.handheld.plan.row = row;
        if let Some(guide) = &mut self.handheld.plan.guide {
            guide.said = None;
        }
    }

    /// The turns of the chosen signal.
    pub fn handheld_turns(&self) -> &[Turn] {
        let table = self.handheld.timetable.as_ref();
        let row = table.and_then(|t| t.rows.get(self.handheld_row()));
        row.map_or(&[], Vec::as_slice)
    }

    /// The timetable of a signal with the place in the sky at the beginning of each line.
    pub fn handheld_lines(&self, row: &[Turn]) -> Vec<Line> {
        let satellite = self.handheld.timetable.as_ref().map(|t| t.pass.satellite);
        let line = |turn: &Turn| {
            let spot = self.spot_at(satellite?, turn.from)?;
            Some(Line {
                turn: turn.clone(),
                elevation: spot.elevation,
                azimuth: spot.azimuth,
            })
        };
        row.iter().filter_map(line).collect()
    }

    // The guide

    pub fn is_guiding(&self) -> bool {
        self.handheld.plan.guide.is_some()
    }

    pub fn start_guide(&mut self) -> Result<(), String> {
        self.plan_handheld(now());
        let table = self.handheld.timetable.as_ref();
        let pass = table.filter(|t| !t.rows.is_empty()).map(|t| t.pass);
        let pass = pass.ok_or_else(|| self.no_timetable_words().to_string())?;
        self.handheld.plan.wanted = Some(pass);
        self.handheld.plan.guide = Some(Guide { said: None });
        Ok(())
    }

    pub fn stop_guide(&mut self) {
        self.handheld.plan.guide = None;
        self.plan_handheld(now());
    }

    pub fn guide_stage(&self, time: f64) -> Stage {
        stage(self.handheld_turns(), time)
    }

    /// Says the next channel when it is time for it. The screen shows it by itself.
    pub(super) fn follow_guide(&mut self) {
        let time = now();
        let Some(guide) = &self.handheld.plan.guide else {
            return;
        };
        let stage = self.guide_stage(time);
        if guide.said == Some(stage) {
            return;
        }
        let turns = self.handheld_turns();
        let channel = |t: &Turn| match t.there {
            true => format!("Channel {}", t.channel),
            false => format!("{} MHz", mhz(t.receive)),
        };
        let text = match stage {
            Stage::Before => turns.first().map(channel),
            Stage::Turn(i) => turns.get(i).map(channel),
            Stage::Over => Some("The pass is over".to_string()),
        };
        if let Some(guide) = &mut self.handheld.plan.guide {
            guide.said = Some(stage);
        }
        if let Some(text) = text.filter(|_| self.option(VOICE) == VOICES[0]) {
            self.say_aloud(text, 0.0);
        }
    }

    pub fn guide_state(&self) -> Value {
        if !self.is_guiding() {
            return Value::Null;
        }
        let time = now();
        let turns = self.handheld_turns();
        let table = self.handheld.timetable.as_ref();
        let turn = match self.guide_stage(time) {
            Stage::Before => turns.first(),
            Stage::Turn(i) => turns.get(i),
            Stage::Over => None,
        };
        json!({
            "stage": match self.guide_stage(time) {
                Stage::Before => "before the pass",
                Stage::Turn(_) => "in the pass",
                Stage::Over => "over",
            },
            "channel": turn.map(|t| t.channel),
            "receive_hz": turn.map(|t| t.receive),
            "send_hz": turn.and_then(|t| t.send),
            "until": turn.map(|t| clock_at(t.until)),
            "rises_in_seconds": table.map(|t| (t.rise - time).max(0.0).round()),
        })
    }

    // On paper

    /// Every signal of the pass, line after line.
    pub fn handheld_sheet(&self) -> Option<Sheet> {
        let table = self.handheld.timetable.as_ref()?;
        let pass = &table.pass;
        let mut rows = Vec::new();
        for row in &table.rows {
            for line in self.handheld_lines(row) {
                let turn = &line.turn;
                rows.push(vec![
                    self.sat_second(turn.from),
                    self.sat_second(turn.until),
                    match turn.there {
                        true => turn.channel.to_string(),
                        false => String::new(),
                    },
                    purpose(row).to_string(),
                    mhz(turn.receive),
                    turn.send.map_or(String::new(), mhz),
                    format!("{:.0}°", line.elevation),
                    compass(line.azimuth).to_string(),
                ]);
            }
        }
        let [rise, top, set] = pass.azimuths.map(compass).map(compass_word);
        let radio = self.chosen_handheld().map(|o| o.words());
        let mut notes = vec![
            format!(
                "Rises in the {rise}, up to {:.0}° in the {top}, sets in the {set}",
                pass.highest
            ),
            format!("Times in {}", self.sat_zone_words()),
        ];
        notes.extend(radio.map(|r| crate::words::raw(r).to_string()));
        Some(Sheet {
            title: format!(
                "{}, {} {}\u{2013}{}",
                pass.satellite().name,
                self.sat_date(pass.rise),
                self.sat_minute(pass.rise),
                self.sat_minute(pass.set)
            ),
            notes,
            columns: vec![
                Column::plain("From"),
                Column::plain("Until"),
                Column::plain("Channel"),
                Column::plain("Signal"),
                Column::plain("Listen, MHz"),
                Column::plain("Talk, MHz"),
                Column::plain("Height"),
                Column::plain("Direction"),
            ],
            rows,
        })
    }

    /// Prints the timetable, or saves it where nothing can be printed.
    pub fn print_handheld_plan(&mut self) {
        self.plan_handheld(now());
        let (Some(sheet), Some(pass)) = (
            self.handheld_sheet(),
            self.handheld.timetable.as_ref().map(|t| t.pass),
        ) else {
            return self.say(self.no_timetable_words());
        };
        let minute = self.sat_minute(pass.rise).replace(':', "");
        let name = files::clean(&format!(
            "{} {} {minute}",
            pass.satellite().name,
            self.sat_date(pass.rise)
        ));
        self.hand_over_sheet(&name, sheet, &pass);
    }

    /// Why there is no pass to show.
    pub fn no_timetable_words(&self) -> &'static str {
        match self
            .handheld_satellite()
            .map(|i| self.sky.outlook(i, now()))
        {
            Some(Outlook::NoLocation) => {
                "Set your grid locator in the settings, then the passes are shown here."
            }
            Some(Outlook::NoData) => "The orbit of this satellite is not known yet.",
            Some(Outlook::Never | Outlook::Pass(_)) => {
                "This satellite does not come by in the next days."
            }
            _ => "The pass is being calculated.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_to_be_done() {
        let turn = |channel, from, until| Turn {
            channel,
            there: true,
            name: "ISS V1".into(),
            receive: 145_800_000,
            send: None,
            from,
            until,
        };
        let row = [turn(100, 50.0, 60.0), turn(101, 60.0, 90.0)];
        let all = [0.0, 50.0, 59.9, 60.0, 89.0, 90.0].map(|t| stage(&row, t));
        let wanted = [
            Stage::Before,
            Stage::Turn(0),
            Stage::Turn(0),
            Stage::Turn(1),
            Stage::Turn(1),
            Stage::Over,
        ];
        assert_eq!(all, wanted);
        assert_eq!(stage(&[], 0.0), Stage::Over);
        assert_eq!(purpose(&row), "Voice");
    }

    #[test]
    fn counts_down() {
        assert_eq!(countdown(59.2), "1:00");
        assert_eq!(countdown(-3.0), "0:00");
        assert_eq!(countdown(4000.0), "1:06:40");
    }
}
