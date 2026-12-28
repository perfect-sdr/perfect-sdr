// SPDX-License-Identifier: MPL-2.0

//! Which contacts the logbook shows, in which order and with which columns: layouts, views, sorting, and the contacts
//! that are chosen together. The screens draw it, `log_window.rs` has the parts in which it is set up.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gpui::{Context, Modifiers};
use perfect_sdr_entity::{prefix, way};
use perfect_sdr_logbook::fields::{self, Kind};
use perfect_sdr_logbook::{Contact as Entry, Online, adif, capitals};

use crate::log_tools::{cached, field_named};
use crate::records::{Ask, Contact, plural, today};
use crate::station::*;

// Texts. The first ones are kept over a restart.

/// Name of the layout, which says what columns there are.
pub const LAYOUT: &str = "Logbook layout";
/// The column that the list is sorted by, with a minus in front if the largest is first. Empty: the newest is first.
pub const SORT: &str = "Logbook order";
const OWN_LAYOUTS: &str = "Own logbook layouts";
const OWN_VIEWS: &str = "Own logbook views";
/// Name of the view. It is not kept, or contacts would be missing after a start.
pub const VIEW: &str = "Logbook view";
pub const LAYOUT_NAME: &str = "Name of the layout";
pub const VIEW_NAME: &str = "Name of the view";
/// The chosen contact below or beside the table.
pub const DETAILS: &str = "Contact details";
pub const FIND_COLUMN: &str = "Find a column";

pub const OF_CALL: &str = "Callsign in the list";
pub const FROM: &str = "From this day";
pub const TO: &str = "To this day";
/// A condition of the filter: field, how it compares, and value.
pub const CONDITIONS: [[&str; 3]; 3] = [
    ["First field", "First comparison", "First value"],
    ["Second field", "Second comparison", "Second value"],
    ["Third field", "Third comparison", "Third value"],
];
/// Whether all of the conditions have to be true.
pub const JOINED: &str = "Conditions";

/// For one moment only.
pub const TYPED: [&str; 13] = [
    VIEW,
    LAYOUT_NAME,
    VIEW_NAME,
    FIND_COLUMN,
    OF_CALL,
    FROM,
    TO,
    CONDITIONS[0][0],
    CONDITIONS[0][2],
    CONDITIONS[1][0],
    CONDITIONS[1][2],
    CONDITIONS[2][0],
    CONDITIONS[2][2],
];

/// Whether this text is a part of the filter.
pub fn is_filter(name: &str) -> bool {
    TYPED[4..].contains(&name)
}

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let kept = [(LAYOUT, EVERYDAY.into()), (SORT, String::new())];
    let own = [OWN_LAYOUTS, OWN_VIEWS];
    let empty = own.into_iter().chain(TYPED);
    kept.into_iter().chain(empty.map(|n| (n, String::new())))
}

/// How a field can be compared, and what is written between field and value for it.
const COMPARES: [(&str, &str); 8] = [
    ("contains", ":"),
    ("begins with", ":"),
    ("is not", ":"),
    ("at least", ">="),
    ("at most", "<="),
    ("is empty", ":"),
    ("is filled in", ":"),
    ("is", ":"),
];

pub fn options() -> impl Iterator<Item = (&'static str, &'static str)> {
    let compares = CONDITIONS.into_iter().map(|c| (c[1], COMPARES[0].0));
    compares.chain([(JOINED, ALL_TRUE)])
}

const ALL_TRUE: &str = "All of them";

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        JOINED => Some(vec![ALL_TRUE, "One is enough"]),
        name if CONDITIONS.iter().any(|c| c[1] == name) => Some(COMPARES.map(|c| c.0).to_vec()),
        _ => None,
    }
}

// Columns

pub const EVERYDAY: &str = "Everyday";

/// Columns that are no field of ADIF, with what stands above them.
pub const MADE: [(&str, &str); 9] = [
    ("MHZ", "MHz"),
    ("KM", "km"),
    ("BEARING", "Bearing"),
    ("CARD", "Card"),
    ("LOTW", "LoTW"),
    ("EQSL", "eQSL"),
    ("QRZ", "QRZ"),
    ("CLUBLOG", "Club Log"),
    ("CONFIRMED_BY", "Confirmed by"),
];

/// Short names of columns that are always narrow.
const SHORT: [(&str, &str); 24] = [
    ("QSO_DATE", "Date"),
    ("TIME_ON", "UTC"),
    ("TIME_OFF", "End"),
    ("CALL", "Call"),
    ("RST_SENT", "Sent"),
    ("RST_RCVD", "Rcvd"),
    ("FREQ", "MHz sent"),
    ("FREQ_RX", "MHz rcvd"),
    ("BAND_RX", "Band rcvd"),
    ("DXCC", "DXCC"),
    ("CONT", "Cont."),
    ("CQZ", "CQ"),
    ("ITUZ", "ITU"),
    ("TX_PWR", "Power, W"),
    ("STATION_CALLSIGN", "As"),
    ("PFX", "Prefix"),
    ("LOTW_QSL_SENT", "LoTW sent"),
    ("LOTW_QSLSDATE", "On"),
    ("LOTW_QSLRDATE", "On"),
    ("EQSL_QSLSDATE", "On"),
    ("EQSL_QSLRDATE", "On"),
    ("QSLSDATE", "On"),
    ("QSLRDATE", "On"),
    ("SAT_MODE", "Sat. mode"),
];

/// What stands above a column.
pub fn heading(column: &str) -> String {
    let all = SHORT.iter().chain(&MADE);
    match all.into_iter().find(|c| c.0 == column) {
        Some(known) => known.1.into(),
        None => fields::label(column),
    }
}

