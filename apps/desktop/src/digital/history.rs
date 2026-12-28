// SPDX-License-Identifier: MPL-2.0

//! Who was heard in the text modes and in Morse code, on which band, and whether they are in the logbook. The same
//! callsigns can be reported to PSK Reporter.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_entity::Status;
use perfect_sdr_logbook::{band_of, write_safely};
use serde_json::{Value, json};

use super::words::{self, Field, Found};
use crate::cluster::{Worked, age};
use crate::files::{self, Folder};
use crate::ft8::reports::{Own, Spot};
use crate::records::plural;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// The switches. The second is off until somebody turns it on.
pub const SWITCH: &str = "Digital history";
pub const REPORT: &str = "Report text modes to PSK Reporter";

pub const HELP: &[(&str, &str)] = &[
    (
        SWITCH,
        "Lists the callsigns in the text of the digital modes and of Morse code, with time, band and country, and whether they are in your logbook. A callsign counts if it stands behind DE or CQ or was read twice. Press a line to go to that signal and take the callsign into the contact.",
    ),
    (
        REPORT,
        "Tells the site pskreporter.info whose text you read in the digital modes and in Morse code, every five minutes. It gets your callsign, your grid locator, the name of this app and the stations with frequency, mode and time. Recordings are not reported. FT8 has a switch of its own.",
    ),
];

/// Stations that are kept, and so many of them are drawn.
const KEPT: usize = 2000;
const DRAWN: usize = 100;
/// Ticks between two looks at the texts.
const EVERY: u64 = 10;
/// So many bytes before the new part of a text are looked at too, because a callsign has to come twice.
const BEFORE: usize = 1500;
/// So many bytes at the end of a text are enough to find it again after its beginning was cut off.
const END: usize = 40;

const CONTINENTS: [&str; 7] = ["AF", "AN", "AS", "EU", "NA", "OC", "SA"];

/// What one decoder has read.
#[derive(Clone, Debug, PartialEq)]
pub struct HeardText {
    /// The decoder and the signal. It stays the same as long as the text goes on.
    pub id: (u64, u64),
    pub text: String,
    /// On the air, in Hz.
    pub hz: f64,
    /// As the list of digital modes calls it, or CW.
    pub mode: String,
    /// In dB, if the decoder tells it.
    pub snr: Option<f32>,
    /// It comes from an antenna, not from a recording.
    pub is_live: bool,
}

/// What a contact with a callsign would bring.
#[derive(Clone, Debug, PartialEq)]
pub struct Marks {
    /// Empty if nobody knows it.
    pub country: String,
    /// Two letters, such as EU.
    pub continent: String,
    pub worked: Worked,
    pub country_worked: bool,
    pub station_worked: bool,
}

/// Somebody who was heard on a band in a mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub call: String,
    /// When it was heard last, in seconds since 1970.
    pub time: f64,
    pub hz: f64,
    pub band: &'static str,
    /// As ADIF calls it.
    pub mode: String,
    pub snr: Option<f32>,
}

#[derive(Default)]
pub struct Notes {
    /// The latest first.
    heard: VecDeque<Listed>,
    /// How far each text was looked at.
    seen: HashMap<(u64, u64), String>,
}

#[cfg(test)]
impl Notes {
    pub fn heard(&self) -> Vec<Listed> {
        self.heard.iter().cloned().collect()
    }
}

/// Where the part begins that came to a text. Its last letters may have been taken back, and its beginning cut off.
fn new_from(old: &str, new: &str) -> usize {
    let same = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b);
    let mut same = same.count();
    while !new.is_char_boundary(same) {
        same -= 1;
    }
    if old.len() - same <= END {
        return same;
    }
    let mut from = old.len() - END;
    while !old.is_char_boundary(from) {
        from += 1;
    }
    let end = &old[from..];
    new.rfind(end).map_or(0, |place| place + end.len())
}

/// The whole words of a text; the last one may still grow.
fn whole(text: &str) -> &str {
    let end = text.rfind(char::is_whitespace);
    end.map_or("", |end| &text[..end + 1])
}

