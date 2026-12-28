// SPDX-License-Identifier: MPL-2.0

//! What can be done with a spot: its menu, what a click does, and everything that goes along with it, such as split, the
//! antenna and the reference for the logbook. Also spots of one's own, for the cluster and for Parks on the Air.

use std::path::Path;
use std::sync::mpsc::{Receiver as Answer, TryRecvError, channel};

use gpui::Context;
use perfect_sdr_cluster::{Program, Spot, qsx_in, web};
use perfect_sdr_logbook::{Contact as Entry, capital_calls};

use super::filters::Loaded;
use super::list::{CLICK, KEEP_MODE, LEFT_OUT, LOOKS_UP, SPLITS, TURNS};
use super::{CALL, COMMENT, SWITCH, mode_for};
use crate::files::{self, Folder};
use crate::orbit_data;
use crate::records::FileWish;
use crate::screen::mhz;
use crate::station::*;
use crate::tablet::quick_log;
use crate::words::t;

/// Where the station of one's own spot listens.
pub const QSX: &str = "Spotted station listens on";
/// What one tells the others about a station in a park.
pub const PARK_COMMENT: &str = "Comment for the park spot";
/// What is only typed for a moment.
pub const TYPED: [&str; 2] = [QSX, PARK_COMMENT];

/// So long after a spot was chosen a contact with the station gets its reference, in seconds.
const CARRIED: f64 = 3.0 * 3600.0;

pub const HELP: &[(&str, &str)] = &[
    (
        "Earlier spots",
        "Where and when this station was spotted before, as far as the app has it, and what the cluster still knows.",
    ),
    (
        QSX,
        "Only if the station listens on another frequency. Type it in MHz or kHz, or as it calls: up 2.",
    ),
    (
        "Spot in the park again",
        "Tells everybody who watches Parks on the Air that this station is still there. Only for one that you hear.",
    ),
    (
        PARK_COMMENT,
        "A few words for the others, such as your report or where you are.",
    ),
];

/// What the menu of a spot offers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    Listen,
    Log,
    LookUp,
    Page,
    Turn,
    Keep,
    Earlier,
    Send,
    Park,
    Copy,
    Raw,
    LeaveOut,
    LeaveOutSpotter,
    Remove,
}

impl Deed {
    const ALL: [Deed; 14] = [
        Deed::Listen,
        Deed::Log,
        Deed::LookUp,
        Deed::Page,
        Deed::Turn,
        Deed::Keep,
        Deed::Earlier,
        Deed::Send,
        Deed::Park,
        Deed::Copy,
        Deed::Raw,
        Deed::LeaveOut,
        Deed::LeaveOutSpotter,
        Deed::Remove,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Deed::Listen => "Listen there",
            Deed::Log => "Log it",
            Deed::LookUp => "Look up",
            Deed::Page => "QRZ.com page",
            Deed::Turn => "Turn the antenna",
            Deed::Keep => "Add for satellites",
            Deed::Earlier => "Earlier spots",
            Deed::Send => "Send this spot on",
            Deed::Park => "Spot in the park again",
            Deed::Copy => "Copy line",
            Deed::Raw => "Copy raw spot",
            Deed::LeaveOut => "Leave out this callsign",
            Deed::LeaveOutSpotter => "Leave out this spotter",
            Deed::Remove => "Remove from the list",
        }
    }
}

/// A part of the screen that has a sheet on a large screen and a page on a phone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SpotPart {
    Filters,
    Columns,
    Earlier,
    Park,
    Send,
    /// The chosen spot with everything that can be done with it.
    Chosen,
}

/// The files of this screen that a person can choose.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SpotFile {
    /// The spots in the list, as a table for other programs.
    List,
    SaveFilters,
    LoadFilters,
}

