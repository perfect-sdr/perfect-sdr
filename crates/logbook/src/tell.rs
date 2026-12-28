// SPDX-License-Identifier: MPL-2.0

//! Tells other programs over UDP what happens in the logbook, in the forms that [`crate::link`] understands.
//!
//! [`Watch`] finds what has changed since it looked last, [`packet`] writes it down, and a [`Sender`] sends it. In the form
//! of N1MM new, changed and deleted contacts can be told. The text of ADIF only knows contacts, so only new ones go out.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

use crate::cabrillo::NOT_CLAIMED;
use crate::link::{MULTIPLIERS, POINTS, band_name};
use crate::{Contact, Fields, adif};

/// How a contact is written down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    N1mm,
    Adif,
}

impl Form {
    pub const ALL: [Form; 2] = [Form::N1mm, Form::Adif];

    pub fn label(self) -> &'static str {
        match self {
            Form::N1mm => "N1MM",
            Form::Adif => "ADIF",
        }
    }
}

/// A program that wants to know.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Target {
    pub address: SocketAddr,
    pub form: Form,
}

/// Reads `127.0.0.1:12060 192.168.1.5:2333/ADIF`. Those that do not name their form get the usual one.
pub fn targets(text: &str, usual: Form) -> Result<Vec<Target>, String> {
    let mut all: Vec<Target> = Vec::new();
    let words = text.split([' ', ',', ';']).filter(|w| !w.is_empty());
    for word in words {
        let (place, form) = match word.split_once('/') {
            None => (word, Some(usual)),
            Some((place, name)) => {
                let same = |f: &Form| f.label().eq_ignore_ascii_case(name);
                (place, Form::ALL.into_iter().find(same))
            }
        };
        let form = form.ok_or(format!(
            "{word} has to end with /N1MM, with /ADIF or with the port"
        ))?;
        // The only name that always means the same.
        let numbers = match place.strip_prefix("localhost:") {
            Some(port) => format!("127.0.0.1:{port}"),
            None => place.to_string(),
        };
        let address = numbers.parse::<SocketAddr>().ok();
        let address = address.filter(|a| a.port() > 0 && !a.ip().is_unspecified());
        let address = address.ok_or(format!(
            "{word} is no address with a port. Write it like this: 127.0.0.1:12060"
        ))?;
        if all.iter().all(|t| t.address != address) {
            all.push(Target { address, form });
        }
    }
    Ok(all)
}

/// The fields that a packet of N1MM is made of. When others change, such as the state at an online log, there is nothing
/// to tell.
const TOLD: [&str; 33] = [
    "CALL",
    "QSO_DATE",
    "TIME_ON",
    "FREQ",
    "FREQ_RX",
    "BAND",
    "BAND_RX",
    "MODE",
    "SUBMODE",
    "STATION_CALLSIGN",
    "OPERATOR",
    "RST_SENT",
    "RST_RCVD",
    "GRIDSQUARE",
    "NAME",
    "QTH",
    "COMMENT",
    "CONT",
    "PFX",
    "RX_PWR",
    "CONTEST_ID",
    "STX",
    "SRX",
    "STX_STRING",
    "SRX_STRING",
    "PRECEDENCE",
    "CHECK",
    "CQZ",
    NOT_CLAIMED,
    POINTS,
    MULTIPLIERS[0],
    MULTIPLIERS[1],
    MULTIPLIERS[2],
];

/// What has to be known about a contact to tell of a change later.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    sum: u64,
    pub call: String,
    moment: String,
}

impl Seen {
    fn new(fields: &Fields) -> Self {
        let text = |name: &str| fields.get(name).map_or("", String::as_str);
        let mut sum = DefaultHasher::new();
        for name in TOLD {
            text(name).hash(&mut sum);
        }
        Self {
            sum: sum.finish(),
            call: text("CALL").into(),
            moment: moment(text("QSO_DATE"), text("TIME_ON")),
        }
    }
}

