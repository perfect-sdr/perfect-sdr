// SPDX-License-Identifier: MPL-2.0

//! The contact that is made in a digital mode or in Morse code: its fields beside the text, what a received word fills
//! in, and how the logbook gets it.

use gpui::{Context, Div, Keystroke, div, px, rgb};
use perfect_sdr_logbook::{Contact as Entry, band_of, fields};
use perfect_sdr_orbit::Location;
use serde_json::{Map, Value, json};

use super::kit::small_chip;
use super::parts::Page;
use super::words::{Field, guess, tidy};
use crate::choice::At;
use crate::log_tools::{CONTEST, RUNS};
use crate::logbook::distance;
use crate::lookup::is_call;
use crate::reader;
use crate::rotor::bearing;
use crate::screen::mhz;
use crate::station::*;
use crate::tablet::quick_log::{self, usual_report};
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

// What the form of the logbook has no fields for. The others are "Call", "Sent", "Received", "Name", "Grid" and
// "Comment", which it shares with this one.

pub const BEGAN: &str = "Contact began";
pub const ENDED: &str = "Contact ended";
pub const QTH: &str = "QTH of the contact";
pub const STATE: &str = "State of the contact";
pub const COUNTRY: &str = "Country of the contact";
pub const NUMBER_SENT: &str = "Number sent";
pub const NUMBER_HEARD: &str = "Number received";
pub const EXCHANGE_SENT: &str = "Exchange of the contact";
pub const EXCHANGE_HEARD: &str = "Exchange received";

/// They are for one contact only and are empty after a start.
pub const TYPED: [&str; 9] = [
    BEGAN,
    ENDED,
    QTH,
    STATE,
    COUNTRY,
    NUMBER_SENT,
    NUMBER_HEARD,
    EXCHANGE_SENT,
    EXCHANGE_HEARD,
];

/// The way of the Tab key through all fields.
const ORDER: [&str; 15] = [
    "Call",
    "Name",
    "Sent",
    "Received",
    QTH,
    "Grid",
    STATE,
    COUNTRY,
    NUMBER_SENT,
    NUMBER_HEARD,
    EXCHANGE_SENT,
    EXCHANGE_HEARD,
    "Comment",
    BEGAN,
    ENDED,
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Contact on Digital",
        "What the logbook gets with Log. Choose words in the received text to fill the fields. The callsign is looked up, and frequency and mode are those of the receiver and of the digital mode, such as PSK31. Enter in a field saves the contact too.",
    ),
    (
        BEGAN,
        "When the contact began, in UTC, such as 21:47. It is filled in as soon as there is a callsign. Now takes this moment.",
    ),
    (
        ENDED,
        "When the contact ended, in UTC. Empty means the moment at which it is saved.",
    ),
    (QTH, "The town of the other station."),
    (
        STATE,
        "The state, province or region of the other station, as awards count it, such as TX.",
    ),
    (
        COUNTRY,
        "Empty means the country that belongs to the callsign.",
    ),
    (
        NUMBER_SENT,
        "The number you sent. While a contest is running, empty means the next one.",
    ),
    (NUMBER_HEARD, "The number the other station sent."),
    (
        EXCHANGE_SENT,
        "What you sent in the contest behind the report. While a contest is running, empty means what is set for it.",
    ),
    (
        EXCHANGE_HEARD,
        "What the other station sent behind the report, such as a zone or a state.",
    ),
];

/// Everything the form of the logbook cannot take, as the logbook gets it. This is the only place that knows the names of
/// the fields there.
#[derive(Debug, Default, PartialEq)]
struct More {
    began: Option<(String, String)>,
    ended: Option<(String, String)>,
    qth: String,
    state: String,
    country: String,
    number_sent: String,
    number_heard: String,
    exchange_sent: String,
    exchange_heard: String,
    contest: String,
}

