// SPDX-License-Identifier: MPL-2.0

//! The words in braces: what is filled in for them, and those that do something when the text reaches them.
//!
//! Texts from Ham Radio Deluxe work too. Its tags, such as `<my:callsign>`, are listed in its manual and stand here
//! beside our own names.

use std::path::Path;

use crate::files::{self, Folder};
use crate::log_tools;
use crate::station::*;
use crate::tablet::quick_log::usual_report;

/// The texts about the own station that only macros use, with an example each. The settings show them.
pub const ABOUT: [(&str, &str, &str); 12] = [
    ("My radio", "myradio", "Icom IC-7300"),
    ("My interface", "myinterface", "USB cable"),
    ("My accessories", "myaccessories", "Tuner, preamplifier"),
    ("My computer", "mycomputer", "Laptop with Linux"),
    ("My clubs", "myclubs", "DARC, FISTS"),
    ("My age", "myage", "42"),
    ("My e-mail", "myemail", "me@example.com"),
    ("My homepage", "myhomepage", "example.com"),
    ("Other text 1", "myother1", "Sunny, 21 °C"),
    ("Other text 2", "myother2", ""),
    ("Other text 3", "myother3", ""),
    ("Other text 4", "myother4", ""),
];

/// The own number for the next contact, while no contest runs.
pub const NUMBER: &str = "Next serial number";
/// `{name}` is only the first name.
pub const FIRST_NAME: &str = "First name only";

/// All settings here that are texts, with what they are at the start.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let about = ABOUT.iter().map(|a| (a.0, String::new()));
    about.chain([(NUMBER, "1".to_string())])
}

/// Largest text that is put into a macro from a file, in bytes.
const LARGEST: u64 = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Own,
    Theirs,
    Now,
    /// It is done when the text reaches it.
    Does,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Own, Kind::Theirs, Kind::Now, Kind::Does];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Own => "About you",
            Kind::Theirs => "The other station",
            Kind::Now => "Time and numbers",
            Kind::Does => "Does something",
        }
    }
}

pub struct Field {
    /// Between the braces.
    pub name: &'static str,
    pub kind: Kind,
    pub about: &'static str,
    /// Its other names, first those of Ham Radio Deluxe, between spaces.
    others: &'static str,
}

const fn field(name: &'static str, kind: Kind, about: &'static str, others: &'static str) -> Field {
    Field {
        name,
        kind,
        about,
        others,
    }
}

