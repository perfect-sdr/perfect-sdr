// SPDX-License-Identifier: MPL-2.0

//! Contacts that other programs on the same computer or in the network send while they log them.
//!
//! WSJT-X, JTDX and MSHV send their own packets over UDP, N1MM and others that learnt from it send XML, and several can
//! send the plain text of ADIF, JTAlert among them. All of it is understood on every port.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use perfect_sdr_wait::arrives;

use crate::cabrillo::NOT_CLAIMED;
use crate::contest::padded;
use crate::{Contact, adif, band_of, fields};

/// Where the programs send to unless told otherwise: WSJT-X, its second server for ADIF, and N1MM.
pub const PORTS: [u16; 3] = [2237, 2333, 12060];

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The program is there, but nothing was logged.
    Heard,
    /// Some programs give their contacts an id, to change them later.
    Logged(Option<String>, Contact),
    /// The contact with this id is another one now.
    Replaced(String, Contact),
    Deleted(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    /// What the program calls itself, such as "WSJT-X".
    pub program: String,
    pub news: Vec<News>,
}

/// Nothing for a packet that is none of those.
pub fn understand(packet: &[u8]) -> Option<Packet> {
    if packet.starts_with(&MAGIC) {
        return qt(packet);
    }
    let text = String::from_utf8_lossy(packet);
    let low = text.to_ascii_lowercase();
    if low.contains("<eor>") {
        let read = adif::read(packet).ok()?;
        let mut program = String::from("ADIF");
        if let Some(name) = header(&text, "PROGRAMID") {
            program = name;
        }
        let logged = |fields| News::Logged(None, Contact { fields });
        let news = read.into_iter().map(logged).collect();
        return Some(Packet { program, news });
    }
    xml(&text)
}

/// A field in front of the contacts.
fn header(text: &str, name: &str) -> Option<String> {
    let start = text.to_ascii_uppercase().find(&format!("<{name}:"))?;
    let (length, rest) = text[start..].split_once('>')?;
    let length = length.split(':').nth(1)?.parse().ok()?;
    Some(rest.get(..length)?.trim().to_string()).filter(|n| !n.is_empty())
}

// WSJT-X

const MAGIC: [u8; 4] = [0xad, 0xbc, 0xcb, 0xda];
const LOGGED: u32 = 5;
const LOGGED_ADIF: u32 = 12;

/// Reads values as Qt writes them. Older versions leave out the last fields, which are empty then.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (value, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*value)
    }

    fn number(&mut self) -> Option<u32> {
        self.take().map(u32::from_be_bytes)
    }

    fn text(&mut self) -> String {
        // A text that is none has the highest length there is.
        let length = self.number().filter(|l| *l != u32::MAX);
        let text = length.and_then(|l| self.0.split_at_checked(l as usize));
        let Some((text, rest)) = text else {
            return String::new();
        };
        self.0 = rest;
        String::from_utf8_lossy(text).trim().to_string()
    }

    /// Date and time as ADIF writes them, in UTC.
    fn moment(&mut self) -> Option<(String, String)> {
        let day = self.take().map(i64::from_be_bytes)?;
        let milliseconds = self.number()?;
        let [kind] = self.take()?;
        let mut seconds = i64::from(milliseconds / 1000);
        if kind == 2 {
            seconds -= i64::from(self.take().map(i32::from_be_bytes)?);
        }
        // Days since 1970 instead of the year 4713 before Christ.
        let day = day.checked_sub(2_440_588)? + seconds.div_euclid(86_400);
        let seconds = seconds.rem_euclid(86_400);
        let date = date_of(day)?;
        let (hour, minute) = (seconds / 3600, seconds / 60 % 60);
        Some((date, format!("{hour:02}{minute:02}{:02}", seconds % 60)))
    }
}

/// `20261224` for the days since 1970.
fn date_of(day: i64) -> Option<String> {
    // Nothing was logged by computers before 1970 or will be after 2200.
    if !(0..84_000).contains(&day) {
        return None;
    }
    // Years that begin in March, from the year 0 on.
    let day = day + 719_468;
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    Some(format!("{:04}{month:02}{date:02}", era * 400 + year + next))
}