/// The locator that this station named, before another one sends.
fn locator(text: &str, all: &[Found], call: &str) -> String {
    let own = all.iter().rposition(|f| f.is_sender && f.call == call);
    let Some(own) = own else {
        return String::new();
    };
    let next = all[own..].iter().find(|f| f.is_sender && f.call != call);
    let to = next.map_or(text.len(), |f| f.place.start);
    let from = all[own].place.end;
    let mut places = text[from..to].split_whitespace().filter_map(|w| {
        let start = w.as_ptr() as usize - text.as_ptr() as usize;
        let end = start + w.trim_end_matches(['.', ',', '=', '+']).len();
        let is = words::guess_at(text, start..end) == Some(Field::Locator);
        is.then(|| words::tidy(Field::Locator, &text[start..end]))
    });
    places.next().unwrap_or_default()
}

/// So many stations, and from where.
#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub stations: usize,
    pub countries: usize,
    pub continents: BTreeMap<String, usize>,
}

impl Station {
    pub fn worked_word(&self, call: &str) -> Marks {
        let call = call.trim().to_uppercase();
        let (hz, mode) = self.digital_contact_place().unwrap_or_default();
        self.marks_of(&call, hz, &mode)
    }

    pub fn marks_of(&self, call: &str, hz: f64, mode: &str) -> Marks {
        let countries = self.countries();
        let place = countries.find(call);
        let is = self.standing(call, hz, mode);
        Marks {
            country: place.map_or(String::new(), |p| p.entity.name.clone()),
            continent: place.map_or(String::new(), |p| p.continent.into()),
            worked: Worked::of(&is),
            country_worked: is.country != Status::New,
            station_worked: is.call != Status::New,
        }
    }

    /// Notes the callsigns of everything that is read, and rings for those somebody waits for. Runs with every tick.
    pub fn follow_heard_text(&mut self) {
        self.follow_digital_contact();
        self.follow_text_reports();
        if !self.ticks.is_multiple_of(EVERY) {
            return;
        }
        let texts = self.texts_heard();
        let is_there = |id: &(u64, u64)| texts.iter().any(|t| t.id == *id);
        self.digital.notes.seen.retain(|id, _| is_there(id));
        for heard in texts {
            self.note_text(&heard, now());
        }
    }

    fn note_text(&mut self, heard: &HeardText, time: f64) {
        let text = whole(&heard.text);
        let old = self.digital.notes.seen.get(&heard.id);
        if old.is_some_and(|old| old == text) {
            return;
        }
        let new = new_from(old.map_or("", String::as_str), text);
        self.digital.notes.seen.insert(heard.id, text.into());
        let mut from = new.saturating_sub(BEFORE);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        let (text, new) = (&text[from..], new - from);
        let own = self.text("Callsign").trim().to_uppercase();
        let all = words::found(text);
        let mode = super::contact::adif_mode(&heard.mode);
        let mut done = BTreeSet::new();
        for found in all.iter().filter(|f| f.place.end > new) {
            let call = &found.call;
            let sends = all.iter().any(|f| f.is_sender && f.call == *call);
            // Somebody who is called may be too far away to be heard.
            let is_heard = sends || !found.is_called;
            if !is_heard || is_own(call, &own) || !done.insert(call.clone()) {
                continue;
            }
            if sends && found.count > 1 && heard.is_live {
                self.report_text(heard, call, locator(text, &all, call), &mode, time);
            }
            if self.is_on(SWITCH) {
                self.note_station(Listed {
                    call: call.clone(),
                    time,
                    hz: heard.hz,
                    band: band_of(heard.hz).unwrap_or_default(),
                    mode: mode.clone(),
                    snr: heard.snr,
                });
            }
        }
        // Words that belong together may not come at once.
        let mut from = new.saturating_sub(END);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        self.ring_for_text(heard, &text[from..], &done);
    }