impl More {
    fn fields(self) -> Vec<(&'static str, String)> {
        let ((began_on, began), (ended_on, ended)) = (
            self.began.unwrap_or_default(),
            self.ended.unwrap_or_default(),
        );
        let all = [
            ("QSO_DATE", began_on),
            ("TIME_ON", began),
            ("QSO_DATE_OFF", ended_on),
            ("TIME_OFF", ended),
            ("QTH", self.qth),
            ("STATE", self.state),
            ("COUNTRY", self.country),
            ("STX", self.number_sent),
            ("SRX", self.number_heard),
            ("STX_STRING", self.exchange_sent),
            ("SRX_STRING", self.exchange_heard),
            ("CONTEST_ID", self.contest),
        ];
        all.into_iter().filter(|f| !f.1.is_empty()).collect()
    }
}

#[derive(Default)]
pub struct Making {
    /// What goes into the contact that is being saved right now.
    more: Vec<(&'static str, String)>,
    /// The beginning was noted by itself, for this callsign.
    noted: Option<String>,
}

/// The name of a mode in ADIF 3.1.6, <https://www.adif.org/316/ADIF_316.htm#Mode_Enumeration>, as exact as it knows it.
/// `Contact::set_mode` finds the general mode of a submode.
pub fn adif_mode(label: &str) -> String {
    let whole = label.trim().to_uppercase();
    // A mode that is upside down is still the same.
    let name = whole.trim_end_matches(" LSB").trim_end_matches(" USB");
    let is_known = |name: &str| fields::mode_of(name).is_some();
    let (family, rest) = name.split_once(' ').unwrap_or((name, ""));
    let joined = |start: &str| format!("{start}{rest}");
    let (exact, general) = match family {
        "CW" | "MORSE" => return "CW".into(),
        _ if family.starts_with("RTTYM") => return "RTTYM".into(),
        "RTTY" => return "RTTY".into(),
        "PACKET" => return "PKT".into(),
        "DOMINOEX" => (joined("DOM"), "DOMINO"),
        "THROB" => (joined("THROB"), "THRB"),
        "THROBX" => (joined("THRBX"), "THRB"),
        "CONTESTIA" => return "CONTESTI".into(),
        "THOR" => (joined("THOR"), "THOR"),
        "FELD" if rest.contains("X5") => ("HELLX5".into(), "HELL"),
        "FELD" if rest.contains("X9") => ("HELLX9".into(), "HELL"),
        "SLOW" => ("SLOWHELL".into(), "HELL"),
        "HELL" => (joined("HELL"), "HELL"),
        "FSK" => (name.replace("FSK HELL ", "FSKH"), "HELL"),
        "FELD" => return "HELL".into(),
        "OLIVIA" => (name.into(), "OLIVIA"),
        _ if family.starts_with("MT63") => return "MT63".into(),
        _ if family.starts_with("FSQ") => return "FSQCALL".into(),
        _ if family.starts_with("MFSK") => (family.into(), "MFSK"),
        _ if family.contains("PSK") => (name.into(), "PSK"),
        _ => return name.into(),
    };
    match is_known(&exact) {
        true => exact,
        false => general.into(),
    }
}

/// A time as people type it, such as 21:47, 2147 or 21:47:30, as ADIF has it.
fn typed_time(text: &str) -> Result<String, String> {
    let mut entry = Entry::default();
    entry.set_time(text.trim())?;
    Ok(entry.get("TIME_ON").to_string())
}

/// Date and time of a moment of the last 24 hours. A time later than now was yesterday.
fn moment(time: &str, now: f64) -> (String, String) {
    let clock = clock_at(now).replace(':', "");
    let is_late = time > &clock[..time.len().min(6)];
    let day = if is_late { now - 86_400.0 } else { now };
    (date_at(day).replace('-', ""), time.into())
}

/// The end of a contact that began then. An end typed a little ahead of the clock looks like yesterday's to [`moment`]
/// and would lie before the beginning: it is of today.
fn end_after(
    began: Option<&(String, String)>,
    ended: (String, String),
    now: f64,
) -> (String, String) {
    let at = |m: &(String, String)| (m.0.clone(), format!("{:0<6}", m.1));
    match began {
        Some(began) if at(&ended) < at(began) => (date_at(now).replace('-', ""), ended.1),
        _ => ended,
    }
}

fn field_name(field: Field) -> &'static str {
    match field {
        Field::Call => "Call",
        Field::Name => "Name",
        Field::Qth => QTH,
        Field::Locator => "Grid",
        Field::Received => "Received",
        Field::Serial => NUMBER_HEARD,
        Field::Exchange => EXCHANGE_HEARD,
        Field::State => STATE,
        Field::Remark => "Comment",
    }
}