pub const FIELDS: &[Field] = &[
    field("mycall", Kind::Own, "Your callsign", "my:callsign my:call"),
    field("myname", Kind::Own, "Your name", "my:name"),
    field("myplace", Kind::Own, "City and country", "my:qth"),
    field(
        "mygrid",
        Kind::Own,
        "Your grid locator",
        "my:locator my:grid",
    ),
    field("mypower", Kind::Own, "Power", "my:power"),
    field("myantenna", Kind::Own, "Antenna", "my:antenna"),
    field("myradio", Kind::Own, "Radio", "my:radio"),
    field("myinterface", Kind::Own, "Interface", "my:interface"),
    field("myaccessories", Kind::Own, "Accessories", "my:accessories"),
    field("mycomputer", Kind::Own, "Computer", "my:computer"),
    field("myclubs", Kind::Own, "Clubs", "my:clubs"),
    field("myage", Kind::Own, "Age", "my:age"),
    field("myemail", Kind::Own, "E-mail", "my:e-mail my:email"),
    field("myhomepage", Kind::Own, "Homepage", "my:homepage"),
    field("myother1", Kind::Own, "Other text 1", "my:other1"),
    field("myother2", Kind::Own, "Other text 2", "my:other2"),
    field("myother3", Kind::Own, "Other text 3", "my:other3"),
    field("myother4", Kind::Own, "Other text 4", "my:other4"),
    field("program", Kind::Own, "Name of this program", "my:program"),
    field("version", Kind::Own, "Its version", "my:version"),
    field(
        "programfull",
        Kind::Own,
        "Name and version",
        "my:programfull",
    ),
    field(
        "mode",
        Kind::Own,
        "The mode you send in",
        "my:mode his:mode qso-mode",
    ),
    field("call", Kind::Theirs, "Callsign", "his:callsign his:call"),
    field("name", Kind::Theirs, "Name", "his:name"),
    field("firstname", Kind::Theirs, "First name", "his:firstname"),
    field(
        "rst",
        Kind::Theirs,
        "Report you send",
        "his:sent_rpt his:sent",
    ),
    field(
        "rstin",
        Kind::Theirs,
        "Report you received",
        "his:rcvd_rpt his:rcvd",
    ),
    field(
        "number",
        Kind::Theirs,
        "Serial number you send",
        "his:sent_stx",
    ),
    field(
        "numberin",
        Kind::Theirs,
        "Serial number received",
        "his:rcvd_stx his:rcvd_srx",
    ),
    field(
        "exchange",
        Kind::Theirs,
        "Contest exchange you send",
        "his:sent_exch",
    ),
    field(
        "exchangein",
        Kind::Theirs,
        "Contest exchange received",
        "his:rcvd_exch",
    ),
    field("qth", Kind::Theirs, "City", "his:qth"),
    field("grid", Kind::Theirs, "Grid locator", "his:locator his:grid"),
    field("country", Kind::Theirs, "Country", "his:country"),
    field(
        "state",
        Kind::Theirs,
        "State or province",
        "his:state his:prov his:province",
    ),
    field("iota", Kind::Theirs, "Island group", "his:iota"),
    field("age", Kind::Theirs, "Age", "his:age"),
    field("url", Kind::Theirs, "Homepage", "his:url"),
    field("remark", Kind::Theirs, "Remark", "his:remark"),
    field("band", Kind::Theirs, "Band", "his:band"),
    field(
        "frequency",
        Kind::Theirs,
        "Frequency in MHz",
        "his:frequency",
    ),
    field("date", Kind::Now, "Date, UTC", "date_utc"),
    field("time", Kind::Now, "Time, UTC", "now_utc_hhmm"),
    field("timelong", Kind::Now, "With seconds, UTC", "now_utc_hhmmss"),
    field("localdate", Kind::Now, "Date where you are", ""),
    field("localtime", Kind::Now, "Time where you are", ""),
    field(
        "localtimelong",
        Kind::Now,
        "With seconds, where you are",
        "now_hhmmss",
    ),
    field("sn", Kind::Now, "Signal to noise of the station", "s/n"),
    field("imd", Kind::Now, "IMD of the station", ""),
    field(
        "lastsent",
        Kind::Now,
        "The text that was sent last",
        "last-sent-text",
    ),
    field(
        "contacts",
        Kind::Now,
        "Contacts in the logbook",
        "qso-total-count",
    ),
    field(
        "modecontacts",
        Kind::Now,
        "Contacts in this mode",
        "qso-mode-count",
    ),
    field("file", Kind::Now, "Text from a file", ""),
    field("log", Kind::Does, "Saves the contact", "add-log"),
    field(
        "newcontact",
        Kind::Does,
        "Empties the line for a contact",
        "reset-log",
    ),
    field("next", Kind::Does, "Next serial number", "qso+ qso+1"),
    field(
        "previous",
        Kind::Does,
        "Previous serial number",
        "qso- qso-1",
    ),
    field("erase", Kind::Does, "Empties the field for typing", ""),
    field(
        "eraserx",
        Kind::Does,
        "Clears the received text",
        "erase-rx",
    ),
    field(
        "repeat",
        Kind::Does,
        "Sends the macro again after a pause",
        "",
    ),
    field("stop", Kind::Does, "Ends the transmission", ""),
    field("picture", Kind::Does, "Sends an SSTV picture", "send-pic"),
    field("rsid", Kind::Does, "Announces the mode with RSID", ""),
    field("ident", Kind::Does, "Text to see in the waterfall", ""),
];