    fn note_station(&mut self, station: Listed) {
        let heard = &mut self.digital.notes.heard;
        let key = |s: &Listed| (s.call.clone(), s.band, s.mode.clone());
        heard.retain(|s| key(s) != key(&station));
        heard.push_front(station);
        heard.truncate(KEPT);
    }

    pub fn clear_digital_history(&mut self) {
        self.digital.notes.heard.clear();
    }

    // PSK Reporter

    fn report_text(&mut self, heard: &HeardText, call: &str, grid: String, mode: &str, time: f64) {
        // The invented callsigns of examples have no country.
        let is_real = self.countries().find(call).is_some() || cfg!(test);
        let band = band_of(heard.hz).filter(|_| is_real && self.is_on(REPORT));
        if let Some(band) = band {
            let spot = Spot {
                call: call.into(),
                grid,
                frequency: heard.hz,
                snr: heard.snr,
                mode: mode.into(),
                time,
            };
            self.ft8.reports.add(spot, band);
        }
    }

    /// Sends what waits for PSK Reporter, that of FT8 too: the site wants few packets from each station.
    fn follow_text_reports(&mut self) {
        let own = Own {
            call: self.text("Callsign").trim().to_uppercase(),
            grid: self.text("Grid locator").trim().to_uppercase(),
        };
        let is_known = !own.call.is_empty() && !own.grid.is_empty();
        let slots = is_known && self.is_on(crate::ft8::REPORT);
        let texts = is_known && self.is_on(REPORT);
        self.ft8.reports.keep(|spot| match spot.mode.as_str() {
            "FT8" | "FT4" => slots,
            _ => texts,
        });
        self.ft8.reports.follow(&own, now());
    }

    // Counts and the report as a file

    pub fn digital_counts(&self) -> Counts {
        let countries = self.countries();
        let heard = self.digital.notes.heard.iter();
        let calls: BTreeSet<&String> = heard.map(|s| &s.call).collect();
        let mut names = BTreeSet::new();
        let mut counts = Counts {
            stations: calls.len(),
            ..Default::default()
        };
        for place in calls.iter().filter_map(|c| countries.find(c)) {
            names.insert(place.entity.number);
            *counts.continents.entry(place.continent.into()).or_default() += 1;
        }
        counts.countries = names.len();
        counts
    }

    /// The history as a text for people.
    fn history_text(&self) -> String {
        let counts = self.digital_counts();
        let own = self.text("Callsign").trim().to_uppercase();
        let mut text = format!(
            "Stations heard by {own}, {} {} UTC\n\n{}, {}\n",
            date(),
            &clock()[..5],
            plural(counts.stations, "station"),
            match counts.countries {
                1 => "1 country".into(),
                n => format!("{n} countries"),
            },
        );
        for continent in CONTINENTS {
            let count = counts.continents.get(continent).copied().unwrap_or(0);
            text += &format!("{continent}: {count}\n");
        }
        let mut countries: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for s in &self.digital.notes.heard {
            let marks = self.marks_of(&s.call, s.hz, &s.mode);
            countries.entry(marks.country).or_default().insert(&s.call);
        }
        text += "\nCountries\n";
        for (name, calls) in &countries {
            let name = if name.is_empty() { "Unknown" } else { name };
            text += &format!("{name}: {}\n", calls.len());
        }
        text += "\nTime (UTC)           MHz         Band   Mode          Callsign      Continent  Country, logbook\n";
        for s in &self.digital.notes.heard {
            let marks = self.marks_of(&s.call, s.hz, &s.mode);
            let time = format!("{} {}", date_at(s.time), clock_at(s.time));
            text += &format!(
                "{time}  {:<10}  {:<5}  {:<12}  {:<12}  {:<9}  {}, {}\n",
                mhz(s.hz),
                s.band,
                s.mode,
                s.call,
                marks.continent,
                if marks.country.is_empty() {
                    "Unknown"
                } else {
                    &marks.country
                },
                marks.worked.label(),
            );
        }
        text
    }