/// What a column is called where one looks for it.
pub fn whole_name(column: &str) -> String {
    if column == "KM" {
        return crate::units::length(0.0).1.into();
    }
    match MADE.iter().find(|c| c.0 == column) {
        Some(made) => made.1.into(),
        None => fields::label(column),
    }
}

/// Whether a layout comes with the app.
pub fn is_made(layout: &str) -> bool {
    LAYOUTS.iter().any(|l| l.0 == layout)
}

/// Whether a layout of the app has this column.
pub fn is_usual(column: &str) -> bool {
    LAYOUTS.iter().any(|l| l.1.contains(&column))
}

/// The columns of the layouts that come with the app.
const LAYOUTS: [(&str, &[&str]); 11] = [
    (
        EVERYDAY,
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MHZ",
            "MODE",
            "RST_SENT",
            "RST_RCVD",
            "NAME",
            "QTH",
            "COUNTRY",
            "GRIDSQUARE",
            "KM",
            "LOTW",
            "EQSL",
            "CARD",
            "COMMENT",
        ],
    ),
    (
        "Short",
        &[
            "QSO_DATE", "TIME_ON", "CALL", "BAND", "MODE", "NAME", "CARD",
        ],
    ),
    (
        "Frequencies",
        &[
            "QSO_DATE",
            "TIME_ON",
            "TIME_OFF",
            "CALL",
            "BAND",
            "FREQ",
            "BAND_RX",
            "FREQ_RX",
            "MODE",
            "TX_PWR",
            "PROP_MODE",
            "ANT_PATH",
            "MY_ANTENNA",
            "A_INDEX",
            "K_INDEX",
            "SFI",
        ],
    ),
    (
        "QSL cards",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MODE",
            "NAME",
            "COUNTRY",
            "QSL_SENT",
            "QSLSDATE",
            "QSL_SENT_VIA",
            "QSL_RCVD",
            "QSLRDATE",
            "QSL_RCVD_VIA",
            "QSL_VIA",
            "QSLMSG",
            "ADDRESS",
        ],
    ),
    (
        "LoTW",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MODE",
            "COUNTRY",
            "LOTW_QSL_SENT",
            "LOTW_QSLSDATE",
            "LOTW_QSL_RCVD",
            "LOTW_QSLRDATE",
            "DXCC",
            "CQZ",
            "ITUZ",
            "STATE",
            "CREDIT_GRANTED",
        ],
    ),
    (
        "eQSL",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MODE",
            "COUNTRY",
            "EQSL_QSL_SENT",
            "EQSL_QSLSDATE",
            "EQSL_QSL_RCVD",
            "EQSL_QSLRDATE",
            "EQSL_AG",
            "QSLMSG",
        ],
    ),
    (
        "Online logs",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MODE",
            "LOTW",
            "EQSL",
            "QRZ",
            "CLUBLOG",
            "HRDLOG_QSO_UPLOAD_STATUS",
            "HAMQTH_QSO_UPLOAD_STATUS",
            "DCL_QSL_SENT",
            "DCL_QSL_RCVD",
            "CONFIRMED_BY",
        ],
    ),
    (
        "Awards",
        &[
            "QSO_DATE",
            "CALL",
            "BAND",
            "MODE",
            "COUNTRY",
            "DXCC",
            "CONT",
            "CQZ",
            "ITUZ",
            "PFX",
            "STATE",
            "CNTY",
            "GRIDSQUARE",
            "IOTA",
            "DARC_DOK",
            "CONFIRMED_BY",
            "CREDIT_GRANTED",
            "AWARD_GRANTED",
        ],
    ),
    (
        "Satellites",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "SAT_NAME",
            "SAT_MODE",
            "FREQ",
            "FREQ_RX",
            "MODE",
            "RST_SENT",
            "RST_RCVD",
            "GRIDSQUARE",
            "KM",
            "ANT_AZ",
            "ANT_EL",
            "MY_GRIDSQUARE",
        ],
    ),
    (
        "Contests",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MODE",
            "CONTEST_ID",
            "RST_SENT",
            "STX",
            "STX_STRING",
            "RST_RCVD",
            "SRX",
            "SRX_STRING",
            "ARRL_SECT",
            "CLASS",
            "OPERATOR",
        ],
    ),
    (
        "On the road",
        &[
            "QSO_DATE",
            "TIME_ON",
            "CALL",
            "BAND",
            "MODE",
            "STATION_CALLSIGN",
            "MY_GRIDSQUARE",
            "MY_POTA_REF",
            "MY_SOTA_REF",
            "MY_WWFF_REF",
            "MY_RIG",
            "MY_ANTENNA",
            "TX_PWR",
            "POTA_REF",
            "SOTA_REF",
            "WWFF_REF",
        ],
    ),
];

#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub name: String,
    pub columns: Vec<String>,
    /// Made or changed by the person.
    pub own: bool,
}

/// Contacts that belong together, found by what could be typed into the search.
#[derive(Clone, PartialEq, Debug)]
pub struct View {
    pub name: String,
    pub query: String,
    /// The layout that comes with it, or empty.
    pub layout: String,
    pub own: bool,
}

pub const EVERY: &str = "All contacts";