fn qt(packet: &[u8]) -> Option<Packet> {
    let mut r = Reader(&packet[MAGIC.len()..]);
    let _version = r.number()?;
    let kind = r.number()?;
    let program = match r.text() {
        name if name.is_empty() => "WSJT-X".into(),
        name => name,
    };
    let news = match kind {
        LOGGED => vec![News::Logged(None, logged(&mut r)?)],
        LOGGED_ADIF => {
            let read = adif::read(r.text().as_bytes()).ok()?;
            let logged = |fields| News::Logged(None, Contact { fields });
            read.into_iter().map(logged).collect()
        }
        _ => vec![News::Heard],
    };
    Some(Packet { program, news })
}

fn logged(r: &mut Reader) -> Option<Contact> {
    let mut c = Contact::default();
    let ended = r.moment()?;
    c.set("CALL", &r.text().to_uppercase());
    c.set("GRIDSQUARE", &r.text());
    let hz = r.take().map(u64::from_be_bytes)?;
    if hz > 0 {
        c.set_frequency(hz as f64);
    }
    c.set_mode(&r.text());
    for name in ["RST_SENT", "RST_RCVD"] {
        c.set(name, &r.text());
    }
    // People write it as they like, such as `5W`.
    let power = r.text();
    let power = power.trim_end_matches(['w', 'W']).trim();
    if fields::check("TX_PWR", power).is_ok() {
        c.set("TX_PWR", power);
    }
    c.set("COMMENT", &r.text());
    c.set("NAME", &r.text());
    let began = r.moment().unwrap_or_else(|| ended.clone());
    c.set("QSO_DATE", &began.0);
    c.set("TIME_ON", &began.1);
    c.set("QSO_DATE_OFF", &ended.0);
    c.set("TIME_OFF", &ended.1);
    c.set("OPERATOR", &r.text().to_uppercase());
    c.set("STATION_CALLSIGN", &r.text().to_uppercase());
    c.set("MY_GRIDSQUARE", &r.text());
    c.set("STX_STRING", &r.text());
    c.set("SRX_STRING", &r.text());
    c.set("PROP_MODE", &r.text());
    c.check().ok()?;
    Some(c)
}

// N1MM

/// What is between a tag and the next one. The programs do not always write proper XML.
fn tag(text: &str, name: &str) -> String {
    let low = text.to_ascii_lowercase();
    let open = format!("<{name}>");
    let Some(start) = low.find(&open).map(|at| at + open.len()) else {
        return String::new();
    };
    let value = text[start..].split('<').next().unwrap_or_default();
    let value = value.replace("&lt;", "<").replace("&gt;", ">");
    let value = value.replace("&quot;", "\"").replace("&apos;", "'");
    value.replace("&amp;", "&").trim().to_string()
}