    /// Writes it into a new file in the documents folder.
    pub fn write_history(&self) -> Result<PathBuf, String> {
        if self.digital.notes.heard.is_empty() {
            return Err("Nobody was heard yet".into());
        }
        let folder = files::folder(Folder::Documents)?;
        let time = clock()[..5].replace(':', "");
        let path = files::free(&folder, &format!("Stations heard {} {time}", date()), "txt");
        write_safely(&path, self.history_text().as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    pub fn save_history(&mut self) {
        let done = self.write_history();
        self.tell(done.map(|path| format!("Saved in {}", path.display())));
    }

    /// Goes to a signal of the history and begins a contact with the station.
    fn open_heard(&mut self, station: &Listed) {
        let hz = self.at_radio(station.hz);
        match station.mode.as_str() {
            "CW" => self.at(crate::choice::At::On(self.digital_place()), |s| s.tune(hz)),
            _ => self.open_digital(hz),
        }
        self.take_word(Field::Call, &station.call);
    }

    /// For other programs, the latest first.
    pub fn history_json(&self) -> Value {
        let counts = self.digital_counts();
        let heard = self.digital.notes.heard.iter().take(DRAWN).map(|s| {
            let marks = self.marks_of(&s.call, s.hz, &s.mode);
            json!({
                "callsign": s.call,
                "time_utc": format!("{} {}", date_at(s.time), clock_at(s.time)),
                "frequency_hz": s.hz.round(),
                "band": s.band,
                "mode": s.mode,
                "snr_db": s.snr.map(f32::round),
                "country": marks.country,
                "continent": marks.continent,
                "worked": marks.worked.label(),
                "country_worked": marks.country_worked,
                "station_worked": marks.station_worked,
            })
        });
        json!({
            "on": self.is_on(SWITCH),
            "stations": counts.stations,
            "countries": counts.countries,
            "continents": counts.continents,
            "heard": heard.collect::<Vec<_>>(),
            "reported": self.ft8.reports.sent,
            "report_problem": self.ft8.reports.problem(),
        })
    }

    /// Everybody who was heard, for the column beside the text and for the page of a phone.
    pub fn digital_history(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let counts = self.digital_counts();
        let is_on = self.is_on(SWITCH);
        let is_empty = counts.stations == 0;
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(6.0)))
            .child(bold("Heard stations"))
            .children(self.info(SWITCH, cx))
            .child(div().flex_1())
            .child(
                button(
                    "digital history on",
                    if is_on { "On" } else { "Off" },
                    is_on,
                )
                .named(SWITCH)
                .pressed(is_on)
                .on_click(Self::act(cx, |s| s.toggle(SWITCH))),
            )
            .when(!is_empty, |d| {
                d.child(
                    button("save digital history", "Save as text", false)
                        .on_click(Self::act(cx, Self::save_history)),
                )
                .child(
                    button("clear digital history", "Erase", false)
                        .on_click(Self::act(cx, Self::clear_digital_history)),
                )
            });
        let continents = counts
            .continents
            .iter()
            .map(|(name, n)| format!("{name} {n}"));
        let continents = continents.collect::<Vec<_>>().join(", ");
        let words = match (is_empty, is_on) {
            (true, false) => "Turn it on to list who is heard.".to_string(),
            (true, true) => "Nobody was heard yet.".into(),
            _ => format!(
                "Stations: {}, countries: {}",
                counts.stations, counts.countries
            ),
        };
        let rows = self.digital.notes.heard.iter().take(DRAWN).enumerate();
        let rows: Vec<_> = rows
            .map(|(i, station)| {
                let marks = self.marks_of(&station.call, station.hz, &station.mode);
                let taken = station.clone();
                let part = |text: String| dim(raw(text)).text_size(px(small())).whitespace_nowrap();
                let place = [marks.country.clone(), marks.continent.clone()];
                let place: Vec<_> = place.into_iter().filter(|t| !t.is_empty()).collect();
                column()
                    .id(("heard station", i))
                    .flex_none()
                    .min_h(px(tap(34.0)))
                    .justify_center()
                    .py(px(tight(4.0)))
                    .border_b_1()
                    .border_color(rgb(hue().line))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(hue().button)))
                    .child(
                        row()
                            .gap(px(tight(8.0)))
                            .whitespace_nowrap()
                            .child(bold(raw(&station.call)).text_color(rgb(marks.worked.color())))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(small()))
                                    .text_color(rgb(marks.worked.color()))
                                    .child(marks.worked.label()),
                            )
                            .child(dim(age(now - station.time)).text_size(px(small()))),
                    )
                    .child(
                        row()
                            .gap(px(tight(8.0)))
                            .child(part(mhz(station.hz)))
                            .child(part(station.mode.clone()))
                            .child(part(place.join(", ")).flex_1().min_w_0().truncate()),
                    )
                    .on_click(Self::act(cx, move |s| s.open_heard(&taken)))
            })
            .collect();
        let list = column().id("heard stations").min_h_0().children(rows);
        let list = match phone() {
            true => list,
            false => list.flex_1().overflow_y_scroll(),
        };
        column()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(head)
            .child(dim(words).flex_none().text_size(px(small())))
            .when(!continents.is_empty(), |d| {
                d.child(dim(raw(continents)).flex_none().text_size(px(small())))
            })
            .child(self.text_report_row(cx))
            .child(list)
    }

    /// The switch for PSK Reporter with what became of it.
    fn text_report_row(&self, cx: &mut Context<Self>) -> Div {
        let on = self.is_on(REPORT);
        let reports = &self.ft8.reports;
        let words: Option<SharedString> = match (on, reports.problem()) {
            (false, _) => None,
            (true, Some(problem)) => Some(raw(problem)),
            (true, None) => Some(format!("Reported: {}", reports.sent).into()),
        };
        row()
            .flex_none()
            .gap(px(tight(6.0)))
            .child(checkbox(REPORT, on).on_click(Self::act(cx, Self::toggle_text_report)))
            .child(
                self.label("PSK Reporter", REPORT, cx)
                    .flex_1()
                    .text_size(px(small())),
            )
            .children(words.map(|w| dim(w).text_size(px(small()))))
    }

    /// The reports have to say who hears.
    pub fn toggle_text_report(&mut self) {
        let is_known = |name: &str| !self.text(name).trim().is_empty();
        if !self.is_on(REPORT) && !(is_known("Callsign") && is_known("Grid locator")) {
            self.say("Type your callsign and grid locator in Settings first");
        }
        self.toggle(REPORT);
    }
}