impl Station {
    /// The mode of a contact with this receiver, as the logbook calls it: the digital mode if data is read there.
    pub fn logged_mode(&self, rx: &Receiver) -> String {
        let place = self.receivers.get(self.selected_on(self.digital_place()));
        let is_read = self.reads_digital() && place.is_some_and(|r| r.id == rx.id);
        match rx.mode {
            Mode::Cw => "CW".into(),
            _ if is_read => adif_mode(self.option(super::MODE)),
            mode => mode.label().into(),
        }
    }

    /// Frequency on the air and mode, as the logbook calls it, of a contact on the Digital screen.
    pub fn digital_contact_place(&self) -> Option<(f64, String)> {
        let rx = self.receivers.get(self.selected_on(self.digital_place()))?;
        Some((self.on_air(rx), self.logged_mode(rx)))
    }

    /// Writes a received word into the contact that is being entered. A callsign is looked up. Everything that fills in
    /// what was received goes through here.
    pub fn take_word(&mut self, field: Field, word: &str) {
        let word = tidy(field, word);
        if word.is_empty() {
            return;
        }
        self.editing = None;
        // Beside the Listen screen the contact is one line.
        if !self.digital.on_own_screen && !phone() {
            return self.take_into_line(field, &word);
        }
        let name = field_name(field);
        if field == Field::Call {
            // What was filled in belongs to somebody else.
            let before = self.text(name).trim().to_uppercase();
            if self.changing.is_some() || !before.is_empty() && before != word {
                self.clear_digital_contact();
            }
        }
        let text = self.texts.entry(name).or_default();
        match field {
            // Several words one after another make a sentence.
            Field::Remark | Field::Exchange if !text.trim().is_empty() => {
                *text = format!("{} {word}", text.trim());
            }
            _ => *text = word,
        }
        self.follow_digital_contact();
    }

    fn take_into_line(&mut self, field: Field, word: &str) {
        let usual = self.quick_place().map_or("599", |p| usual_report(&p.1));
        let before = self.text(quick_log::LINE).trim().to_string();
        let line = match field {
            Field::Call => word.to_string(),
            // The first report in the line is the one that was sent.
            Field::Received if self.quick_line().sent.is_empty() => {
                format!("{before} {usual} {word}")
            }
            _ => format!("{before} {word}"),
        };
        self.texts
            .insert(quick_log::LINE, format!("{} ", line.trim_start()));
        self.quick_began();
    }

    /// Keeps up what belongs to the contact by itself: its beginning, and the reports that are usual in the mode.
    pub(super) fn follow_digital_contact(&mut self) {
        if !self.digital.on_own_screen || self.changing.is_some() {
            return;
        }
        let call = self.text("Call").trim().to_uppercase();
        let making = &mut self.digital.making;
        if making
            .noted
            .as_ref()
            .is_some_and(|c| c.is_empty() != call.is_empty())
            || making.noted.is_none()
        {
            // Only the beginning that nobody typed goes with the callsign.
            let was_noted = making.noted.as_ref().is_some_and(|c| !c.is_empty());
            making.noted = Some(call.clone());
            match call.is_empty() {
                true if was_noted => _ = self.texts.insert(BEGAN, String::new()),
                false if self.text(BEGAN).trim().is_empty() => {
                    self.texts.insert(BEGAN, clock()[..5].into());
                }
                _ => {}
            }
        }
        let shown = self.screen == Screen::Digital;
        if !shown && !call.is_empty() {
            return;
        }
        let usual = match self.digital_contact_place() {
            Some((_, mode)) if shown => usual_report(&mode),
            _ => "59",
        };
        for name in ["Sent", "Received"] {
            // Somebody who types a report means it.
            let is_usual = matches!(self.text(name), "59" | "599" | "595");
            if is_usual && self.text(name) != usual && self.editing != Some(name) {
                self.texts.insert(name, usual.into());
            }
        }
    }