fn xml(text: &str) -> Option<Packet> {
    let low = text.to_ascii_lowercase();
    let is = |name: &str| low.contains(&format!("<{name}>"));
    let program = match tag(text, "app") {
        name if name.is_empty() => "N1MM".into(),
        name => name,
    };
    let id = tag(text, "id");
    let id = Some(id).filter(|i| !i.is_empty());
    // Not from every program and never from a person: letters and digits, so that it can be an id in the logbook.
    let id =
        id.filter(|i| i.len() <= 64 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let id = id.map(|i| format!("n1mm-{}", i.to_lowercase()));
    let news = if is("contactdelete") {
        News::Deleted(id?)
    } else if is("contactreplace") {
        match id {
            Some(id) => News::Replaced(id, from_xml(text)?),
            None => News::Logged(None, from_xml(text)?),
        }
    } else if is("contactinfo") {
        News::Logged(id, from_xml(text)?)
    } else if is("app") {
        News::Heard
    } else {
        return None;
    };
    Some(Packet {
        program,
        news: vec![news],
    })
}

fn from_xml(text: &str) -> Option<Contact> {
    let tag = |name: &str| tag(text, name);
    let number = |name: &str| {
        tag(name)
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|n: &f64| *n > 0.0)
    };
    let mut c = Contact::default();
    c.set("CALL", &tag("call").to_uppercase());
    let moment = tag("timestamp").replace(" :", ":");
    let (date, time) = moment.split_once([' ', 'T'])?;
    c.set_date(date).ok()?;
    c.set_time(time.trim()).ok()?;
    // In tens of hertz.
    let (sent, heard) = (number("txfreq"), number("rxfreq"));
    if let Some(hz) = heard.or(sent) {
        c.set_frequency(hz * 10.0);
    } else if let Some(band) = number("band").and_then(|mhz| band_of(mhz * 1e6)) {
        c.set("BAND", band);
    }
    if let (Some(sent), Some(heard)) = (sent, heard)
        && sent != heard
    {
        c.set_sent_frequency(Some(sent * 10.0));
    }
    c.set_mode(&tag("mode"));
    for (name, field) in [
        ("mycall", "STATION_CALLSIGN"),
        ("operator", "OPERATOR"),
        ("snt", "RST_SENT"),
        ("rcv", "RST_RCVD"),
        ("gridsquare", "GRIDSQUARE"),
        ("name", "NAME"),
        ("qth", "QTH"),
        ("comment", "COMMENT"),
        ("continent", "CONT"),
        ("power", "RX_PWR"),
    ] {
        if let Ok(value) = fields::check(field, &tag(name)) {
            c.set(field, &value);
        }
    }
    let contest = tag("contestname").to_uppercase();
    // This is what it calls a log without a contest.
    if !contest.is_empty() && contest != "DX" {
        c.set("CONTEST_ID", &contest_id(&contest));
        let whole = |name: &str| tag(name).parse::<u32>().ok().filter(|n| *n > 0);
        let (sent, received) = (whole("sntnr"), whole("rcvnr"));
        c.set("STX", &sent.map_or(String::new(), |n| n.to_string()));
        c.set("SRX", &received.map_or(String::new(), |n| n.to_string()));
        let number = sent.map_or(String::new(), padded);
        let exchange = tag("sentexchange");
        let word = |w| match w {
            "#" | "001" => number.as_str(),
            w => w,
        };
        let words: Vec<&str> = exchange.split_whitespace().map(word).collect();
        c.set(
            "STX_STRING",
            &match words.is_empty() {
                true => number.clone(),
                false => words.join(" "),
            },
        );
        // One version of its description has the digit, the other a letter that looks like it.
        let exchange = [tag("exchange1"), tag("exchangel")].concat();
        let received = received.map_or(String::new(), padded);
        let zone = whole("zone").map_or(String::new(), |z| z.to_string());
        if contest.starts_with("CQ") {
            c.set("CQZ", &zone);
        }
        let mut parts = vec![received, exchange, tag("section")];
        if parts.iter().all(String::is_empty) {
            parts.push(zone);
        }
        parts.retain(|p| !p.is_empty());
        c.set("SRX_STRING", &parts.join(" "));
        if tag("isclaimedqso") == "0" {
            c.set(NOT_CLAIMED, "Y");
        }
    }
    c.check().ok()?;
    Some(c)
}

/// The name that ADIF has for a contest that is called `CQWWCW` elsewhere.
fn contest_id(name: &str) -> String {
    let short = |name: &str| name.replace(['-', '_', ' '], "");
    let known = fields::contests().iter().map(|c| c.0);
    let same = known.into_iter().find(|id| short(id) == short(name));
    same.unwrap_or(name).into()
}

// Listening

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub port: u16,
    /// Also from other computers in the network.
    pub open: bool,
    /// A group address, on which several programs can listen to the same one.
    pub group: Option<Ipv4Addr>,
}