#[derive(Default)]
pub struct Deeds {
    /// What a contact with this callsign gets from its spot: the reference, and until when.
    carried: Option<(String, Program, String, f64)>,
    /// Split was turned on for a spot.
    split: bool,
    /// The station whose earlier spots are shown.
    pub earlier: Option<String>,
    /// The station that is to be spotted in its park again.
    pub park: Option<Spot>,
    asked: Option<Answer<Result<(), String>>>,
    /// What was written into the callsign of the own spot, unless a person typed it.
    filled: String,
}

/// The callsign without what stands in front of it or behind it, as in DL/Q1ABC/P.
fn home_call(call: &str) -> &str {
    let has = |part: &&str| part.chars().any(|c| c.is_ascii_digit());
    let parts = call.split('/').filter(has);
    parts.max_by_key(|p| p.len()).unwrap_or(call)
}

/// Where a station listens, as somebody typed it: a frequency or "up 2".
fn typed_qsx(text: &str, hz: f64, mode: &str) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let number = text.replace(',', ".").parse::<f64>().ok();
    let found = match number {
        // MHz have few digits before the point.
        Some(n) if n > 0.0 && n < 1000.0 && hz >= 1000e3 => Some(n * 1e6),
        Some(n) if n > 0.0 && n.is_finite() => Some(n * 1e3),
        Some(_) => None,
        None => qsx_in(text, hz, mode),
    };
    let wrong = format!("\"{text}\" is no frequency. Write it like this: up 2, or 14.030");
    found.map(|q| Some(q.round())).ok_or(wrong)
}

/// Asks Parks on the Air to take a spot.
fn post(address: &str, body: &str) -> Result<(), String> {
    let mut answer = orbit_data::agent()
        .post(address)
        .config()
        .http_status_as_error(false)
        .build()
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| e.to_string())?;
    let status = answer.status().as_u16();
    let text = answer.body_mut().read_to_string().unwrap_or_default();
    match status {
        200 => web::read_pota_spot(&text),
        _ => Err(match web::read_pota_spot(&text) {
            Err(why) => format!("error {status}, {why}"),
            Ok(()) => format!("error {status}"),
        }),
    }
}