    pub fn clear_digital_contact(&mut self) {
        self.clear_form();
        for name in TYPED {
            self.texts.insert(name, String::new());
        }
        self.digital.making = Making::default();
        self.follow_digital_contact();
    }

    /// What the form of the logbook has no field for.
    fn more_of_contact(&self) -> Result<More, String> {
        let text = |name: &str| self.text(name).trim().to_string();
        let number = |name: &str| match text(name) {
            t if t.bytes().all(|b| b.is_ascii_digit()) => Ok(t),
            t => Err(format!("{name}: \"{t}\" is no number")),
        };
        let time = |name: &str| match text(name) {
            t if t.is_empty() => Ok(None),
            t => typed_time(&t).map(|t| Some(moment(&t, now()))),
        };
        let ended = time(ENDED)?.unwrap_or_else(|| {
            let now = now();
            (
                date_at(now).replace('-', ""),
                clock_at(now).replace(':', ""),
            )
        });
        let began = time(BEGAN)?;
        let ended = end_after(began.as_ref(), ended, now());
        let mut more = More {
            began,
            ended: Some(ended),
            qth: text(QTH),
            state: text(STATE).to_uppercase(),
            country: text(COUNTRY),
            number_sent: number(NUMBER_SENT)?,
            number_heard: number(NUMBER_HEARD)?,
            exchange_sent: text(EXCHANGE_SENT).to_uppercase(),
            exchange_heard: text(EXCHANGE_HEARD).to_uppercase(),
            contest: String::new(),
        };
        if self.is_on(RUNS) {
            let mut entry = Entry::default();
            let next = self.in_contest(|s| s.next_number());
            let next = more.number_sent.parse().unwrap_or(next);
            let exchange = self.text(crate::log_tools::EXCHANGE);
            perfect_sdr_logbook::contest::send(&mut entry, exchange, next);
            let or = |typed: &mut String, usual: &str| {
                if typed.is_empty() {
                    *typed = usual.into();
                }
            };
            or(&mut more.number_sent, entry.get("STX"));
            or(&mut more.exchange_sent, entry.get("STX_STRING"));
            // The number is what was exchanged, if there is nothing else.
            let heard = more.number_heard.clone();
            or(&mut more.exchange_heard, &heard);
            more.contest = self.contest_id();
        }
        Ok(more)
    }

    /// Adds to a new contact what only the fields of the Digital screen know. The logbook calls it while it saves.
    pub fn hand_over_more(&mut self, entry: &mut Entry) {
        for (name, value) in std::mem::take(&mut self.digital.making.more) {
            entry.set(name, &value);
        }
    }

    /// Writes the contact into the logbook and says how it went.
    pub fn log_digital_contact(&mut self) {
        let call = self.text("Call").trim().to_uppercase();
        if call.is_empty() {
            return self.say("Type a callsign first");
        }
        if !is_call(&call) {
            return self.say(format!("{call} is no callsign"));
        }
        let more = match self.more_of_contact() {
            Ok(more) => more,
            Err(e) => return self.say(e),
        };
        // One that is only corrected has its own frequency and times.
        if self.changing.is_none() {
            self.digital.making.more = more.fields();
        }
        let typed = ["MHz", "Mode"].map(|name| (name, self.text(name).to_string()));
        let place = self.digital_contact_place();
        self.at(At::On(self.digital_place()), |s| {
            // The frequency that was typed for another radio does not count here.
            if s.changing.is_none()
                && s.types_frequency()
                && let Some((hz, mode)) = place
            {
                s.texts.insert("MHz", format!("{:.6}", hz / 1e6));
                s.texts.insert("Mode", mode);
            }
            s.log_contact();
        });
        self.digital.making.more.clear();
        self.texts.extend(typed);
        if self.text("Call").is_empty() {
            self.clear_digital_contact();
        }
    }