const VIEWS: [(&str, &str, &str); 23] = [
    (EVERY, "", ""),
    ("Latest 100", "newest:100", ""),
    ("Latest 500", "newest:500", ""),
    ("Last 48 hours", "last:48h", ""),
    ("Last 30 days", "last:30d", ""),
    ("Morse", "is:morse", ""),
    ("Voice", "is:voice", ""),
    ("Data", "is:data", ""),
    ("Through satellites", "is:satellite", "Satellites"),
    ("In contests", "is:contest", "Contests"),
    (
        "On the road",
        "my_pota_ref:* OR my_sota_ref:* OR my_wwff_ref:*",
        "On the road",
    ),
    ("With a recording", "is:recorded", ""),
    ("Listener reports", "is:listened", ""),
    ("Confirmed", "is:confirmed", "Awards"),
    ("Not confirmed", "-is:confirmed", ""),
    ("Cards asked for", "is:asked", "QSL cards"),
    ("Cards not received", "qsl_sent:y -is:card", "QSL cards"),
    ("Not at LoTW", "-lotw_qsl_sent:y", "LoTW"),
    ("Not at eQSL", "-eqsl_qsl_sent:y", "eQSL"),
    ("One for each country", "each:country", ""),
    ("One for each callsign", "each:call", ""),
    ("One for each grid", "each:grid", ""),
    ("Without name or grid", "name: OR grid:", ""),
];

/// How wide a letter is, at most and on average.
const LETTER: f32 = 7.4;

/// The state at an online log in one word.
fn state(entry: &Entry, place: Online) -> &'static str {
    match (entry.is_confirmed_by(place), entry.is_sent_to(place)) {
        (true, _) => "Confirmed",
        (_, true) => "Sent",
        _ => "",
    }
}

/// Something that sorts as people expect it: numbers by their size, everything else by its letters.
#[derive(PartialEq, PartialOrd)]
enum Rank {
    Number(f64),
    Text(String),
    /// Always at the end.
    Nothing,
}

fn rank(text: String) -> Rank {
    match text.parse::<f64>() {
        _ if text.is_empty() => Rank::Nothing,
        Ok(number) if number.is_finite() => Rank::Number(number),
        _ => Rank::Text(capitals(&text)),
    }
}

/// Two parts of a kept line. What people type has no such sign in it.
const BETWEEN: char = '\t';

impl Station {
    // Layouts

    pub fn log_layouts(&self) -> Vec<Layout> {
        let own = self.text(OWN_LAYOUTS).lines().filter_map(|line| {
            let (name, columns) = line.split_once(BETWEEN)?;
            Some(Layout {
                name: name.into(),
                columns: columns.split_whitespace().map(String::from).collect(),
                own: true,
            })
        });
        let own: Vec<Layout> = own.collect();
        let made = LAYOUTS.iter().map(|(name, columns)| {
            let changed = own.iter().find(|o| o.name == *name).cloned();
            changed.unwrap_or(Layout {
                name: name.to_string(),
                columns: columns.iter().map(|c| c.to_string()).collect(),
                own: false,
            })
        });
        let more = own
            .iter()
            .filter(|o| !LAYOUTS.iter().any(|l| l.0 == o.name));
        made.chain(more.cloned()).collect()
    }

    pub fn log_layout(&self) -> Layout {
        let all = self.log_layouts();
        let name = self.text(LAYOUT);
        let found = all.iter().find(|l| l.name == name).or(all.first());
        found.cloned().unwrap_or(Layout {
            name: EVERYDAY.into(),
            columns: vec!["CALL".into()],
            own: false,
        })
    }

    pub fn choose_log_layout(&mut self, name: &str) {
        self.texts.insert(LAYOUT, name.into());
        self.unsaved = true;
    }

    fn keep_layouts(&mut self, own: impl IntoIterator<Item = Layout>) {
        let lines = own.into_iter().filter(|l| l.own);
        let lines = lines.map(|l| format!("{}{BETWEEN}{}", l.name, l.columns.join(" ")));
        let text = lines.collect::<Vec<_>>().join("\n");
        self.texts.insert(OWN_LAYOUTS, text);
        self.unsaved = true;
    }

    /// Gives the layout in use other columns.
    pub fn set_columns(&mut self, columns: Vec<String>) {
        if columns.is_empty() {
            return self.say("A table needs a column");
        }
        let name = self.log_layout().name;
        let mut all = self.log_layouts();
        for layout in all.iter_mut().filter(|l| l.name == name) {
            layout.columns = columns.clone();
            layout.own = true;
        }
        self.keep_layouts(all);
    }

    pub fn toggle_column(&mut self, column: &str) {
        let mut columns = self.log_layout().columns;
        match columns.iter().position(|c| c == column) {
            Some(place) => _ = columns.remove(place),
            None => columns.push(column.into()),
        }
        self.set_columns(columns);
    }

    /// Moves a column to the left or to the right.
    pub fn move_column(&mut self, column: &str, right: bool) {
        let mut columns = self.log_layout().columns;
        let place = columns.iter().position(|c| c == column);
        let to = place.and_then(|p| {
            if right {
                p.checked_add(1)
            } else {
                p.checked_sub(1)
            }
        });
        if let Some((from, to)) = place.zip(to).filter(|p| p.1 < columns.len()) {
            columns.swap(from, to);
            self.set_columns(columns);
        }
    }

    /// Saves the columns in use under another name.
    pub fn save_log_layout(&mut self, name: &str) -> Result<String, String> {
        let name = name.trim().replace([BETWEEN, '\n'], " ");
        if name.is_empty() {
            return Err("Type a name for the layout first".into());
        }
        let mut all = self.log_layouts();
        let new = Layout {
            name: name.clone(),
            columns: self.log_layout().columns,
            own: true,
        };
        all.retain(|l| l.name != name);
        all.push(new);
        self.keep_layouts(all);
        self.choose_log_layout(&name);
        self.texts.insert(LAYOUT_NAME, String::new());
        Ok(format!("The layout {name} is saved"))
    }