/// Also with something in front of it or behind it.
pub fn is_own(call: &str, own: &str) -> bool {
    words::main_part(call).is_some_and(|main| Some(main) == words::main_part(own))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_new_in_a_text() {
        assert_eq!(new_from("", "cq"), 0);
        assert_eq!(new_from("cq de ", "cq de q1abc "), 6);
        // Taken back and typed again.
        assert_eq!(new_from("cq de q1abd ", "cq de q1abc "), 10);
        let old = format!("{} the end ", "x ".repeat(200));
        let new = format!("{}and more", &old[50..]);
        assert_eq!(&new[new_from(&old, &new)..], "and more");
        assert_eq!(new_from(&old, "something else"), 0);
        assert_eq!(new_from("ü", "é"), 0);
        assert_eq!(whole("cq de q1a"), "cq de ");
        assert_eq!(whole("cq"), "");
    }

    #[test]
    fn a_locator_belongs_to_who_sends_it() {
        let text = "cq de Q1ABC Q1ABC loc is jo62qm. k Q1ABC de Q2XYZ my loc KN41 = k";
        let all = words::found(text);
        assert_eq!(locator(text, &all, "Q1ABC"), "JO62qm");
        assert_eq!(locator(text, &all, "Q2XYZ"), "KN41");
        assert_eq!(locator(text, &all, "Q3AAA"), "");
    }

    #[test]
    fn knows_the_own_callsign() {
        assert!(is_own("Q0OWN", "Q0OWN") && is_own("Q0OWN/P", "Q0OWN"));
        assert!(!is_own("Q1ABC/P", "Q0OWN/P") && !is_own("Q1ABC", ""));
    }
}