    /// Enter and Tab in the fields of the Digital screen. Says whether the key was for them.
    pub fn digital_contact_key(&mut self, field: &'static str, key: &Keystroke) -> bool {
        let place = ORDER.iter().position(|f| *f == field);
        let Some(place) = place.filter(|_| self.screen == Screen::Digital) else {
            return false;
        };
        match key.key.as_str() {
            "enter" => {
                self.editing = None;
                self.log_digital_contact();
            }
            "tab" => self.editing = reader::beside(&ORDER, place, key.modifiers.shift),
            _ => return false,
        }
        true
    }

    /// Begins or ends the contest in the logbook, whose numbers and exchange the fields then use.
    pub fn switch_digital_contest(&mut self) {
        let result = match self.is_on(RUNS) {
            true => self.stop_contest(),
            false => self.start_contest(),
        };
        self.tell(result);
    }

    fn note_moment(&mut self, name: &'static str) {
        self.texts.insert(name, clock()[..5].into());
    }

    /// Where the other station is: its locator, otherwise the place the callbook has or the middle of the country.
    fn place_of_contact(&self) -> Option<Location> {
        if let Some(place) = Location::from_grid(self.text("Grid").trim()) {
            return Some(place);
        }
        let call = self.text("Call").trim().to_uppercase();
        let countries = self.countries();
        let place = countries.find(&call)?;
        Some(Location {
            latitude: place.latitude,
            longitude: place.longitude,
            height: 0.0,
        })
    }

    pub fn turn_antenna_to_digital_contact(&mut self) -> Result<(), String> {
        let place = self.place_of_contact();
        let place = place.ok_or("Nobody knows where this station is")?;
        self.turn_antenna_to(&place)
    }

    /// Distance and direction to the locator, such as `1750 km, 311°`.
    fn way_to_them(&self) -> Option<String> {
        let home = self.sky.home()?;
        let grid = self.text("Grid").trim();
        let place = Location::from_grid(grid)?;
        let km = distance(grid, home)?;
        Some(format!("{km:.0} km, {:.0}°", bearing(&home, &place)))
    }

    /// What the logbook knows about a station: the bands on which it was worked.
    fn bands_with(&self, call: &str) -> Vec<String> {
        let mut bands: Vec<(f64, String)> = Vec::new();
        for contact in self.contacts.iter().filter(|c| c.call == call) {
            if !bands.iter().any(|b| b.1 == contact.band) {
                let mhz = contact.mhz.parse().unwrap_or(f64::MAX);
                bands.push((mhz, contact.band.clone()));
            }
        }
        bands.sort_by(|a, b| a.0.total_cmp(&b.0));
        bands.into_iter().map(|b| b.1).collect()
    }

    fn worked_words(&self, call: &str) -> String {
        let bands = self.bands_with(call);
        match bands.is_empty() {
            true => "First contact with this callsign".into(),
            false => format!("Worked on {}", raw(bands.join(", "))),
        }
    }

    /// What the tool `digital` does with the contact and the history, if it was asked for that.
    pub fn digital_log_command(
        &mut self,
        (word, field): (Option<String>, Option<String>),
        contact: Option<&str>,
        history: Option<&str>,
    ) -> Result<Option<Value>, String> {
        let is_asked = word.is_some() || contact.is_some() || history.is_some();
        if let Some(word) = word {
            let field = match field {
                Some(name) => {
                    Field::named(&name).ok_or(format!("Nobody knows the field {name}"))?
                }
                None => guess(&word).ok_or(format!("Say with take_as what \"{word}\" is"))?,
            };
            self.take_word(field, &word);
        }
        let mut done = json!({});
        match contact {
            None => {}
            Some("clear") => self.clear_digital_contact(),
            Some("log") => {
                self.log_digital_contact();
                let said = self.notice.as_ref().map(|n| n.0.clone());
                // The fields are empty once it is saved.
                if !self.text("Call").trim().is_empty() {
                    return Err(said.unwrap_or("The contact was not saved".into()));
                }
                done["said"] = said.into();
            }
            Some(_) => return Err("contact is log or clear".into()),
        }
        match history {
            None => {}
            Some("show") => {}
            Some("clear") => self.clear_digital_history(),
            Some("save") => done["file"] = json!(self.write_history()?),
            Some(_) => return Err("history is show, save or clear".into()),
        }
        if history.is_some() {
            done["history"] = self.history_json();
        }
        done["contact"] = self.digital_contact_json();
        Ok(is_asked.then_some(done))
    }