    pub fn save_typed_log_layout(&mut self) {
        let name = self.text(LAYOUT_NAME).to_string();
        let result = self.save_log_layout(&name);
        self.tell(result);
    }

    /// Deletes an own layout. One that comes with the app is as it was again.
    pub fn delete_log_layout(&mut self, name: &str) -> Result<String, String> {
        let all = self.log_layouts();
        if !all.iter().any(|l| l.name == name && l.own) {
            return Err(format!("There is no own layout with the name \"{name}\""));
        }
        self.keep_layouts(all.into_iter().filter(|l| l.name != name));
        Ok(match LAYOUTS.iter().any(|l| l.0 == name) {
            true => format!("The layout {name} is as it was"),
            false => format!("The layout {name} is deleted"),
        })
    }

    /// The columns by what they are called, for another program or a person that types them.
    pub fn columns_named<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Result<Vec<String>, String> {
        let one = |name: &str| {
            let same = |c: &&(&str, &str)| {
                c.0.eq_ignore_ascii_case(name.trim()) || c.1.eq_ignore_ascii_case(name.trim())
            };
            match MADE.iter().find(same) {
                Some(made) => Ok(made.0.to_string()),
                None => field_named(name),
            }
        };
        names.into_iter().map(one).collect()
    }

    // Views

    pub fn log_views(&self) -> Vec<View> {
        let made = VIEWS.iter().map(|(name, query, layout)| View {
            name: name.to_string(),
            query: query.to_string(),
            layout: layout.to_string(),
            own: false,
        });
        let mut years: Vec<&str> = self
            .contacts
            .iter()
            .filter_map(|c| c.date.get(..4))
            .collect();
        years.dedup();
        let years = years.into_iter().map(|year| View {
            name: year.into(),
            query: format!("year:{year}"),
            layout: String::new(),
            own: false,
        });
        let own = self.text(OWN_VIEWS).lines().filter_map(|line| {
            let mut parts = line.split(BETWEEN).map(String::from);
            Some(View {
                name: parts.next()?,
                query: parts.next()?,
                layout: parts.next().unwrap_or_default(),
                own: true,
            })
        });
        let own: Vec<View> = own.collect();
        let made = made.filter(|m| !own.iter().any(|o| o.name == m.name));
        made.chain(own.clone()).chain(years).collect()
    }

    /// The view in use, unless it is that with all contacts.
    pub fn log_view(&self) -> Option<View> {
        let name = Some(self.text(VIEW)).filter(|n| !n.is_empty() && *n != EVERY)?;
        self.log_views().into_iter().find(|v| v.name == name)
    }

    pub fn choose_log_view(&mut self, name: &str) {
        let view = self.log_views().into_iter().find(|v| v.name == name);
        if let Some(layout) = view.map(|v| v.layout).filter(|l| !l.is_empty()) {
            self.choose_log_layout(&layout);
        }
        self.texts.insert(VIEW, name.into());
        self.choose_shown();
    }

    fn keep_views(&mut self, own: impl IntoIterator<Item = View>) {
        let lines = own.into_iter().filter(|v| v.own);
        let lines = lines.map(|v| [v.name, v.query, v.layout].join(&BETWEEN.to_string()));
        let text = lines.collect::<Vec<_>>().join("\n");
        self.texts.insert(OWN_VIEWS, text);
        self.unsaved = true;
    }

    /// Saves what is searched for and the layout as a view.
    pub fn save_log_view(&mut self, name: &str, query: &str) -> Result<String, String> {
        let clean = |text: &str| text.trim().replace([BETWEEN, '\n'], " ");
        let (name, query) = (clean(name), clean(query));
        if name.is_empty() || name == EVERY {
            return Err("Type a name for the view first".into());
        }
        if query.is_empty() {
            return Err("Search for something first. The view shows what is found".into());
        }
        let new = View {
            name: name.clone(),
            query,
            layout: self.log_layout().name,
            own: true,
        };
        let others = self.log_views().into_iter().filter(|v| v.name != name);
        self.keep_views(others.chain([new]).collect::<Vec<_>>());
        self.texts.insert(VIEW_NAME, String::new());
        self.texts.insert("Search", String::new());
        self.texts.insert(VIEW, name.clone());
        Ok(format!("The view {name} is saved"))
    }

    /// Saves what the search and the view in use find together.
    pub fn save_typed_view(&mut self) {
        let search = self.text("Search").trim().to_string();
        let before = self.log_view().map_or(String::new(), |v| v.query);
        // Two ways of one cannot be put together with the other in one line.
        let query = match (
            before.is_empty() || search.is_empty(),
            before.contains(" OR "),
        ) {
            (true, _) => format!("{before}{search}"),
            (_, true) => {
                return self.say("Choose the view with all contacts first, then search again");
            }
            _ => format!("{before} {search}"),
        };
        let name = self.text(VIEW_NAME).to_string();
        let result = self.save_log_view(&name, &query);
        self.tell(result);
    }

    pub fn delete_log_view(&mut self, name: &str) -> Result<String, String> {
        let all = self.log_views();
        if !all.iter().any(|v| v.name == name && v.own) {
            return Err(format!("There is no own view with the name \"{name}\""));
        }
        self.keep_views(all.into_iter().filter(|v| v.name != name));
        if self.text(VIEW) == name {
            self.texts.insert(VIEW, String::new());
        }
        Ok(format!("The view {name} is deleted"))
    }