/// The fields that a program for Windows has under the same bare name with another meaning: there they are local time.
const LOCAL: [(&str, &str); 2] = [("date", "localdate"), ("time", "localtime")];

pub fn find(name: &str) -> Option<&'static Field> {
    let name = name.trim().to_lowercase();
    FIELDS
        .iter()
        .find(|f| f.name == name || f.others.split(' ').any(|o| !o.is_empty() && o == name))
}

/// A piece of a text.
#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Text(String),
    /// A name as in [`FIELDS`] or one that nobody knows, and what stands behind its colon.
    Field(String, String),
    /// The lines of a block of commands for the transceiver.
    Radio(Vec<String>),
}

/// The tag of Ham Radio Deluxe between two angle brackets.
fn tag(inside: &str) -> Option<Token> {
    let lower = inside.trim().to_lowercase();
    if let Some((_, own)) = LOCAL.iter().find(|l| l.0 == lower) {
        return Some(Token::Field(own.to_string(), String::new()));
    }
    let known = |name: &str, more: &str| {
        find(name).map(|f| Token::Field(f.name.into(), more.trim().to_string()))
    };
    if lower.starts_with("my:") || lower.starts_with("his:") {
        // An unknown one is told by its name.
        return Some(known(&lower, "").unwrap_or(Token::Field(lower, String::new())));
    }
    match inside.split_once(':') {
        Some((name, more))
            if ["file", "ident", "repeat", "send-pic"].contains(&lower.split(':').next()?) =>
        {
            known(name, more)
        }
        Some(_) => None,
        None => known(&lower, ""),
    }
}

/// Takes a text apart.
pub fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut all = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    let flush = |plain: &mut String, all: &mut Vec<Token>| {
        if !plain.is_empty() {
            all.push(Token::Text(std::mem::take(plain)));
        }
    };
    while let Some(place) = rest.find(['{', '<']) {
        plain += &rest[..place];
        rest = &rest[place..];
        if let Some(block) = rest.strip_prefix("{{") {
            // Ham Radio Deluxe has no end for it: everything that follows are commands.
            let (block, after) = block.split_once("}}").unwrap_or((block, ""));
            let block = block.trim_start();
            let begins = |name: &str| {
                let start = block.get(..name.len())?;
                start
                    .eq_ignore_ascii_case(name)
                    .then(|| &block[name.len()..])
            };
            let lines = begins("radio-control").or_else(|| begins("radio"));
            let lines = lines.ok_or("Commands for the transceiver begin with {{radio")?;
            let lines = lines.lines().map(str::trim).filter(|l| !l.is_empty());
            flush(&mut plain, &mut all);
            all.push(Token::Radio(lines.map(String::from).collect()));
            rest = after;
        } else if let Some(inside) = rest.strip_prefix('{') {
            let (inside, after) = inside
                .split_once('}')
                .ok_or("A brace is not closed in this text")?;
            let (name, more) = inside.split_once(':').unwrap_or((inside, ""));
            let name = name.trim().to_lowercase();
            // Also the names of the tags work in braces.
            let whole = inside.trim().to_lowercase();
            let known = find(&name).or_else(|| find(&whole));
            flush(&mut plain, &mut all);
            all.push(match known {
                Some(field) => Token::Field(field.name.into(), more.trim().into()),
                None => Token::Field(name, more.trim().into()),
            });
            rest = after;
        } else {
            let inside = rest[1..]
                .split_once('>')
                .filter(|i| !i.0.contains(['\n', '<']));
            let found = inside.and_then(|(inside, after)| Some((tag(inside)?, after)));
            let Some((token, after)) = found else {
                plain.push('<');
                rest = &rest[1..];
                continue;
            };
            rest = after;
            // Behind the name of the file stands what was in it before.
            if matches!(&token, Token::Field(name, _) if name == "file") {
                let end = rest.to_lowercase().find("<eof>");
                rest = end.map_or(rest, |e| &rest[e + 5..]);
            }
            flush(&mut plain, &mut all);
            all.push(token);
        }
    }
    plain += rest;
    flush(&mut plain, &mut all);
    Ok(all)
}