/// Listens until it is dropped.
pub struct Listener {
    stop: Arc<AtomicBool>,
    pub address: SocketAddr,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn open(place: &Place) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    if place.group.is_some() {
        // Only for a group: without one, just one of the programs would get the packets, and nobody knows which.
        socket.set_reuse_address(true)?;
        #[cfg(target_vendor = "apple")]
        socket.set_reuse_port(true)?;
    }
    let from = match place.open || place.group.is_some() {
        true => Ipv4Addr::UNSPECIFIED,
        false => Ipv4Addr::LOCALHOST,
    };
    socket.bind(&SocketAddr::from((from, place.port)).into())?;
    if let Some(group) = place.group {
        // Programs on this computer send to the loopback device or to the one of the network.
        let network = socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
        let here = socket.join_multicast_v4(&group, &Ipv4Addr::LOCALHOST);
        network.or(here)?;
    }
    Ok(socket.into())
}

impl Listener {
    /// `tell` is called on a thread of its own for everything that was understood.
    pub fn start(place: &Place, tell: impl Fn(Packet) + Send + 'static) -> Result<Self, String> {
        let port = place.port;
        let wrong = |e: std::io::Error| match e.kind() {
            ErrorKind::AddrInUse => format!("Another program listens on port {port} already"),
            ErrorKind::PermissionDenied => format!("The system does not allow port {port}"),
            _ => format!("Port {port} does not work: {e}"),
        };
        if let Some(group) = place.group.filter(|g| !g.is_multicast()) {
            return Err(format!(
                "{group} is no address of a group. Those are from 224.0.0.0 to 239.255.255.255"
            ));
        }
        let socket = open(place).map_err(wrong)?;
        let wait = Duration::from_millis(200);
        let address = socket.local_addr().map_err(wrong)?;
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, only_here) = (stop.clone(), !place.open);
        let listen = move || {
            let mut packet = vec![0; 65_536];
            while !stopped.load(Ordering::Relaxed) {
                match arrives(&socket, wait).and_then(|()| socket.recv_from(&mut packet)) {
                    // A group brings packets from the network whether they are wanted or not.
                    Ok((_, from)) if only_here && !is_own_address(from) => {}
                    Ok((length, _)) => {
                        if let Some(packet) = understand(&packet[..length]) {
                            tell(packet);
                        }
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    // Windows tells here that an earlier answer did not arrive.
                    Err(_) => std::thread::sleep(wait),
                }
            }
        };
        let thread = std::thread::Builder::new().name(format!("contacts {port}"));
        thread.spawn(listen).map_err(wrong)?;
        Ok(Self { stop, address })
    }
}