    /// For other programs: the fields that are filled in.
    pub fn digital_contact_json(&self) -> Value {
        let mut state = Map::new();
        for name in ORDER {
            let text = self.text(name).trim();
            if !text.is_empty() {
                state.insert(name.into(), text.into());
            }
        }
        let call = self.text("Call").trim().to_uppercase();
        if is_call(&call) {
            let marks = self.worked_word(&call);
            state.insert(
                "station".into(),
                json!({
                    "country": marks.country,
                    "continent": marks.continent,
                    "worked": marks.worked.label(),
                    "worked_on": self.bands_with(&call),
                    "way": self.way_to_them(),
                }),
            );
        }
        Value::Object(state)
    }

    /// A field with its name above it.
    fn contact_field(
        &self,
        label: &'static str,
        name: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let help = HELP.iter().any(|h| h.0 == name);
        let title = match help {
            true => self.label(label, name, cx),
            false => div().child(label),
        };
        column()
            .flex_1()
            .min_w_0()
            .gap(px(2.0))
            .child(
                title
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim))
                    .whitespace_nowrap(),
            )
            .child(self.field(name, empty, cx))
    }

    /// The same for a time, with the button that takes this moment.
    fn contact_time(
        &self,
        label: &'static str,
        name: &'static str,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .flex_1()
            .min_w_0()
            .items_end()
            .gap(px(tight(4.0)))
            .child(self.contact_field(label, name, "UTC", cx))
            .child(button(id, "Now", false).on_click(Self::act(cx, move |s| s.note_moment(name))))
    }

    /// The fields that every contact needs, in one line above the talk.
    pub fn contact_line(&self, cx: &mut Context<Self>) -> Div {
        let call = self.text("Call").trim().to_uppercase();
        let field =
            |name: &'static str, empty: &'static str, width: f32, cx: &mut Context<Self>| {
                div()
                    .flex_1()
                    .min_w(px(wide(width)))
                    .child(self.field(name, empty, cx))
            };
        let report = |name: &'static str, cx: &mut Context<Self>| {
            row()
                .flex_none()
                .gap(px(tight(4.0)))
                .child(dim(name).text_size(px(small())))
                .child(div().w(px(wide(50.0))).child(self.field(name, "", cx)))
        };
        let log = small_chip("log digital contact", "Log", false)
            .on_click(Self::act(cx, Self::log_digital_contact));
        let all = small_chip("all fields", "All fields", false);
        let known = self.who_words(&call);
        let known = (!known.is_empty()).then(|| {
            let color = self.worked_word(&call).worked.color();
            dim(known)
                .truncate()
                .text_size(px(small()))
                .text_color(rgb(color))
        });
        column()
            .flex_none()
            .gap(px(tight(4.0)))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(tight(6.0)))
                    .child(field("Call", "Callsign", 80.0, cx))
                    .child(field("Name", "Name", 70.0, cx))
                    // A phone has the others on their own page.
                    .when(!phone(), |d| {
                        d.child(field(QTH, "QTH", 70.0, cx))
                            .child(report("Sent", cx))
                            .child(report("Received", cx))
                    })
                    .child(self.digital_opener(Page::Contact, all, cx))
                    .child(log),
            )
            .children(known)
    }

    /// The fields of the contact with the buttons to log it, for the column beside the text and for a phone.
    pub fn digital_contact_pane(&self, cx: &mut Context<Self>) -> Div {
        let call = self.text("Call").trim().to_uppercase();
        let is_whole = is_call(&call);
        let runs = self.is_on(RUNS);
        let pair = |a: Div, b: Div| row().flex_none().gap(px(tight(8.0))).child(a).child(b);
        let words = |text: String| dim(text).flex_none().text_size(px(small())).truncate();
        let place = self.digital_contact_place();
        let place = place.map(|(hz, mode)| {
            let band = band_of(hz).unwrap_or_default();
            words(raw(format!("{} MHz {band} {mode}", mhz(hz))).to_string())
        });
        let head = row()
            .flex_none()
            .gap(px(tight(6.0)))
            .child(bold("Contact"))
            .children(self.info("Contact on Digital", cx))
            .child(div().flex_1())
            .children(place);
        let known = is_whole.then(|| {
            let marks = self.worked_word(&call);
            column()
                .flex_none()
                .gap(px(2.0))
                .child(words(self.who_words(&call)).text_color(rgb(marks.worked.color())))
                .child(words(self.worked_words(&call)))
        });
        let way = self.way_to_them();
        let turns = is_whole && self.may_turn();
        let way = (way.is_some() || turns).then(|| {
            row()
                .flex_none()
                .gap(px(tight(8.0)))
                .children(way.map(words))
                .child(div().flex_1())
                .when(turns, |d| {
                    d.child(
                        button("turn to digital contact", "Turn the antenna", false).on_click(
                            Self::act(cx, |s| {
                                let done = s.turn_antenna_to_digital_contact();
                                s.or_say(done);
                            }),
                        ),
                    )
                })
        });
        let contest = column()
            .flex_none()
            .gap(px(tight(6.0)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(
                        checkbox(("digital contest", 0usize), runs)
                            .named("Contest mode")
                            .on_click(Self::act(cx, Self::switch_digital_contest)),
                    )
                    .child(self.label("Contest mode", RUNS, cx).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .child(self.field(CONTEST, "Name of the contest", cx)),
                    ),
            )
            .when(runs, |d| {
                let twice = self.contest_twice(&call);
                d.child(words(format!(
                    "Next exchange: {}",
                    raw(self.next_exchange())
                )))
                .children(twice.map(|t| div().text_size(px(small())).child(t)))
            });
        column()
            .min_h_0()
            .gap(px(tight(7.0)))
            .child(head)
            .child(pair(
                self.contact_field("Callsign", "Call", "Q1ABC", cx),
                self.contact_field("Name", "Name", "", cx),
            ))
            .children(known)
            .child(pair(
                self.contact_field("Report sent", "Sent", "", cx),
                self.contact_field("Report received", "Received", "", cx),
            ))
            .child(pair(
                self.contact_field("QTH", QTH, "", cx),
                self.contact_field("Locator", "Grid", "JO62", cx),
            ))
            .children(way)
            .child(pair(
                self.contact_field("State", STATE, "", cx),
                self.contact_field("Country", COUNTRY, "", cx),
            ))
            .child(pair(
                self.contact_field("Number sent", NUMBER_SENT, "", cx),
                self.contact_field("Number received", NUMBER_HEARD, "", cx),
            ))
            .child(pair(
                self.contact_field("Exchange sent", EXCHANGE_SENT, "", cx),
                self.contact_field("Exchange received", EXCHANGE_HEARD, "", cx),
            ))
            .child(self.contact_field("Remark", "Comment", "", cx).flex_none())
            .child(pair(
                self.contact_time("Began", BEGAN, "began now", cx),
                self.contact_time("Ended", ENDED, "ended now", cx),
            ))
            .child(contest)
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(
                        button("log digital contact", "Log", true)
                            .flex_1()
                            .on_click(Self::act(cx, Self::log_digital_contact)),
                    )
                    .child(
                        button("clear digital contact", "Clear", false)
                            .on_click(Self::act(cx, Self::clear_digital_contact)),
                    ),
            )
    }

    /// Why a contact with this station would not count in the contest.
    fn contest_twice(&self, call: &str) -> Option<String> {
        self.at_digital(|s| s.worked_already(call))
    }

    fn at_digital<T>(&self, look: impl FnOnce(&Self) -> T) -> T {
        self.seen_at(At::On(self.digital_place()), look)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digital::modes;

    /// Every mode has to be one that ADIF knows, with the general mode in MODE.
    #[test]
    fn adif_knows_every_mode() {
        let text = include_str!("../../../../crates/logbook/data/modes.txt");
        for label in modes() {
            let mut entry = Entry::default();
            entry.set_mode(&adif_mode(label));
            let (mode, exact) = (entry.get("MODE"), entry.get("SUBMODE"));
            assert!(text.contains(mode), "{label}: {mode}");
            assert_eq!(
                exact.is_empty(),
                fields::mode_of(exact).is_none(),
                "{label}"
            );
        }
        for (label, mode, exact) in [
            ("PSK31", "PSK", "PSK31"),
            ("QPSK63", "PSK", "QPSK63"),
            ("QPSK31 LSB", "PSK", "QPSK31"),
            ("RTTY 45", "RTTY", ""),
            ("RTTYM 8/250", "RTTYM", ""),
            ("Olivia 8/250", "OLIVIA", "OLIVIA 8/250"),
            // This one is not in the list.
            ("Olivia 64/2000", "OLIVIA", ""),
            ("Contestia 8/500", "CONTESTI", ""),
            ("MFSK16", "MFSK", "MFSK16"),
            ("DominoEX 11", "DOMINO", "DOM11"),
            ("THOR 22", "THOR", "THOR22"),
            ("MT63-1000 long", "MT63", ""),
            ("Feld Hell", "HELL", ""),
            ("Slow Hell", "HELL", "SLOWHELL"),
            ("Hell X5", "HELL", "HELLX5"),
            ("FSK Hell 105", "HELL", "FSKH105"),
            ("Throb 2", "THRB", "THROB2"),
            ("ThrobX 4", "THRB", "THRBX4"),
            ("Packet 1200, APRS", "PKT", ""),
            ("CW", "CW", ""),
        ] {
            let mut entry = Entry::default();
            entry.set_mode(&adif_mode(label));
            let found = (entry.get("MODE"), entry.get("SUBMODE"));
            assert_eq!(found, (mode, exact), "{label}");
        }
    }

    #[test]
    fn a_time_later_than_now_was_yesterday() {
        // 1970-01-02 00:10:00
        let now = 86_400.0 + 600.0;
        let of = |date: &str, time: &str| (date.to_string(), time.to_string());
        assert_eq!(moment("0009", now), of("19700102", "0009"));
        assert_eq!(moment("0010", now), of("19700102", "0010"));
        assert_eq!(moment("2350", now), of("19700101", "2350"));
        // Eight minutes after midnight: a contact from 00:05 to 00:09:30 ends today, although that is ahead of the clock.
        let now = 86_400.0 + 8.0 * 60.0;
        let (began, ended) = (moment("0005", now), moment("000930", now));
        assert_eq!(ended, of("19700101", "000930"));
        let ended = end_after(Some(&began), ended, now);
        assert_eq!(
            (began, ended),
            (of("19700102", "0005"), of("19700102", "000930"))
        );
        // One that began before midnight keeps both days, and an end in the past is left as it is.
        let began = moment("2358", now);
        let ended = end_after(Some(&began), moment("0003", now), now);
        assert_eq!(
            (began, ended),
            (of("19700101", "2358"), of("19700102", "0003"))
        );
        assert_eq!(
            end_after(None, moment("0030", now), now),
            of("19700101", "0030")
        );
        assert_eq!(typed_time("21:47").unwrap(), "2147");
        assert!(typed_time("25:00").is_err());
    }

    #[test]
    fn everything_has_an_explanation_and_its_place() {
        for name in TYPED {
            assert!(HELP.iter().any(|h| h.0 == name), "{name}");
            assert!(ORDER.contains(&name), "{name}");
        }
        for field in Field::ALL {
            assert!(ORDER.contains(&field_name(field)));
        }
    }
}