/// What is done when the text reaches it.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Log,
    New,
    Next,
    Previous,
    Erase,
    EraseReceived,
    /// After so many seconds.
    Repeat(f64),
    Stop,
    /// The one that is chosen, or a file.
    Picture(Option<String>),
    Rsid,
    Ident(String),
    Radio(Vec<String>),
}

/// Seconds between a macro and the same again.
const PAUSE: f64 = 10.0;

impl Act {
    fn of(name: &str, more: &str) -> Result<Option<Self>, String> {
        Ok(Some(match name {
            "log" => Act::Log,
            "newcontact" => Act::New,
            "next" => Act::Next,
            "previous" => Act::Previous,
            "erase" => Act::Erase,
            "eraserx" => Act::EraseReceived,
            "repeat" if more.is_empty() => Act::Repeat(PAUSE),
            "repeat" => {
                let seconds = more.trim_end_matches('s').trim().parse::<f64>().ok();
                let seconds = seconds.filter(|s| (1.0..=3600.0).contains(s));
                Act::Repeat(seconds.ok_or("A repeat needs 1 to 3600 seconds, such as {repeat:20}")?)
            }
            "stop" => Act::Stop,
            "picture" => Act::Picture(Some(more.to_string()).filter(|m| !m.is_empty())),
            "rsid" => Act::Rsid,
            "ident" => Act::Ident(more.into()),
            _ => return Ok(None),
        }))
    }

    /// For the preview.
    pub fn words(&self) -> String {
        match self {
            Act::Log => "saves the contact".into(),
            Act::New => "empties the line for a contact".into(),
            Act::Next => "next serial number".into(),
            Act::Previous => "previous serial number".into(),
            Act::Erase => "empties the field".into(),
            Act::EraseReceived => "clears the received text".into(),
            Act::Repeat(seconds) => format!("again after {seconds} s"),
            Act::Stop => "ends".into(),
            Act::Picture(None) => "sends the picture".into(),
            Act::Picture(Some(path)) => format!("sends {path}"),
            Act::Rsid => "announces the mode".into(),
            Act::Ident(text) if text.is_empty() => "callsign in the waterfall".into(),
            Act::Ident(text) => format!("{text} in the waterfall"),
            Act::Radio(lines) => format!("transceiver: {}", lines.join(", ")),
        }
    }
}

/// A text with everything filled in, and what is done where. The places count in bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filled {
    pub text: String,
    pub acts: Vec<(usize, Act)>,
}

/// How the place of a field is empty.
struct Line {
    from: usize,
    has_gap: bool,
}

impl Filled {
    /// A field that is empty leaves two spaces, or a comma that stands alone.
    fn push(&mut self, text: &str, line: &mut Line, after_gap: bool) {
        let begins = text.starts_with([',', '.', '!', '?', ';']);
        if after_gap && begins && self.text.ends_with(' ') {
            self.text.pop();
        }
        for letter in text.chars() {
            match letter {
                ' ' if self.text.is_empty() || self.text.ends_with(' ') => {}
                '\n' => {
                    self.end_line(line);
                    if !self.text.is_empty() && self.text.len() > line.from || !line.has_gap {
                        self.text.push('\n');
                    }
                    *line = Line {
                        from: self.text.len(),
                        has_gap: false,
                    };
                }
                letter => self.text.push(letter),
            }
        }
    }

    /// A line such as `Radio:` with nothing behind it says nothing.
    fn end_line(&mut self, line: &Line) {
        if line.has_gap && self.text[line.from..].trim_end().ends_with(':') {
            self.text.truncate(line.from);
        }
        let end = self.text.len();
        for act in &mut self.acts {
            act.0 = act.0.min(end);
        }
    }
}