    /// What the view in use lets through.
    pub fn viewed(&self) -> Option<Rc<Vec<bool>>> {
        let query = self.log_view()?.query;
        // The last hours are over one day.
        let hour = if query.contains("last:") {
            (now() / 600.0) as u64
        } else {
            0
        };
        let key = (self.log.revision, query.clone(), hour);
        Some(cached(&self.log.viewed, key, || self.find(&query)))
    }

    /// Puts what is filled in for the filter into the search, where one sees how it is written.
    pub fn use_filter(&mut self) {
        let quoted = |value: &str| match value.contains(char::is_whitespace) {
            true => format!("\"{value}\""),
            false => value.to_string(),
        };
        let mut parts = Vec::new();
        let call = self.text(OF_CALL).trim();
        if !call.is_empty() {
            parts.push(format!("call:{}", quoted(call)));
        }
        for (name, sign) in [(FROM, ">="), (TO, "<=")] {
            let day = self.text(name).trim();
            if !day.is_empty() {
                parts.push(format!("date{sign}{day}"));
            }
        }
        let mut conditions = Vec::new();
        for [field, compare, value] in CONDITIONS {
            let (typed, value) = (self.text(field).trim(), self.text(value).trim());
            if typed.is_empty() {
                continue;
            }
            let name = match field_named(typed) {
                Ok(name) => name.to_lowercase(),
                Err(e) => return self.say(e),
            };
            // What the list says for "Yes" is a letter in the field.
            let value = fields::check(&name.to_uppercase(), value).unwrap_or(value.into());
            let value = quoted(&value);
            let compare = self.option(compare);
            let sign = COMPARES
                .iter()
                .find(|c| c.0 == compare)
                .map_or(":", |c| c.1);
            conditions.push(match compare {
                "is empty" => format!("{name}:"),
                "is filled in" => format!("{name}:*"),
                _ if value.is_empty() => {
                    return self.say(format!(
                        "Type a value for {}",
                        fields::label(&name.to_uppercase())
                    ));
                }
                "is not" => format!("-{name}:{value}"),
                "begins with" => format!("{name}:{value}*"),
                // Without a star it would be enough if the value is somewhere inside.
                "is" => format!("{name}=={value}"),
                _ => format!("{name}{sign}{value}"),
            });
        }
        let all = self.option(JOINED) == ALL_TRUE || conditions.len() < 2;
        let text = match all {
            true => parts
                .into_iter()
                .chain(conditions)
                .collect::<Vec<_>>()
                .join(" "),
            false => {
                let one = |c: String| {
                    let whole = parts.iter().cloned().chain([c]);
                    whole.collect::<Vec<_>>().join(" ")
                };
                conditions
                    .into_iter()
                    .map(one)
                    .collect::<Vec<_>>()
                    .join(" OR ")
            }
        };
        self.texts.insert("Search", text);
        self.dialog = None;
        self.editing = None;
        self.choose_shown();
    }

    /// Shows all contacts again.
    pub fn clear_filter(&mut self) {
        for name in TYPED
            .into_iter()
            .filter(|n| ![LAYOUT_NAME, VIEW_NAME].contains(n))
        {
            self.texts.insert(name, String::new());
        }
        self.texts.insert("Search", String::new());
        for key in ["Band", "Contact mode", "Card state"] {
            self.set_option(key, "All");
        }
    }

    /// Whether contacts are left out, and by how many things.
    pub fn log_filters_on(&self) -> usize {
        let options = ["Band", "Contact mode", "Card state"];
        let options = options.iter().filter(|o| self.option(o) != "All").count();
        options + usize::from(!self.text("Search").trim().is_empty())
    }

    // Order