/// What became of a contact.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    New,
    /// With how it was before.
    Changed(Seen),
    Deleted(Seen),
}

/// Looks for what is different in the logbook. That way it does not matter who has changed it, and how.
#[derive(Default)]
pub struct Watch(Option<HashMap<String, Seen>>);

impl Watch {
    /// The ids with what happened to them since the last time. The first time there is nothing to compare with.
    pub fn changes<'a>(
        &mut self,
        logbook: impl IntoIterator<Item = (&'a str, &'a Fields)>,
    ) -> Vec<(String, Change)> {
        let there = logbook.into_iter();
        let there: HashMap<String, Seen> = there.map(|(id, f)| (id.into(), Seen::new(f))).collect();
        let Some(mut before) = self.0.take() else {
            self.0 = Some(there);
            return Vec::new();
        };
        let mut changes = Vec::new();
        for (id, seen) in &there {
            match before.remove(id) {
                None => changes.push((id.clone(), Change::New)),
                Some(old) if old.sum != seen.sum => {
                    changes.push((id.clone(), Change::Changed(old)))
                }
                Some(_) => {}
            }
        }
        let gone = before.into_iter();
        changes.extend(gone.map(|(id, old)| (id, Change::Deleted(old))));
        self.0 = Some(there);
        // What is gone first, and otherwise in the order in which it happened on the air.
        changes.sort_by_cached_key(|(id, change)| {
            let is_there = !matches!(change, Change::Deleted(_));
            let moment = self.0.iter().find_map(|t| t.get(id));
            (is_there, moment.map(|s| s.moment.clone()), id.clone())
        });
        changes
    }
}

/// `2026-12-24 21:46:30`, as N1MM writes it.
fn moment(date: &str, time: &str) -> String {
    let part = |text: &str, from: usize| text.get(from..from + 2).unwrap_or("00").to_string();
    let (Some(year), true) = (date.get(..4), date.len() == 8) else {
        return String::new();
    };
    let (month, day) = (part(date, 4), part(date, 6));
    let (hour, minute, second) = (part(time, 0), part(time, 2), part(time, 4));
    format!("{year}-{month}-{day} {hour}:{minute}:{second}")
}

/// An id as N1MM has them: 32 letters and digits. One that came from there gets its old one back.
fn id_of(id: &str) -> String {
    let id = id
        .strip_prefix("n1mm-")
        .map_or(id.replace('-', ""), String::from);
    id.chars()
        .filter(|c| *c == '-' || c.is_ascii_alphanumeric())
        .collect()
}

/// The id of a contact of this app, if this one is from a program that got it from here.
pub fn own_id(id: &str) -> Option<String> {
    let id = id.strip_prefix("n1mm-")?;
    let own = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    own.then(|| [&id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]].join("-"))
}

/// What tells of this change, or nothing if this form has no words for it. `contact` is how it is now; one that is
/// deleted needs none. `made` is the version of the app and the time as `20261224 040610`.
pub fn packet(
    form: Form,
    id: &str,
    change: &Change,
    contact: &Contact,
    made: (&str, &str),
) -> Option<String> {
    let is_whole = contact.check().is_ok();
    match (form, change) {
        (Form::Adif, Change::New) if is_whole => Some(adif::export([contact], made.0, made.1)),
        (Form::Adif, _) => None,
        (_, Change::Deleted(old)) => {
            let mut xml = Xml::new("contactdelete");
            xml.add("app", PROGRAM);
            xml.add("timestamp", &old.moment);
            xml.add("call", &old.call);
            xml.add("contestnr", "0");
            xml.add("StationName", "");
            xml.add("ID", &id_of(id));
            Some(xml.end())
        }
        (_, Change::New) if is_whole => Some(n1mm("contactinfo", id, contact, None)),
        (_, Change::Changed(old)) if is_whole => {
            Some(n1mm("contactreplace", id, contact, Some(old)))
        }
        _ => None,
    }
}

const PROGRAM: &str = "Perfect SDR";