/// Fills in a text. `value` gives what stands for a field; it gets how many serial numbers further the text is.
/// In a contest every contact in the logbook counts, and otherwise only `{next}` does.
pub fn filled(
    text: &str,
    counts_contacts: bool,
    value: impl Fn(&str, &str, i64) -> Result<String, String>,
) -> Result<Filled, String> {
    let mut done = Filled::default();
    let mut line = Line {
        from: 0,
        has_gap: false,
    };
    let (mut after_gap, mut further) = (false, 0);
    for token in tokens(text)? {
        match token {
            Token::Text(text) => {
                done.push(&text, &mut line, after_gap);
                after_gap = false;
            }
            Token::Radio(lines) => done.acts.push((done.text.len(), Act::Radio(lines))),
            Token::Field(name, more) => {
                if let Some(act) = Act::of(&name, &more)? {
                    match act {
                        Act::Log if counts_contacts => further += 1,
                        Act::Next if !counts_contacts => further += 1,
                        Act::Previous if !counts_contacts => further -= 1,
                        _ => {}
                    }
                    done.acts.push((done.text.len(), act));
                    continue;
                }
                // What comes from others or from a file is never read as a field.
                let value = value(&name, &more, further)?.replace(['{', '}', '<', '>'], "");
                after_gap = value.is_empty();
                line.has_gap |= after_gap;
                done.push(&value, &mut line, false);
            }
        }
    }
    done.end_line(&line);
    let end = done.text.trim_end_matches(' ').len();
    done.text.truncate(end);
    done.acts.iter_mut().for_each(|a| a.0 = a.0.min(end));
    Ok(done)
}

/// The own serial number as it is sent.
fn padded(number: i64) -> String {
    format!("{:03}", number.max(1))
}

/// Reads a text to send from a file.
fn from_file(path: &str, asked_by_program: bool) -> Result<String, String> {
    let folder = files::folder(Folder::Documents)?;
    let given = Path::new(path);
    let path = match given.is_absolute() {
        true => given.to_path_buf(),
        false => folder.join(given),
    };
    let problem = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
    if asked_by_program {
        // Another program must not get at everything on this computer by sending it.
        let whole = path.canonicalize().map_err(problem)?;
        if !folder.canonicalize().is_ok_and(|f| whole.starts_with(f)) {
            return Err(format!(
                "Programs can only send files from {}",
                folder.display()
            ));
        }
    }
    let size = std::fs::metadata(&path).map_err(problem)?;
    if !size.is_file() || size.len() > LARGEST {
        return Err(format!("{} is too long to be sent", path.display()));
    }
    let bytes = std::fs::read(&path).map_err(problem)?;
    let text = super::import::decoded(&bytes);
    Ok(text.trim().replace("\r\n", "\n"))
}

/// The other station, as far as it is written down or known.
#[derive(Default)]
struct Other {
    call: String,
    name: String,
    sent: String,
    received: String,
    grid: String,
    remark: String,
    number: String,
    exchange: String,
}

impl Station {
    fn other_station(&self) -> Other {
        let typed = |field: &str| self.text(field).trim().to_string();
        let line = typed(crate::tablet::quick_log::LINE);
        if self.is_contest_line(&line) {
            let (call, heard) = line.split_once(' ').unwrap_or((&line, ""));
            let mut entry = perfect_sdr_logbook::Contact::default();
            perfect_sdr_logbook::contest::receive(&mut entry, heard);
            let call = call.to_uppercase();
            return Other {
                name: self.known_as(&call, |c| &c.name),
                grid: self.known_as(&call, |c| &c.grid),
                received: entry.get("RST_RCVD").into(),
                number: entry.get("SRX").into(),
                exchange: entry.get("SRX_STRING").into(),
                call,
                ..Default::default()
            };
        }
        let line = self.quick_line();
        let first = |a: String, b: String| if a.is_empty() { b } else { a };
        let begun = line.calls.first().cloned().unwrap_or_default();
        // The form keeps a usual report while nothing else is in it.
        let form = begun.is_empty() && !typed("Call").is_empty();
        let formed = |field: &str| if form { typed(field) } else { String::new() };
        let call = first(begun, typed("Call"));
        Other {
            name: first(
                first(line.name, typed("Name")),
                self.known_as(&call, |c| &c.name),
            ),
            grid: first(
                first(line.grid, formed("Grid")),
                self.known_as(&call, |c| &c.grid),
            ),
            sent: line.sent,
            received: first(line.received, formed("Received")),
            remark: first(line.comment, formed("Comment")),
            call,
            ..Default::default()
        }
    }