/// Whether a packet comes from this computer: only its own addresses can be used to open a socket.
fn is_own_address(from: SocketAddr) -> bool {
    from.ip().is_loopback() || UdpSocket::bind((from.ip(), 0)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes what the programs would send.
    #[derive(Clone)]
    struct Writer(Vec<u8>);

    impl Writer {
        fn new(kind: u32) -> Self {
            Self(MAGIC.to_vec()).number(2).number(kind).text("WSJT-X")
        }

        fn number(self, n: u32) -> Self {
            self.bytes(&n.to_be_bytes())
        }

        fn bytes(mut self, bytes: &[u8]) -> Self {
            self.0.extend(bytes);
            self
        }

        fn text(self, text: &str) -> Self {
            self.number(text.len() as u32).bytes(text.as_bytes())
        }

        /// 2026-12-24 is the day 2461399.
        fn moment(self, day: i64, seconds: u32, offset: Option<i32>) -> Self {
            let w = self.bytes(&day.to_be_bytes()).number(seconds * 1000);
            match offset {
                None => w.bytes(&[1]),
                Some(offset) => w.bytes(&[2]).bytes(&offset.to_be_bytes()),
            }
        }
    }

    fn wsjtx() -> Vec<u8> {
        Writer::new(LOGGED)
            .moment(2_461_399, 78_450, None)
            .text("q1abc")
            .text("JO40")
            .bytes(&14_074_000_u64.to_be_bytes())
            .text("FT8")
            .text("-10")
            .text("+03")
            .text("5W")
            .text("Nice")
            .number(u32::MAX)
            .moment(2_461_399, 78_390, None)
            .0
    }

    fn only(packet: &[u8]) -> News {
        let mut packet = understand(packet).unwrap();
        assert_eq!(packet.news.len(), 1);
        packet.news.remove(0)
    }

    fn contact(news: News) -> Contact {
        match news {
            News::Logged(_, c) | News::Replaced(_, c) => c,
            news => panic!("{news:?}"),
        }
    }

    #[test]
    fn understands_wsjtx() {
        let old = contact(only(&wsjtx()));
        for (name, text) in [
            ("CALL", "Q1ABC"),
            ("QSO_DATE", "20261224"),
            ("TIME_ON", "214630"),
            ("TIME_OFF", "214730"),
            ("BAND", "20m"),
            ("MODE", "FT8"),
            ("RST_RCVD", "+03"),
            ("TX_PWR", "5"),
            ("COMMENT", "Nice"),
            ("NAME", ""),
            ("STATION_CALLSIGN", ""),
        ] {
            assert_eq!(old.get(name), text, "{name}");
        }
        let mut new = Writer(wsjtx());
        for text in ["N0OP", "n0call", "IO91", "599 001", "599 002", "ES"] {
            new = new.text(text);
        }
        let new = contact(only(&new.0));
        assert_eq!(new.get("STATION_CALLSIGN"), "N0CALL");
        assert_eq!(
            (new.get("SRX_STRING"), new.get("PROP_MODE")),
            ("599 002", "ES")
        );
        // Cut anywhere, it is refused or the same contact with less.
        for length in 0..wsjtx().len() {
            understand(&wsjtx()[..length]);
        }
        assert_eq!(only(&Writer::new(0).number(3).0), News::Heard);
        let text =
            "<adif_ver:5>3.1.0 <eoh> <call:5>Q2XYZ <qso_date:8>20261224 <time_on:6>214630 <eor>";
        let packet = Writer::new(LOGGED_ADIF).text(text).0;
        assert_eq!(contact(only(&packet)).get("CALL"), "Q2XYZ");
    }

    #[test]
    fn reads_moments_of_other_zones() {
        let moment = |seconds, offset| {
            let bytes = Writer(Vec::new())
                .moment(2_461_399, seconds, Some(offset))
                .0;
            Reader(&bytes).moment().unwrap()
        };
        assert_eq!(moment(3600, 10_800), ("20261223".into(), "220000".into()));
        assert_eq!(moment(86_000, -3600), ("20261225".into(), "005320".into()));
        assert_eq!(date_of(0).unwrap(), "19700101");
        assert_eq!(date_of(11_016).unwrap(), "20000229");
        assert_eq!(date_of(-1), None);
        assert_eq!(date_of(i64::MAX), None);
    }

    #[test]
    fn understands_plain_adif() {
        let text = b"<programid:7>JTAlert<eoh><call:5>Q1ABC<qso_date:8>20261224<eor>";
        let packet = understand(text).unwrap();
        assert_eq!((packet.program.as_str(), packet.news.len()), ("JTAlert", 1));
        assert_eq!(understand(b"hello"), None);
        assert_eq!(understand(b""), None);
    }

    const N1MM: &str = "<?xml version=\"1.0\"?><contactinfo><app>N1MM</app><contestname>CQWWCW</contestname>\
        <timestamp>2026-12-24 21 :46:30</timestamp><mycall>N0CALL</mycall><band>3,5</band><rxfreq>352519</rxfreq>\
        <txfreq>352519</txfreq><operator>N0OP</operator><mode>CW</mode><call>Q1ABC</call><snt>599</snt><sntnr>5</sntnr>\
        <rcv>599</rcv><rcvnr>0</rcvnr><exchangel></exchangel><section></section><comment>A &amp; B</comment>\
        <power>KW</power><zone>14</zone><run1run2>1<run1run2><ID>F9ffac4f</ID><IsClaimedQso>1</IsClaimedQso>\
        <SentExchange>20 001</SentExchange></contactinfo>";

    #[test]
    fn understands_n1mm() {
        let News::Logged(id, c) = only(N1MM.as_bytes()) else {
            panic!();
        };
        assert_eq!(id.as_deref(), Some("n1mm-f9ffac4f"));
        for (name, text) in [
            ("CALL", "Q1ABC"),
            ("QSO_DATE", "20261224"),
            ("TIME_ON", "214630"),
            ("FREQ", "3.52519"),
            ("BAND", "80m"),
            ("CONTEST_ID", "CQ-WW-CW"),
            ("STX", "5"),
            ("STX_STRING", "20 005"),
            ("SRX_STRING", "14"),
            ("CQZ", "14"),
            ("COMMENT", "A & B"),
            ("RX_PWR", ""),
            (NOT_CLAIMED, ""),
        ] {
            assert_eq!(c.get(name), text, "{name}");
        }
        let changed = N1MM
            .replace("contactinfo", "contactreplace")
            .replace("<rxfreq>352519", "<rxfreq>0")
            .replace("<txfreq>352519", "<txfreq>0")
            .replace("CQWWCW", "OWN PARTY")
            .replace("<rcvnr>0", "<rcvnr>7")
            .replace("<section>", "<section>CT")
            .replace("Qso>1", "Qso>0");
        let News::Replaced(id, c) = only(changed.as_bytes()) else {
            panic!();
        };
        assert_eq!(id, "n1mm-f9ffac4f");
        assert_eq!((c.get("BAND"), c.get("CONTEST_ID")), ("80m", "OWN PARTY"));
        assert_eq!((c.get("SRX"), c.get("SRX_STRING")), ("7", "007 CT"));
        assert_eq!(c.get(NOT_CLAIMED), "Y");
        let gone = "<contactdelete><app>N1MM</app><ID>F9FFAC4F</ID></contactdelete>";
        assert_eq!(only(gone.as_bytes()), News::Deleted("n1mm-f9ffac4f".into()));
        let radio = "<RadioInfo><app>N1MM</app><Freq>1</Freq></RadioInfo>";
        assert_eq!(only(radio.as_bytes()), News::Heard);
        // A log without a contest, on two frequencies.
        let split = N1MM
            .replace("CQWWCW", "DX")
            .replace("<txfreq>352519", "<txfreq>353000");
        let c = contact(only(split.as_bytes()));
        assert_eq!((c.get("CONTEST_ID"), c.get("STX")), ("", ""));
        assert_eq!(c.sent_frequency(), Some(3.53e6));
        assert_eq!(c.heard_frequency(), Some(3.52519e6));
        assert_eq!(understand(N1MM.replace("Q1ABC", "").as_bytes()), None);
    }

    #[test]
    fn listens_until_it_is_dropped() {
        let (send, heard) = std::sync::mpsc::channel();
        let mut place = Place {
            port: 0,
            open: false,
            group: None,
        };
        let listener = Listener::start(&place, move |p| send.send(p).unwrap()).unwrap();
        assert!(listener.address.ip().is_loopback());
        let program = UdpSocket::bind("127.0.0.1:0").unwrap();
        for packet in [&b"noise"[..], &wsjtx()] {
            program.send_to(packet, listener.address).unwrap();
        }
        let packet = heard.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(packet.program, "WSJT-X");
        place.port = listener.address.port();
        let taken = Listener::start(&place, |_| {}).err().unwrap();
        assert!(taken.contains("already"), "{taken}");
        drop(listener);
        // The end of the channel is the end of the thread.
        let end = heard.recv_timeout(Duration::from_secs(10));
        assert_eq!(end, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
        place.group = Some(Ipv4Addr::new(192, 0, 2, 1));
        assert!(
            Listener::start(&place, |_| {})
                .err()
                .unwrap()
                .contains("group")
        );
    }
}