struct Xml(String, &'static str);

impl Xml {
    fn new(root: &'static str) -> Self {
        let head = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n";
        Self(format!("{head}<{root}>\n"), root)
    }

    fn add(&mut self, name: &str, value: &str) {
        let value = adif::escaped(value);
        self.0 += &format!("<{name}>{value}</{name}>\n");
    }

    fn end(self) -> String {
        format!("{}</{}>\n", self.0, self.1)
    }
}

/// The names are in the order in which N1MM writes them, because some programs only look for them in that order.
fn n1mm(root: &'static str, id: &str, c: &Contact, before: Option<&Seen>) -> String {
    let get = |name: &str| c.get(name).to_string();
    let or_none = |name: &str| {
        Some(get(name))
            .filter(|n| !n.is_empty())
            .unwrap_or("0".into())
    };
    // In tens of hertz.
    let tens = |hz: Option<f64>| hz.map_or(String::from("0"), |hz| format!("{:.0}", hz / 10.0));
    let (heard, sent) = (c.heard_frequency(), c.sent_frequency());
    let flag = |on: bool| if on { "1" } else { "0" }.to_string();
    let contest = match c.get("CONTEST_ID") {
        // This is what it calls a log without a contest.
        "" => "DX".into(),
        // It writes the names together, such as CQWWCW.
        name => name.replace('-', ""),
    };
    // The running number has a place of its own.
    let exchange = c.get("SRX_STRING");
    let is_number = |word: &str| {
        let number = word.parse::<u32>().ok();
        number.is_some() && number == c.get("SRX").parse().ok()
    };
    let exchange = match exchange.split_once(' ') {
        Some((first, rest)) if is_number(first) => rest,
        None if is_number(exchange) => "",
        _ => exchange,
    };
    let band = [c.get("BAND"), c.get("BAND_RX")];
    let band = band.into_iter().find(|b| !b.is_empty());
    let own = get("STATION_CALLSIGN");
    let mut xml = Xml::new(root);
    for (name, value) in [
        ("app", PROGRAM.to_string()),
        ("contestname", contest),
        ("contestnr", "0".into()),
        ("timestamp", moment(c.get("QSO_DATE"), c.get("TIME_ON"))),
        ("mycall", own.clone()),
        ("band", band.map_or(String::new(), band_name)),
        ("rxfreq", tens(heard.or(sent))),
        ("txfreq", tens(sent.or(heard))),
        ("operator", get("OPERATOR")),
        ("mode", c.mode().into()),
        ("call", get("CALL")),
        ("countryprefix", String::new()),
        ("wpxprefix", get("PFX")),
        ("stationprefix", own),
        ("continent", get("CONT")),
        ("snt", get("RST_SENT")),
        ("sntnr", or_none("STX")),
        ("rcv", get("RST_RCVD")),
        ("rcvnr", or_none("SRX")),
        ("gridsquare", get("GRIDSQUARE")),
        ("exchange1", exchange.into()),
        ("section", String::new()),
        ("comment", get("COMMENT")),
        ("qth", get("QTH")),
        ("name", get("NAME")),
        ("power", get("RX_PWR")),
        ("misctext", String::new()),
        ("zone", or_none("CQZ")),
        ("prec", get("PRECEDENCE")),
        ("ck", or_none("CHECK")),
        ("ismultiplier1", or_none(MULTIPLIERS[0])),
        ("ismultiplier2", or_none(MULTIPLIERS[1])),
        ("ismultiplier3", or_none(MULTIPLIERS[2])),
        ("points", or_none(POINTS)),
        ("radionr", "1".into()),
        ("run1run2", "1".into()),
        ("RoverLocation", String::new()),
        ("RadioInterfaced", "0".into()),
        ("NetworkedCompNr", "0".into()),
        ("IsOriginal", "True".into()),
        ("NetBiosName", String::new()),
        ("IsRunQSO", "0".into()),
        ("StationName", String::new()),
        ("ID", id_of(id)),
        ("IsClaimedQso", flag(c.get(NOT_CLAIMED).is_empty())),
        ("SentExchange", get("STX_STRING")),
    ] {
        xml.add(name, &value);
    }
    if let Some(before) = before {
        xml.add("oldtimestamp", &before.moment);
        xml.add("oldcall", &before.call);
    }
    xml.end()
}

/// Sends to one address.
pub struct Sender(UdpSocket, SocketAddr);

impl Sender {
    pub fn new(to: SocketAddr) -> Result<Self, String> {
        let any: SocketAddr = match to.is_ipv4() {
            true => (Ipv4Addr::UNSPECIFIED, 0).into(),
            false => (Ipv6Addr::UNSPECIFIED, 0).into(),
        };
        let socket = UdpSocket::bind(any).and_then(|socket| {
            // For an address that means all computers of a network.
            socket.set_broadcast(true)?;
            socket.set_nonblocking(true)?;
            // Only then the system tells when nobody is there.
            socket.connect(to)?;
            Ok(socket)
        });
        let wrong = |e| format!("Nothing can be sent to {to}: {e}");
        Ok(Self(socket.map_err(wrong)?, to))
    }

    pub fn send(&self, packet: &str) -> Result<(), String> {
        // An old problem would come up now, and the new packet would not go out.
        self.nobody_there();
        let sent = self.0.send(packet.as_bytes());
        sent.map(drop)
            .map_err(|e| format!("Nothing can be sent to {}: {e}", self.1))
    }

    /// Whether the last packet came back because no program listens there. Only the own computer and those nearby tell.
    pub fn nobody_there(&self) -> bool {
        let mut refused = false;
        // Some programs answer, which means nothing here.
        for _ in 0..100 {
            match self.0.recv(&mut [0; 64]) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    let kinds = [ErrorKind::ConnectionRefused, ErrorKind::ConnectionReset];
                    refused |= kinds.contains(&e.kind());
                }
                Ok(_) => {}
            }
        }
        refused
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use perfect_sdr_wait::arrives;

    use super::*;
    use crate::link::{News, understand};

    const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
    const MADE: (&str, &str) = ("1.0", "20261224 040610");

    fn contact(fields: &[(&str, &str)]) -> Contact {
        let mut c = Contact::default();
        for (name, text) in [
            ("CALL", "Q1ABC"),
            ("QSO_DATE", "20261224"),
            ("TIME_ON", "2146"),
            ("BAND", "20m"),
            ("FREQ", "14.07412"),
            ("MODE", "SSB"),
            ("SUBMODE", "USB"),
            ("STATION_CALLSIGN", "Q9XYZ"),
        ] {
            c.set(name, text);
        }
        for (name, text) in fields {
            c.set(name, text);
        }
        c
    }

    fn news(text: &str) -> News {
        let mut packet = understand(text.as_bytes()).unwrap();
        assert_eq!(packet.program, "Perfect SDR");
        assert!(packet.unknown.is_empty(), "{:?}", packet.unknown);
        assert_eq!(packet.news.len(), 1);
        packet.news.remove(0)
    }

    #[test]
    fn reads_addresses() {
        let text = "127.0.0.1:12060, 192.168.1.5:2333/adif;localhost:9 127.0.0.1:12060";
        let all = targets(text, Form::N1mm).unwrap();
        let all: Vec<_> = all
            .iter()
            .map(|t| (t.address.to_string(), t.form))
            .collect();
        assert_eq!(
            all,
            [
                ("127.0.0.1:12060".into(), Form::N1mm),
                ("192.168.1.5:2333".into(), Form::Adif),
                ("127.0.0.1:9".into(), Form::N1mm),
            ]
        );
        assert_eq!(targets(" ", Form::Adif).unwrap(), []);
        for wrong in [
            "127.0.0.1",
            "0.0.0.0:5",
            "127.0.0.1:0",
            "1.2.3.4:5/xml",
            "x:y",
        ] {
            let error = targets(wrong, Form::N1mm).unwrap_err();
            assert!(error.contains(wrong), "{error}");
        }
    }

    #[test]
    fn is_understood_by_the_other_end() {
        let plain = contact(&[
            ("COMMENT", "A <b> & \"c\""),
            ("NAME", "Zoë"),
            ("RX_PWR", "100"),
        ]);
        let split = contact(&[("FREQ_RX", "14.2"), ("BAND_RX", "20m")]);
        let contest = contact(&[
            ("TIME_ON", "214630"),
            ("CONTEST_ID", "CQ-WW-SSB"),
            ("STX", "5"),
            ("STX_STRING", "14"),
            ("SRX", "7"),
            ("SRX_STRING", "007 15"),
            ("CQZ", "15"),
            (POINTS, "3"),
            (MULTIPLIERS[1], "1"),
            (NOT_CLAIMED, "Y"),
        ]);
        for sent in [plain, split, contest] {
            let text = packet(Form::N1mm, ID, &Change::New, &sent, MADE).unwrap();
            let News::Logged(id, mut got) = news(&text) else {
                panic!("{text}")
            };
            assert_eq!(own_id(&id.unwrap()).as_deref(), Some(ID));
            // The seconds are always written.
            assert_eq!(got.time(), sent.time());
            got.set("TIME_ON", sent.get("TIME_ON"));
            assert_eq!(got, sent);
            let text = packet(Form::Adif, ID, &Change::New, &sent, MADE).unwrap();
            assert_eq!(news(&text), News::Logged(None, sent));
        }
    }

    #[test]
    fn finds_what_has_changed() {
        let mut watch = Watch::default();
        let look = |watch: &mut Watch, all: &[(&str, &Contact)]| {
            watch.changes(all.iter().map(|(id, c)| (*id, &c.fields)))
        };
        let first = contact(&[]);
        assert_eq!(look(&mut watch, &[(ID, &first)]), []);
        // What an online log says is nothing for others.
        let sent = contact(&[("LOTW_QSL_SENT", "Y")]);
        assert_eq!(look(&mut watch, &[(ID, &sent)]), []);
        let changed = contact(&[("CALL", "Q2ABC")]);
        let earlier = contact(&[("TIME_ON", "1000")]);
        let changes = look(&mut watch, &[(ID, &changed), ("n1mm-ab-1", &earlier)]);
        assert_eq!(changes[0], ("n1mm-ab-1".into(), Change::New));
        let (id, change) = &changes[1];
        let text = packet(Form::N1mm, id, change, &changed, MADE).unwrap();
        assert!(text.contains("<oldcall>Q1ABC</oldcall>"), "{text}");
        assert!(text.contains("<oldtimestamp>2026-12-24 21:46:00<"));
        assert!(matches!(news(&text), News::Replaced(_, c) if c.get("CALL") == "Q2ABC"));
        assert_eq!(packet(Form::Adif, id, change, &changed, MADE), None);

        let changes = look(&mut watch, &[(ID, &changed)]);
        let [(id, change @ Change::Deleted(_))] = changes.as_slice() else {
            panic!("{changes:?}")
        };
        let text = packet(Form::N1mm, id, change, &Contact::default(), MADE).unwrap();
        assert_eq!(news(&text), News::Deleted("n1mm-ab-1".into()));
        assert!(text.contains("<call>Q1ABC</call>"));
    }

    #[test]
    fn sends_and_notices_that_nobody_is_there() {
        let program = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sender = Sender::new(program.local_addr().unwrap()).unwrap();
        sender.send("one").unwrap();
        arrives(&program, Duration::from_secs(10)).unwrap();
        assert_eq!(program.recv(&mut [0; 9]).unwrap(), 3);
        assert!(!sender.nobody_there());
        drop(program);
        sender.send("two").unwrap();
        // Not every system tells it, but none may refuse to go on.
        std::thread::sleep(Duration::from_millis(50));
        let told = sender.nobody_there();
        assert!(told || !cfg!(target_os = "linux"));
        sender.send("three").unwrap();
        sender.send("four").unwrap();
    }
}