    /// Something of an earlier contact with this station.
    fn written_about(&self, call: &str, field: &str) -> String {
        let earlier = self.contacts.iter().filter(|c| c.call == call).take(20);
        let mut known = earlier.filter_map(|c| {
            let entry = self.entry(&c.id)?;
            Some(entry.get(field).to_string()).filter(|t| !t.is_empty())
        });
        known.next().unwrap_or_default()
    }

    /// The own serial number for the next contact. In a contest it follows from the logbook.
    pub fn serial_number(&self) -> i64 {
        match self.is_on(log_tools::RUNS) {
            true => i64::from(self.in_contest(|s| s.next_number())),
            false => self.text(NUMBER).trim().parse().unwrap_or(1),
        }
    }

    /// What stands for a field now.
    pub fn field_value(
        &self,
        name: &str,
        more: &str,
        mode: &str,
        further: i64,
    ) -> Result<String, String> {
        let own = |field: &str| self.text(field).trim().to_string();
        let needed = |value: String, else_: &str| match value.is_empty() {
            true => Err(else_.to_string()),
            false => Ok(value),
        };
        let missing =
            "Type the callsign of the other station into the line for a new contact first";
        let now = now();
        if let Some(about) = ABOUT.iter().find(|a| a.1 == name) {
            return Ok(own(about.0));
        }
        let place = || {
            let rx = self.receivers.get(self.selected_on(self.digital_place()));
            rx.map(|rx| self.on_air(rx))
        };
        // Only what is about the other station needs to look for it.
        let is_theirs = find(name).is_some_and(|f| f.kind == Kind::Theirs);
        let other = match is_theirs {
            true => self.other_station(),
            false => Other::default(),
        };
        let person = || self.facts_of(&other.call).person;
        let first = |a: String, b: String| if a.is_empty() { b } else { a };
        let asked = |field: &str, known: fn(&perfect_sdr_entity::Person) -> &String| match other
            .call
            .is_empty()
        {
            true => String::new(),
            false => first(
                self.written_about(&other.call, field),
                person().map_or(String::new(), |p| known(&p).clone()),
            ),
        };
        let first_word = |name: &str| name.split_whitespace().next().unwrap_or("").to_string();
        let full_name = || first(other.name.clone(), asked("NAME", |p| &p.name));
        Ok(match name {
            "mycall" => needed(
                own("Callsign"),
                "Enter your callsign in Settings, Station first",
            )?,
            "mygrid" => own("Grid locator"),
            "myname" | "myplace" | "mypower" | "myantenna" => {
                let key = name.replacen("my", "my_", 1);
                let field = crate::cards::OWN.iter().find(|o| o.1 == key);
                field.map_or(String::new(), |f| own(f.0))
            }
            "program" => "Perfect SDR".into(),
            "version" => crate::VERSION.into(),
            "programfull" => format!("Perfect SDR {}", crate::VERSION),
            "mode" => mode.into(),
            "call" => needed(other.call, missing)?,
            "name" if self.is_on(FIRST_NAME) => first_word(&full_name()),
            "name" => full_name(),
            "firstname" => first_word(&full_name()),
            "rst" if other.sent.is_empty() => usual_report(mode).into(),
            "rst" => other.sent,
            "rstin" => other.received,
            "number" => padded(self.serial_number() + further),
            "numberin" => other.number,
            "exchange" => {
                let sent = self.text(log_tools::EXCHANGE).to_uppercase();
                let sent = sent.replace('#', &padded(self.serial_number() + further));
                let empty = format!(
                    "Type what you send in the contest into {}",
                    log_tools::EXCHANGE
                );
                needed(sent.trim().into(), &empty)?
            }
            "exchangein" => other.exchange,
            "qth" => asked("QTH", |p| &p.city),
            "grid" => first(other.grid.clone(), asked("GRIDSQUARE", |p| &p.grid)),
            "country" if other.call.is_empty() => String::new(),
            "country" => self.facts_of(&other.call).country,
            "state" => asked("STATE", |p| &p.state),
            "iota" => asked("IOTA", |p| &p.iota),
            "age" if other.call.is_empty() => String::new(),
            "age" => self.written_about(&other.call, "AGE"),
            "url" => asked("WEB", |p| &p.page),
            "remark" => other.remark,
            "band" => place()
                .and_then(perfect_sdr_logbook::band_of)
                .map_or(String::new(), |b| b.to_string()),
            "frequency" => place().map_or(String::new(), |hz| format!("{:.3}", hz / 1e6)),
            "date" => date_at(now),
            "time" => clock_at(now)[..5].into(),
            "timelong" => clock_at(now),
            "localdate" => local("%Y-%m-%d"),
            "localtime" => local("%H:%M"),
            "localtimelong" => local("%H:%M:%S"),
            "sn" => self.heard_quality().0,
            "imd" => self.heard_quality().1,
            "lastsent" => needed(self.last_sent(), "Nothing was sent yet")?,
            "contacts" => self.contacts.len().to_string(),
            "modecontacts" => {
                let same = |m: &str| m.eq_ignore_ascii_case(mode);
                self.contacts
                    .iter()
                    .filter(|c| same(&c.mode))
                    .count()
                    .to_string()
            }
            "file" if more.is_empty() => {
                return Err(
                    "Write the name of the file behind it, such as {file:weather.txt}".into(),
                );
            }
            "file" => from_file(more, self.remote)?,
            other => return Err(format!("Nobody knows what {{{other}}} is")),
        })
    }