/// A value in a file with commas between the values.
fn quoted(text: &str) -> String {
    // A sheet of a spreadsheet would take it for a formula.
    let text = match text.starts_with(['=', '+', '@']) {
        true => format!("'{text}"),
        false => text.to_string(),
    };
    match text.contains([',', '"', '\n', ';']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

impl Station {
    /// Opens the own filters or the look of the list, where the list is.
    pub fn open_around_list(&mut self, part: SpotPart) {
        self.show(Screen::Spots);
        self.open_spot_part(part);
    }

    /// What can be done with a spot now.
    pub fn spot_deeds(&self, spot: &Spot) -> Vec<Deed> {
        let there = |deed: &Deed| match deed {
            Deed::Turn => self.is_on(crate::rotor::SWITCH),
            Deed::Park => matches!(spot.reference, Some((Program::Pota, _))),
            Deed::Raw => !spot.raw.is_empty(),
            Deed::LeaveOutSpotter => !spot.spotter.is_empty(),
            _ => true,
        };
        Deed::ALL.into_iter().filter(there).collect()
    }

    pub fn do_deed(&mut self, deed: Deed, spot: &Spot) {
        self.cluster.list.menu = None;
        match deed {
            Deed::Listen => self.listen_to_spot(spot),
            Deed::Log => self.log_spot(spot),
            Deed::LookUp => self.look_up_spot(spot),
            Deed::Page => {
                let page = format!("https://www.qrz.com/db/{}", home_call(&spot.call));
                self.shared.open = Some(page);
            }
            Deed::Turn => {
                let done = self.turn_to_spot(spot);
                self.or_say(done);
            }
            Deed::Earlier => self.show_earlier(spot),
            Deed::Send => {
                self.fill_own_spot(Some(spot));
                self.open_spot_part(SpotPart::Send);
            }
            Deed::Park => self.ask_for_park(spot),
            Deed::Copy => {
                self.copy = Some(self.spot_as_text(spot));
                self.say("The line is copied");
            }
            Deed::Raw => {
                self.copy = Some(spot.raw.clone());
                self.say("The line of the cluster is copied");
            }
            Deed::Keep => self.add_station_of_spot(spot),
            Deed::LeaveOut => self.leave_out(&spot.call),
            Deed::LeaveOutSpotter => self.leave_out(spot.spotter.split('-').next().unwrap_or("")),
            Deed::Remove => _ = self.cluster.spots.remove(&spot.call, spot.frequency),
        }
    }

    /// A spot was pressed so many times in a row.
    pub fn press_spot(&mut self, spot: &Spot, clicks: usize) {
        self.choose_spot(spot);
        self.look_up_beside(&spot.call);
        if self.option(CLICK) == LOOKS_UP && clicks < 2 {
            return self.look_up_spot(spot);
        }
        self.listen_to_spot(spot);
    }

    fn listen_to_spot(&mut self, spot: &Spot) {
        self.choose_spot(spot);
        match self.phone.on {
            true => {
                self.show(Screen::Receive);
                self.take_spot(spot);
            }
            false => self.hear_spot(spot),
        }
    }

    /// Shows who that is, without touching the line of the logbook.
    fn look_up_spot(&mut self, spot: &Spot) {
        self.choose_spot(spot);
        let done = self.look_up(&spot.call);
        self.or_say(done);
        if self.phone.on {
            self.open_spot_part(SpotPart::Chosen);
        }
    }

    /// Begins a contact with a station, on the frequency where it was spotted.
    fn log_spot(&mut self, spot: &Spot) {
        self.carry(spot);
        if !self.tablet.on {
            // Its form takes frequency and mode of the receiver.
            self.show(Screen::Receive);
            self.take_spot(spot);
            self.show_with_receiver(Screen::Logbook);
            self.texts.insert("Call", spot.call.clone());
            return self.edit("Call");
        }
        self.show_with_receiver(Screen::Logbook);
        let there = self.text(quick_log::LINE).trim();
        if !there.is_empty() && !there.eq_ignore_ascii_case(&spot.call) {
            return self.say("Finish the contact in the line first");
        }
        self.texts
            .insert(quick_log::LINE, format!("{} ", spot.call));
        self.set_quick_place(spot.frequency, mode_for(spot).label());
        self.edit(quick_log::LINE);
    }

    fn leave_out(&mut self, call: &str) {
        if call.is_empty() {
            return;
        }
        let before = self.text(LEFT_OUT).trim().trim_end_matches(',');
        let all = match before.is_empty() {
            true => call.to_string(),
            false => format!("{before}, {call}"),
        };
        self.texts.insert(LEFT_OUT, all);
        self.unsaved = true;
        self.say(format!("{call} is left out now"));
    }

    /// Asks the cluster for what it knows of a station. The answer comes into the list.
    fn show_earlier(&mut self, spot: &Spot) {
        self.cluster.list.deeds.earlier = Some(spot.call.clone());
        if let Ok(node) = self.talking_node() {
            // While it is not connected the own ones are shown at least.
            let _ = node.send(&format!("sh/dx {}", spot.call));
        }
        self.open_spot_part(SpotPart::Earlier);
    }

    // What goes along with a click

    /// Does what was chosen to happen with every spot. Returns whether a transceiver was tuned although the app has no
    /// receiver, and what else there is to say.
    pub(super) fn go_with_spot(&mut self, spot: &Spot) -> (bool, String) {
        self.carry(spot);
        let mut words = String::new();
        if let Some((_, reference)) = &spot.reference {
            words += &format!(", {reference}");
        }
        let alone = self.receiver().is_none() && self.has_transceiver();
        if alone {
            let mode = (!self.is_on(KEEP_MODE)).then(|| mode_for(spot));
            let done = self.set_transceiver(Some(spot.frequency), mode);
            self.or_say(done);
        }
        match self.split_for(spot) {
            Ok(Some(hz)) => words += &format!(", sending on {} MHz", mhz(hz)),
            Ok(None) => {}
            Err(why) => words += &format!(", without split: {why}"),
        }
        if self.is_on(TURNS)
            && self.may_turn()
            && let Err(why) = self.turn_to_spot(spot)
        {
            words += &format!(", the antenna stays: {why}");
        }
        (alone, words)
    }

    /// Lets the transceiver send where a station listens, and ends that for the next one.
    fn split_for(&mut self, spot: &Spot) -> Result<Option<f64>, String> {
        if !self.has_transceiver() {
            self.cluster.list.deeds.split = false;
            return Ok(None);
        }
        let Some(qsx) = spot.qsx.filter(|_| self.is_on(SPLITS)) else {
            if std::mem::take(&mut self.cluster.list.deeds.split) {
                self.set_transceiver_control("split", 0.0)?;
            }
            return Ok(None);
        };
        // Its own frequency belongs to it, whether or not the transceiver follows the receiver.
        let mode = (!self.is_on(KEEP_MODE)).then(|| mode_for(spot));
        self.set_transceiver(Some(spot.frequency), mode)?;
        self.set_transceiver_control("b", qsx)?;
        self.set_transceiver_control("split", 1.0)?;
        self.cluster.list.deeds.split = true;
        Ok(Some(qsx))
    }

    /// The reference of a spot waits for the contact.
    fn carry(&mut self, spot: &Spot) {
        let reference = spot.reference.clone();
        let carried = reference.map(|(p, name)| (spot.call.clone(), p, name, now() + CARRIED));
        self.cluster.list.deeds.carried = carried;
    }

    /// Gives a new contact the park, summit or island of the spot it came from.
    pub fn refer_to_spot(&self, id: &str, entry: &mut Entry) {
        let Some((call, program, name, until)) = &self.cluster.list.deeds.carried else {
            return;
        };
        let field = match program {
            Program::Pota => "POTA_REF",
            Program::Sota => "SOTA_REF",
            Program::Iota => "IOTA",
            Program::Wwff => "WWFF_REF",
        };
        let same = entry.get("CALL").eq_ignore_ascii_case(call) && entry.get(field).is_empty();
        // Nobody means the spot of today with a contact of last year.
        let begun = until - CARRIED;
        let days = [begun, now()].map(date_at);
        let recent = now() < *until && days.iter().any(|d| *d == entry.date());
        if same && recent && self.entry(id).is_none() {
            entry.set(field, name);
        }
    }

    // Spots of one's own

    /// The callsign in the line of the logbook, or in its form.
    fn call_in_log(&self) -> Option<String> {
        let form = self.text("Call").trim().to_uppercase();
        let line = || {
            let line = capital_calls(self.text(quick_log::LINE));
            let mut words = line.split([' ', ',']).map(str::to_string);
            words.find(|w| crate::lookup::is_call(w))
        };
        Some(form)
            .filter(|c| crate::lookup::is_call(c))
            .or_else(line)
    }

    /// Fills in the callsign for a spot of one's own, never over what a person typed.
    pub fn fill_own_spot(&mut self, spot: Option<&Spot>) {
        let (qsx, chosen) = match spot {
            Some(spot) => (spot.qsx, Some(spot.call.clone())),
            None => {
                let on_list = self.screen == Screen::Spots;
                let chosen = self.chosen_spot().filter(|_| on_list).cloned();
                match self.call_in_log() {
                    Some(call) => (None, Some(call)),
                    None => (chosen.as_ref().and_then(|c| c.qsx), chosen.map(|c| c.call)),
                }
            }
        };
        let typed = self.text(CALL).trim();
        let by_hand = !typed.is_empty() && typed != self.cluster.list.deeds.filled;
        if let Some(call) = chosen.filter(|_| spot.is_some() || !by_hand) {
            self.texts.insert(CALL, call.clone());
            let listens = qsx.map_or(String::new(), |q| format!("{:.4}", q / 1e6));
            self.texts.insert(QSX, listens);
            self.cluster.list.deeds.filled = call;
        }
    }

    /// Tells the others about a station that may listen somewhere else.
    pub fn send_split_spot(
        &mut self,
        hz: Option<f64>,
        qsx: Option<f64>,
        call: &str,
        comment: &str,
    ) -> Result<String, String> {
        let hz = hz.or_else(|| self.heard_at());
        let hz = hz.ok_or("There is no receiver whose frequency could be sent")?;
        let node = self.talking_node()?;
        node.spot_split(hz, qsx, call, comment)?;
        let call = call.trim().to_uppercase();
        Ok(format!("Spot sent: {call} on {} MHz", mhz(hz)))
    }

    /// Where the receiver of the Listen screen is, or the transceiver if there is none.
    pub fn heard_at(&self) -> Option<f64> {
        let on = crate::choice::At::On(Screen::Receive);
        let tuned = self.seen_at(on, |s| Some(s.on_air(s.receiver()?)));
        let there = self
            .transceiver
            .status
            .frequency
            .filter(|_| self.has_transceiver());
        tuned.or(there)
    }

    pub fn send_typed_spot(&mut self) {
        let text = |name| self.text(name).to_string();
        let (call, comment, listens) = (text(CALL), text(COMMENT), text(QSX));
        let hz = self.heard_at();
        let qsx = typed_qsx(&listens, hz.unwrap_or_default(), "");
        match qsx.and_then(|qsx| self.send_split_spot(hz, qsx, &call, &comment)) {
            Ok(done) => {
                for name in [CALL, COMMENT, QSX] {
                    self.texts.insert(name, String::new());
                }
                self.say(done);
            }
            Err(e) => self.say(e),
        }
    }

    /// Whether an own spot could be sent now, in words.
    pub fn may_spot_words(&self) -> String {
        match self.is_on(SWITCH) {
            true => self.cluster_words().0,
            false => "Turn on the DX cluster first".into(),
        }
    }

    // Parks on the Air

    fn ask_for_park(&mut self, spot: &Spot) {
        let mut spot = spot.clone();
        spot.spotter = home_call(&self.text("Callsign").trim().to_uppercase()).into();
        self.cluster.list.deeds.park = Some(spot);
        self.texts.insert(PARK_COMMENT, String::new());
        self.open_spot_part(SpotPart::Park);
    }

    /// The spot for Parks on the Air as it would be sent.
    pub fn park_spot(&self) -> Option<Spot> {
        let spot = self.cluster.list.deeds.park.clone()?;
        Some(Spot {
            comment: self.text(PARK_COMMENT).trim().into(),
            ..spot
        })
    }

    /// Sends it. The answer is told as soon as it comes.
    pub fn send_to_park(&mut self) -> Result<(), String> {
        if self.cluster.list.deeds.asked.is_some() {
            return Err("The spot is on its way".into());
        }
        let spot = self.park_spot().ok_or("Choose a spot first")?;
        let body = web::pota_spot(&spot)?;
        let address = web::pota_spot_address(&self.cluster.servers.pota);
        let (sender, answer) = channel();
        std::thread::spawn(move || {
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(post(&address, &body));
        });
        self.cluster.list.deeds.asked = Some(answer);
        Ok(())
    }

    /// Spots a station in its park again without asking, for a program that was told to.
    pub fn send_to_park_as(&mut self, spot: &Spot, comment: &str) -> Result<(), String> {
        let mut spot = spot.clone();
        spot.spotter = home_call(&self.text("Callsign").trim().to_uppercase()).into();
        self.cluster.list.deeds.park = Some(spot);
        self.texts.insert(PARK_COMMENT, comment.into());
        self.send_to_park()
    }

    pub fn is_sending_to_park(&self) -> bool {
        self.cluster.list.deeds.asked.is_some()
    }

    pub(super) fn follow_deeds(&mut self) {
        let deeds = &mut self.cluster.list.deeds;
        let Some(asked) = &deeds.asked else { return };
        let answer = match asked.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the question broke off".into()),
            Ok(answer) => answer,
        };
        deeds.asked = None;
        let call = deeds.park.as_ref().map_or("", |s| &s.call).to_string();
        let result = match answer {
            Ok(()) => Ok(format!("Parks on the Air has the spot of {call}")),
            Err(e) => Err(format!("Parks on the Air did not take the spot: {e}")),
        };
        if self.tell(result) {
            self.cluster.list.deeds.park = None;
            self.close_park();
        }
    }

    // The list for others

    fn spot_as_text(&self, spot: &Spot) -> String {
        let row = super::list::Row {
            facts: self.facts(spot),
            worked: self.worked(spot),
            way: self.way_to_spot(spot),
            spot: spot.clone(),
        };
        self.table_line_of(&row, now())
    }

    /// The columns of a phone leave out what stands elsewhere on its lines.
    fn columns_to_write(&self) -> Vec<super::list::Column> {
        use super::list::Column::{Call, Mhz, Utc};
        let shown = self.spot_columns().into_iter().map(|c| c.0);
        let shown: Vec<_> = shown.collect();
        // The age says nothing in a file that is read tomorrow.
        let least = [Utc, Mhz, Call].into_iter();
        let least = least.filter(|c| !shown.contains(c));
        least.chain(shown.clone()).collect()
    }

    fn table_line_of(&self, row: &super::list::Row, now: f64) -> String {
        let columns = self.columns_to_write().into_iter();
        let cells = columns.map(|c| self.spot_text(c, row, now));
        let cells = cells.map(|c| c.replace(['\t', '\n'], " "));
        cells.collect::<Vec<_>>().join("\t")
    }

    /// The whole list as text, with tabs between the columns.
    pub fn spots_as_text(&self) -> String {
        let now = now();
        let names = self.columns_to_write().into_iter();
        let head: Vec<_> = names.map(|c| t(c.name()).to_string()).collect();
        let rows = self.spot_rows();
        let lines = rows.iter().map(|r| self.table_line_of(r, now));
        std::iter::once(head.join("\t"))
            .chain(lines)
            .map(|line| line + "\n")
            .collect()
    }

    /// The same with commas, for a spreadsheet.
    pub fn spots_as_table(&self) -> String {
        let line = |line: &str| line.split('\t').map(quoted).collect::<Vec<_>>().join(",");
        let text = self.spots_as_text();
        text.lines().map(|l| line(l) + "\r\n").collect()
    }

    pub fn copy_spots(&mut self) {
        let count = self.spot_rows().len();
        self.copy = Some(self.spots_as_text());
        self.say(format!("{count} spots are copied"));
    }

    // Files

    pub fn spot_file_name(&self, file: SpotFile) -> String {
        match file {
            SpotFile::List => {
                let time = clock()[..5].replace(':', "");
                format!("Spots {} {time}.csv", date())
            }
            _ => "Spot filters.toml".into(),
        }
    }

    /// Writes the file; one of the list whose name ends with txt becomes plain text.
    pub fn write_spot_file(&mut self, file: SpotFile, path: &Path) -> Result<String, String> {
        let plain = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
        let text = match file {
            SpotFile::List if plain => self.spots_as_text(),
            SpotFile::List => self.spots_as_table(),
            _ => self.filters_as_text(),
        };
        perfect_sdr_logbook::write_safely(path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        let path = path.display();
        Ok(match file {
            SpotFile::List => format!("{} spots saved in {path}", self.spot_rows().len()),
            _ => format!(
                "{} filters saved in {path}",
                self.cluster.kept.filters.len()
            ),
        })
    }

    /// Reads own filters from a file and adds them.
    pub fn read_spot_file(&mut self, path: &Path) -> Result<String, String> {
        /// More than anybody writes by hand.
        const LARGEST: u64 = 4 << 20;
        let wrong = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        let data = std::fs::metadata(path).map_err(wrong)?;
        if !data.is_file() || data.len() > LARGEST {
            return Err(format!("{} is no file with filters", path.display()));
        }
        let text = std::fs::read(path).map_err(wrong)?;
        let Loaded { count, problems } = self.load_filters(&String::from_utf8_lossy(&text));
        let problems = problems.join(". ");
        match (count, problems.is_empty()) {
            (0, true) => Err("There is no filter in this file".into()),
            (0, false) => Err(problems),
            (_, true) => Ok(format!("{count} filters added")),
            _ => Ok(format!("{count} filters added. {problems}")),
        }
    }

    /// Lets the person choose the file.
    #[cfg(not(target_os = "ios"))]
    pub fn choose_spot_file(&mut self, file: SpotFile, cx: &mut Context<Self>) {
        let folder = files::folder(Folder::Documents).unwrap_or_default();
        let name = self.spot_file_name(file);
        if file == SpotFile::LoadFilters {
            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(t("Load filters")),
            });
            cx.spawn(async move |this, cx| {
                let chosen = paths.await;
                let _ = this.update(cx, |this, cx| {
                    let result = match chosen {
                        Ok(Ok(Some(paths))) => match paths.first() {
                            Some(path) => this.read_spot_file(path),
                            None => return,
                        },
                        Ok(Err(e)) => Err(format!("No window to choose a file: {e}")),
                        _ => return,
                    };
                    this.tell(result);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        // The window of the desktop starts in a folder that exists.
        let _ = std::fs::create_dir_all(&folder);
        let path = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let chosen = path.await;
            let _ = this.update(cx, |this, cx| {
                let result = match chosen {
                    Ok(Ok(Some(path))) => this.write_spot_file(file, &path),
                    // Without such a window the file goes where the backups are.
                    Ok(Err(_)) => this.save_spot_file(file),
                    _ => return,
                };
                this.tell(result);
                cx.notify();
            });
        })
        .detach();
    }

    /// Writes the file into the documents folder.
    pub fn save_spot_file(&mut self, file: SpotFile) -> Result<String, String> {
        let folder = files::folder(Folder::Documents)?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let name = self.spot_file_name(file);
        let (name, ending) = name.rsplit_once('.').unwrap_or((&name, "txt"));
        let path = files::free(&folder, &files::clean(name), ending);
        self.write_spot_file(file, &path)
    }

    pub fn wish_spot_file(&mut self, file: SpotFile) {
        self.file_wish = Some(FileWish::Spots(file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_callsign_for_a_page() {
        for (call, home) in [
            ("Q1ABC", "Q1ABC"),
            ("DL/Q1ABC/P", "Q1ABC"),
            ("Q1ABC/9", "Q1ABC"),
            ("Q1ABC/QRP", "Q1ABC"),
        ] {
            assert_eq!(home_call(call), home);
        }
    }

    #[test]
    fn understands_where_a_station_listens() {
        let read = |text: &str| typed_qsx(text, 14.025e6, "CW");
        assert_eq!(read(" "), Ok(None));
        for text in ["14.027", "14027", "14,027", "up 2"] {
            assert_eq!(read(text), Ok(Some(14.027e6)), "{text}");
        }
        for text in ["loud", "-3", "0", "nan"] {
            assert!(read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_table_can_have_any_comment() {
        assert_eq!(quoted("loud"), "loud");
        assert_eq!(quoted("up 2, \"loud\""), "\"up 2, \"\"loud\"\"\"");
        assert_eq!(quoted("=1+1"), "'=1+1");
    }
}