    /// What a column shows of a contact. What is not in the logbook, but follows from the callsign, is there too.
    pub fn log_value(&self, column: &str, c: &Contact, entry: &Entry) -> String {
        let place = || {
            let countries = self.countries();
            let found = countries.find(&c.call)?;
            let part = found.part.unwrap_or(found.entity);
            Some((
                part.name.clone(),
                found.entity.number,
                found.continent.to_string(),
                (found.cq, found.itu),
            ))
        };
        let known = entry.get(column);
        match column {
            "QSO_DATE" => c.date.clone(),
            "TIME_ON" => c.time.clone(),
            "BAND" => c.band.clone(),
            "MODE" => c.mode.clone(),
            "MHZ" => c.mhz.clone(),
            "KM" => self.km_of(c).map_or(String::new(), |km| {
                format!("{:.0}", crate::units::length(km).0)
            }),
            "BEARING" => self
                .bearing_of(c)
                .map_or(String::new(), |b| format!("{b:.0}°")),
            "CARD" => match c.card {
                "Make card" => String::new(),
                card => card.into(),
            },
            "LOTW" => state(entry, Online::Lotw).into(),
            "EQSL" => state(entry, Online::Eqsl).into(),
            "QRZ" => state(entry, Online::Qrz).into(),
            "CLUBLOG" => state(entry, Online::ClubLog).into(),
            "CONFIRMED_BY" => {
                let card = c.card == "Received";
                let logs = [
                    (card, "card"),
                    (entry.is_confirmed_by(Online::Lotw), "LoTW"),
                    (entry.is_confirmed_by(Online::Eqsl), "eQSL"),
                    (entry.is_confirmed_by(Online::Qrz), "QRZ"),
                ];
                let some = logs.into_iter().filter(|l| l.0).map(|l| l.1);
                some.collect::<Vec<_>>().join(", ")
            }
            _ if !known.is_empty() => fields::meaning(column, known).replace('\n', " "),
            "COUNTRY" => place().map_or(String::new(), |p| p.0),
            "DXCC" => place().map_or(String::new(), |p| p.1.to_string()),
            "CONT" => place().map_or(String::new(), |p| p.2),
            "CQZ" => place().map_or(String::new(), |p| p.3.0.to_string()),
            "ITUZ" => place().map_or(String::new(), |p| p.3.1.to_string()),
            "PFX" => prefix(&c.call).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Direction from the own station at that time to the other one, in degrees.
    pub fn bearing_of(&self, c: &Contact) -> Option<f64> {
        let to = perfect_sdr_orbit::Location::from_grid(&c.grid)?;
        let from = self.home_of(c)?;
        let way = way((from.latitude, from.longitude), (to.latitude, to.longitude));
        Some(way.bearing)
    }

    /// The column that the list is sorted by, and whether the largest is first.
    pub fn log_order(&self) -> Option<(&str, bool)> {
        let text = self.text(SORT);
        let (name, down) = text.strip_prefix('-').map_or((text, false), |n| (n, true));
        (!name.is_empty()).then_some((name, down))
    }

    /// Sorts by a column: from the beginning, from the end, and as usual again.
    pub fn sort_log(&mut self, column: &str) {
        let next = match self.log_order() {
            Some((name, false)) if name == column => format!("-{column}"),
            Some((name, true)) if name == column => String::new(),
            _ => column.into(),
        };
        self.texts.insert(SORT, next);
        self.unsaved = true;
    }

    /// Positions of the contacts in the list, in the order in which they stand there.
    pub fn log_rows(&self) -> Rc<Vec<usize>> {
        let shown = self.contacts_shown();
        let Some((column, down)) = self.log_order() else {
            return Rc::new(shown);
        };
        let key = (self.log.revision, self.text(SORT).to_string(), shown);
        cached(&self.log.sorted, key.clone(), || {
            let value = |i: usize| {
                let c = &self.contacts[i];
                let text = match column {
                    // Not what is shown, which is shorter.
                    "QSO_DATE" | "TIME_ON" => match column {
                        "QSO_DATE" => c.moment.clone(),
                        _ => c.time.replace(':', ""),
                    },
                    "BAND" | "MHZ" => c.mhz.clone(),
                    "BEARING" => self.bearing_of(c).map_or(String::new(), |b| b.to_string()),
                    _ => match self.entry(&c.id) {
                        Some(entry) => self.log_value(column, c, &entry),
                        None => String::new(),
                    },
                };
                rank(text)
            };
            let mut all: Vec<(Rank, usize)> = key.2.iter().map(|i| (value(*i), *i)).collect();
            // Those that are equal stay with the newest first.
            all.sort_by(|a, b| {
                use std::cmp::Ordering::{Equal, Greater, Less};
                match (&a.0, &b.0) {
                    (Rank::Nothing, Rank::Nothing) => Equal,
                    (Rank::Nothing, _) => Greater,
                    (_, Rank::Nothing) => Less,
                    (a, b) if down => b.partial_cmp(a).unwrap_or(Equal),
                    (a, b) => a.partial_cmp(b).unwrap_or(Equal),
                }
            });
            all.into_iter().map(|a| a.1).collect()
        })
    }

    /// The columns with the width that they need for what is in the first lines.
    pub fn log_widths(&self, rows: &Rc<Vec<usize>>) -> Rc<Vec<(String, f32)>> {
        let layout = self.log_layout();
        let first: Vec<usize> = rows.iter().take(150).copied().collect();
        let key = (self.log.revision, layout.columns.clone(), first);
        cached(&self.log.widths, key.clone(), || {
            let entries = key.2.iter().filter_map(|i| {
                let c = self.contacts.get(*i)?;
                Some((c, self.entry(&c.id)?))
            });
            let entries: Vec<_> = entries.collect();
            let one = |column: String| {
                let longest = entries.iter().map(|(c, e)| {
                    let text = self.log_value(&column, c, e);
                    crate::words::t(&text).chars().count()
                });
                // The mark for the order needs a little too.
                let head = crate::words::t(heading(&column)).chars().count() + 2;
                let letters = longest.max().unwrap_or(0).max(head).clamp(4, 28);
                // Callsigns are bold capitals, which are wider.
                let letter = if column == "CALL" {
                    LETTER * 1.25
                } else {
                    LETTER
                };
                (column, (letters as f32 * letter + 14.0).round())
            };
            key.1.iter().cloned().map(one).collect()
        })
    }

    // Several contacts at once

    /// Ids of the contacts that something is done with: those that were chosen, or all in the list.
    pub fn log_ids(&self) -> Vec<String> {
        let shown = self.contacts_shown().into_iter();
        let shown = shown.map(|i| self.contacts[i].id.clone());
        match self.log.chosen.is_empty() {
            true => shown.collect(),
            // Whatever is out of sight is not touched.
            false => shown.filter(|id| self.log.chosen.contains(id)).collect(),
        }
    }

    /// "3 chosen contacts", or how many are in the list.
    pub fn log_ids_words(&self) -> String {
        let count = self.log_ids().len();
        match self.log.chosen.is_empty() {
            true => format!("{} in the list", plural(count, "contact")),
            false => format!("{} chosen", plural(count, "contact")),
        }
    }

    /// Those that were chosen, or the one whose details are shown.
    pub fn chosen_contacts(&self) -> Vec<String> {
        match self.log.chosen.is_empty() {
            true => {
                let one = self.contacts.get(self.contact);
                one.map(|c| c.id.clone()).into_iter().collect()
            }
            false => self.log_ids(),
        }
    }

    pub fn is_chosen(&self, id: &str) -> bool {
        self.log.chosen.contains(id)
    }

    /// A press on a line of the table. With Ctrl it is one more or less, with Shift all up to it.
    pub fn press_contact(&mut self, i: usize, keys: Modifiers) {
        let Some(id) = self.contacts.get(i).map(|c| c.id.clone()) else {
            return;
        };
        let before = self.contacts.get(self.contact).map(|c| c.id.clone());
        let more = keys.control || keys.platform || self.log.choosing;
        if keys.shift {
            let rows = self.log_rows();
            let place = |i: usize| rows.iter().position(|r| *r == i);
            if let Some((a, b)) = place(self.contact).zip(place(i)) {
                let between = rows[a.min(b)..=a.max(b)].iter();
                let ids: Vec<String> = between.map(|i| self.contacts[*i].id.clone()).collect();
                self.log.chosen.extend(ids);
            }
        } else if more {
            // The first one that was only looked at belongs to them.
            if self.log.chosen.is_empty() && !self.log.choosing {
                self.log.chosen.extend(before);
            }
            if !self.log.chosen.remove(&id) {
                self.log.chosen.insert(id);
            }
        } else {
            self.log.chosen.clear();
        }
        self.contact = i;
        // A contact that is being corrected stays what it is.
        if self.changing.is_none() {
            self.tablet.writing = false;
            self.editing = None;
        }
    }

    pub fn choose_all_contacts(&mut self) {
        let shown = self.contacts_shown().into_iter();
        let shown: BTreeSet<String> = shown.map(|i| self.contacts[i].id.clone()).collect();
        self.log.chosen = shown;
    }

    pub fn choose_no_contacts(&mut self) {
        self.log.chosen.clear();
        self.log.choosing = false;
    }

    /// Several contacts are chosen by touching them, for those who have no keyboard.
    pub fn toggle_choosing(&mut self) {
        match self.log.choosing || !self.log.chosen.is_empty() {
            true => self.choose_no_contacts(),
            false => self.log.choosing = true,
        }
    }

    /// The keys of the logbook. The answer is whether it was one of them.
    pub fn log_key(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if self.tablet.sheet.is_some() || self.tablet.contact_map {
            return false;
        }
        match (key, keys.secondary(cx)) {
            ("a", true) => self.choose_all_contacts(),
            ("c", true) => self.copy_contacts(cx),
            ("v", true) => self.paste_contacts(cx),
            ("z", true) if self.log.can_undo().is_some() => {
                let result = self.undo_many();
                self.tell(result);
            }
            ("f", true) => self.edit("Search"),
            (_, true) => return false,
            ("up", _) => self.step_contact(-1),
            ("down", _) => self.step_contact(1),
            ("pageup", _) => self.step_contact(-15),
            ("pagedown", _) => self.step_contact(15),
            ("home", _) => self.step_contact(i32::MIN / 2),
            ("end", _) => self.step_contact(i32::MAX / 2),
            ("delete", _) => self.ask_delete_chosen(),
            ("enter", _) if !self.contacts.is_empty() => {
                self.change_contact();
                self.tablet.writing = self.changing.is_some();
            }
            ("escape", _) if !self.log.chosen.is_empty() => self.choose_no_contacts(),
            _ => return false,
        }
        true
    }

    /// Goes to the contact above or below.
    pub fn step_contact(&mut self, down: i32) {
        let rows = self.log_rows();
        let place = rows.iter().position(|r| *r == self.contact);
        let next = match place {
            Some(p) => p
                .saturating_add_signed(down as isize)
                .min(rows.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(i) = rows.get(next) {
            self.contact = *i;
            self.log.chosen.clear();
            self.log.follow = Some(next);
        }
    }

    /// The keyboard went to this line of the table.
    pub fn arrive_at_contact(&mut self, line: usize) {
        if self.tablet.on
            && let Some(i) = self.log_rows().get(line)
        {
            self.contact = *i;
            self.log.chosen.clear();
        }
    }

    pub fn ask_delete_chosen(&mut self) {
        match self.chosen_contacts() {
            ids if ids.is_empty() => self.say("There is no contact yet"),
            ids if ids.len() == 1 => self.ask(Ask::DeleteContact(ids[0].clone())),
            ids => self.ask(Ask::DeleteMany(ids)),
        }
    }

    /// Copies the contacts so that another logbook can take them.
    pub fn copy_contacts(&mut self, cx: &mut Context<Self>) {
        let entries: Vec<Entry> = self
            .chosen_contacts()
            .iter()
            .filter_map(|i| self.entry(i))
            .collect();
        let created = format!("{} {}", today(), clock().replace(':', ""));
        let text = adif::export(&entries, env!("CARGO_PKG_VERSION"), &created);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.say(format!("{} copied", plural(entries.len(), "contact")));
    }

    /// Takes contacts that were copied here or in another logbook.
    pub fn paste_contacts(&mut self, cx: &mut Context<Self>) {
        let result = match copied(cx) {
            Some(text) if !text.trim().is_empty() => self.import(text.as_bytes()),
            _ => Err("Nothing was copied".into()),
        };
        self.tell(result);
    }

    // What follows from other fields

    /// Fills in country, zones, continent and prefix from the callsign. Without `all` only what is empty.
    pub fn fill_places(&mut self, ids: &[String], all: bool) -> Result<String, String> {
        let countries = self.countries();
        self.fill_many(ids, "Country and zones", |_, entry| {
            let call = entry.get("CALL").to_string();
            place_of(entry, &countries, &call, all);
        })
    }

    /// Fills in distance and direction from the grids.
    pub fn fill_ways(&mut self, ids: &[String]) -> Result<String, String> {
        let ways: HashMap<String, (f64, f64)> = ids
            .iter()
            .filter_map(|id| {
                let c = self.contact_by_id(id)?;
                Some((id.clone(), (self.km_of(c)?, self.bearing_of(c)?)))
            })
            .collect();
        self.fill_many(ids, "Distance and direction", |id, entry| {
            if let Some((km, bearing)) = ways.get(id) {
                entry.set("DISTANCE", &format!("{km:.0}"));
                entry.set("ANT_AZ", &format!("{bearing:.0}"));
            }
        })
    }

    /// Asks the callbook about the contacts, for what is empty in them.
    pub fn look_up_chosen(&mut self) {
        let ids = self.chosen_contacts();
        self.complete_these(&ids);
    }
}

/// Fills in what follows from the callsign.
pub fn place_of(
    entry: &mut Entry,
    countries: &perfect_sdr_entity::Countries,
    call: &str,
    all: bool,
) {
    let Some(place) = countries.find(call) else {
        return;
    };
    // A number that is there may have been corrected, and the rest has to fit to it.
    let said = entry.get("DXCC").parse::<u16>().ok().filter(|n| *n > 0);
    if !all && said.is_some_and(|n| n != place.entity.number) {
        if let Some(entity) = said.and_then(|n| countries.entity(n))
            && entry.get("COUNTRY").is_empty()
        {
            entry.set("COUNTRY", &entity.name);
        }
        return;
    }
    for (name, value) in [
        ("DXCC", place.entity.number.to_string()),
        ("COUNTRY", place.entity.name.clone()),
        ("CONT", place.continent.to_string()),
        ("CQZ", place.cq.to_string()),
        ("ITUZ", place.itu.to_string()),
        ("PFX", prefix(call).unwrap_or_default()),
    ] {
        if all || entry.get(name).is_empty() {
            entry.set(name, &value);
        }
    }
}

/// All columns that there can be, those of the app first.
pub fn all_columns() -> impl Iterator<Item = (&'static str, &'static str)> {
    let made = MADE.iter().map(|m| (m.0, "Of the app"));
    // One of them stands for both.
    let some = fields::fields()
        .iter()
        .filter(|f| !f.name.ends_with("_INTL"));
    made.chain(some.map(|f| (f.name, f.group)))
}

/// Numbers stand at the right side of their column.
pub fn is_number(column: &str) -> bool {
    matches!(column, "MHZ" | "KM" | "BEARING" | "DXCC" | "CQZ" | "ITUZ")
        || fields::field(column).is_some_and(|f| matches!(f.kind, Kind::Number | Kind::Whole))
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Columns",
        "What the table shows of each contact. Choose a layout, or put in and take out columns. Every field of a logbook can be a column. A press on the name above a column sorts by it.",
    ),
    (
        "Views and filter",
        "A view shows contacts that belong together, such as those of a year or without a card. Fill in the filter to find others, and save it as a view of your own.",
    ),
    (
        DETAILS,
        "Everything about the chosen contact: who it was, what was worked before, cards and online logs, all fields, the QSL card and the place on the map.",
    ),
    (
        JOINED,
        "Whether a contact has to fit all conditions, or one of them is enough.",
    ),
    (
        LAYOUT_NAME,
        "Saves the columns as they are now under this name.",
    ),
    (
        VIEW_NAME,
        "Saves what is searched for now, and the layout, under this name.",
    ),
];

#[cfg(test)]
mod tests {
    use perfect_sdr_logbook::Filter;

    use super::*;

    #[test]
    fn the_layouts_have_columns_that_exist() {
        for (name, columns) in LAYOUTS {
            for column in columns {
                let known = fields::field(column).is_some() || MADE.iter().any(|m| m.0 == *column);
                assert!(known, "{name}: {column}");
            }
            let mut some = columns.to_vec();
            some.sort_unstable();
            some.dedup();
            assert_eq!(some.len(), columns.len(), "{name}");
        }
        for (name, query, layout) in VIEWS {
            assert!(Filter::read(query).problem().is_none(), "{name}");
            assert!(
                layout.is_empty() || LAYOUTS.iter().any(|l| l.0 == layout),
                "{name}"
            );
        }
    }

    #[test]
    fn sorts_as_people_expect() {
        assert!(rank("9".into()) < rank("10".into()));
        assert!(rank("-12".into()) < rank("-8".into()));
        assert!(rank("anna".into()) < rank("Bert".into()));
        assert!(rank("7".into()) < rank("Bert".into()));
        assert!(rank("Bert".into()) < rank(String::new()));
    }

    #[test]
    fn a_number_that_was_corrected_stays() {
        let countries = perfect_sdr_entity::Countries::default();
        let mut entry = Entry::default();
        place_of(&mut entry, &countries, "DL1ABC", false);
        assert_eq!((entry.get("DXCC"), entry.get("CONT")), ("230", "EU"));
        assert_eq!(
            (entry.get("COUNTRY"), entry.get("PFX")),
            ("Fed. Rep. of Germany", "DL1")
        );
        let mut entry = Entry::default();
        entry.set("DXCC", "248");
        place_of(&mut entry, &countries, "DL1ABC", false);
        assert_eq!((entry.get("DXCC"), entry.get("COUNTRY")), ("248", "Italy"));
        place_of(&mut entry, &countries, "DL1ABC", true);
        assert_eq!(entry.get("DXCC"), "230");
    }
}