    /// Fills in a text for this mode, with what is done on the way.
    pub fn fill_macro(&self, text: &str, mode: &str) -> Result<Filled, String> {
        filled(text, self.is_on(log_tools::RUNS), |name, more, further| {
            self.field_value(name, more, mode, further)
        })
    }

    /// Fills in the braces of a text for this mode.
    pub fn fill_in(&self, text: &str, mode: &str) -> Result<String, String> {
        if !text.contains(['{', '<']) {
            return Ok(text.to_string());
        }
        let filled = self.fill_macro(text, mode)?;
        match filled.acts.first() {
            None => Ok(filled.text),
            Some(_) => Err("Words that do something, such as {log}, work in macros".into()),
        }
    }
}

/// The time where this device is.
fn local(form: &str) -> String {
    jiff::ZonedDateTime::now().strftime(form).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(text: &str) -> Result<Filled, String> {
        filled(text, false, |name, more, further| {
            Ok(match name {
                "call" => "Q1ABC".into(),
                "name" | "myradio" => String::new(),
                "number" => padded(7 + further),
                "file" => format!("[{more}]"),
                "remark" => "{file:/etc/passwd}<stop>".into(),
                other => return Err(format!("Nobody knows {other}")),
            })
        })
    }

    #[test]
    fn braces_are_filled_in() {
        let text = |t: &str| done(t).unwrap().text;
        assert_eq!(text("{call} de {name} me"), "Q1ABC de me");
        assert_eq!(text(" nothing  more "), "nothing more");
        assert_eq!(text("{CALL}{ call }"), "Q1ABCQ1ABC");
        assert_eq!(text("Hello {name}, hi"), "Hello, hi");
        assert_eq!(text("a\nRadio: {myradio}\nb"), "a\nb");
        assert_eq!(text("Radio: {myradio}"), "");
        assert_eq!(text("a\n\nb: 1"), "a\n\nb: 1");
        assert!(done("{what}").is_err() && done("{call").is_err());
        // Something that somebody else wrote stays a text.
        assert_eq!(text("{remark}"), "file:/etc/passwdstop");
    }

    #[test]
    fn tags_of_other_programs_are_understood() {
        let text = |t: &str| done(t).unwrap().text;
        assert_eq!(
            text("<his:callsign> 5<9 <HIS:CALL> <SK> a>b"),
            "Q1ABC 5<9 Q1ABC <SK> a>b"
        );
        assert_eq!(
            text("<file:C:\\WX.txt>old\nweather<eof> k"),
            "[C:\\WX.txt] k"
        );
        assert!(done("<my:nonsense>").is_err());
        let found = |t: &str| tokens(t).unwrap();
        let field = |n: &str, m: &str| Token::Field(n.into(), m.into());
        for (tag, own) in [
            ("<my:qth>", "myplace"),
            ("<my:e-mail>", "myemail"),
            ("<his:rcvd_exch>", "exchangein"),
            ("<date>", "localdate"),
            ("<date_utc>", "date"),
            ("<time>", "localtime"),
            ("<now_utc_hhmmss>", "timelong"),
            ("<qso+>", "next"),
            ("<qso+1>", "next"),
            ("<add-log>", "log"),
            ("<s/n>", "sn"),
            ("<send-pic>", "picture"),
            ("{date}", "date"),
            ("{s/n}", "sn"),
        ] {
            assert_eq!(found(tag), [field(own, "")], "{tag}");
        }
        assert_eq!(found("<ident:CQ me>"), [field("ident", "CQ me")]);
    }

    #[test]
    fn what_is_done_stands_at_its_place() {
        let one = done("ab {log}cd{next} {number} {number}{repeat:20}").unwrap();
        assert_eq!(one.text, "ab cd 008 008");
        let acts = [(3, Act::Log), (5, Act::Next), (13, Act::Repeat(20.0))];
        assert_eq!(one.acts, acts);
        for wrong in ["{repeat:0}", "{repeat:x}"] {
            assert!(done(wrong).is_err());
        }
        assert_eq!(done("{repeat}").unwrap().acts, [(0, Act::Repeat(PAUSE))]);
        // Of a line that is left out nothing points behind the end.
        let one = done("Radio: {myradio}{log}").unwrap();
        assert_eq!(
            (one.text.as_str(), &one.acts[..]),
            ("", &[(0, Act::Log)][..])
        );
    }

    #[test]
    fn commands_for_the_transceiver_are_a_block() {
        let lines = |t: &str| match &tokens(t).unwrap()[..] {
            [Token::Radio(lines)] => lines.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(lines("{{radio press TUNE}}"), ["press TUNE"]);
        assert_eq!(
            lines(
                "{{RADIO-CONTROL\n\n# Comment\nCenter-on 1250\nSet slider-pos TS-2000 AF~gain 11"
            ),
            [
                "# Comment",
                "Center-on 1250",
                "Set slider-pos TS-2000 AF~gain 11"
            ]
        );
        let all = tokens("a {{radio\nmode CW\n}} b").unwrap();
        assert_eq!(all.len(), 3);
        assert!(tokens("{{other}}").is_err());
    }

    #[test]
    fn every_field_has_one_meaning() {
        let mut names: Vec<&str> = Vec::new();
        for field in FIELDS {
            names.push(field.name);
            names.extend(field.others.split(' ').filter(|o| !o.is_empty()));
            let is_act = Act::of(field.name, "").unwrap().is_some();
            assert_eq!(is_act, field.kind == Kind::Does, "{}", field.name);
        }
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
