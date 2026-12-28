// SPDX-License-Identifier: MPL-2.0

//! Tells PSK Reporter who was heard in FT8, in the text modes and in Morse code. The site shows on a map how far everybody is received.
//!
//! A report is a packet of IPFIX (RFC 5101) as <https://pskreporter.info/pskdev.html> describes it: what the records look
//! like, who receives, and who was heard.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::net::{ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The tests have no server until they set one.
const SERVER: &str = match cfg!(test) {
    true => "",
    false => "report.pskreporter.info:4739",
};
/// The site wants no more than one packet in five minutes from each station, and not from all at the same time.
const WAIT: Duration = Duration::from_secs(300);
const SPREAD: u64 = 60;
/// The same station on the same band is only told again after so many seconds.
const AGAIN: f64 = 3600.0;
/// How often the form of the records is sent at first, and after which time again.
const FORMS: u32 = 3;
const FORM_AGAIN: Duration = Duration::from_secs(3600);
/// Records in one packet, and records that may wait.
const MOST: usize = 40;
const WAITING: usize = 500;
/// The number that the site was given for its fields.
const ENTERPRISE: u32 = 30_351;
const RECEIVER: u16 = 0x9992;
const SENDER: u16 = 0x9993;
/// The same without the strength, which not every decoder knows.
const UNMEASURED: u16 = 0x9994;
/// A text of any length.
const TEXT: u16 = 0xffff;

/// Somebody who was heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub call: String,
    pub grid: String,
    /// In Hz.
    pub frequency: f64,
    pub snr: Option<f32>,
    /// As ADIF calls it.
    pub mode: String,
    /// The beginning of the slot, or when it was read, in seconds since 1970.
    pub time: f64,
}

/// The station that receives.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub call: String,
    pub grid: String,
}

pub struct Reports {
    pub server: String,
    /// The first packet waits too.
    next: Option<Instant>,
    pub wait: Duration,
    waiting: Vec<Spot>,
    /// When each station was told last on each band in each mode.
    told: HashMap<(String, String), f64>,
    socket: Option<Arc<UdpSocket>>,
    /// Tells the packets of this start of the app from others.
    id: u32,
    sequence: u32,
    forms: u32,
    formed: Option<Instant>,
    /// How many were sent, and the last error of the thread that sends.
    pub sent: usize,
    problem: Arc<Mutex<Option<String>>>,
}

/// Different at every call. The keys of a new hasher are random.
fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

impl Default for Reports {
    fn default() -> Self {
        Self {
            server: SERVER.into(),
            next: None,
            wait: WAIT,
            waiting: Vec::new(),
            told: HashMap::new(),
            socket: None,
            id: random() as u32,
            sequence: 0,
            forms: 0,
            formed: None,
            sent: 0,
            problem: Arc::default(),
        }
    }
}

fn text(to: &mut Vec<u8>, text: &str) {
    let mut end = text.len().min(254);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    to.push(end as u8);
    to.extend_from_slice(&text.as_bytes()[..end]);
}

/// Puts a header with the length before a part, and fills it up to a multiple of four bytes.
fn part(kind: u16, mut content: Vec<u8>) -> Vec<u8> {
    content.resize(content.len().next_multiple_of(4), 0);
    let mut all = kind.to_be_bytes().to_vec();
    all.extend((content.len() as u16 + 4).to_be_bytes());
    all.extend(content);
    all
}

/// The form of a record: number and length of each of its fields.
fn form(kind: u16, name: u16, fields: &[(u16, u16)], ending: &[u8]) -> Vec<u8> {
    let count = fields.len() + usize::from(kind == 2 && !ending.is_empty());
    let mut content = name.to_be_bytes().to_vec();
    content.extend((count as u16).to_be_bytes());
    if kind == 3 {
        // One field says for whom the record is.
        content.extend(1u16.to_be_bytes());
    }
    for (field, length) in fields {
        content.extend((0x8000 | field).to_be_bytes());
        content.extend(length.to_be_bytes());
        content.extend(ENTERPRISE.to_be_bytes());
    }
    content.extend(ending);
    part(kind, content)
}

/// A whole packet. `now` is in seconds since 1970.
fn packet(own: &Own, spots: &[Spot], now: f64, sequence: u32, id: u32, forms: bool) -> Vec<u8> {
    let mut content = Vec::new();
    if forms {
        // Callsign, place and program.
        content.extend(form(3, RECEIVER, &[(2, TEXT), (4, TEXT), (8, TEXT)], &[]));
        // Callsign, frequency, strength, mode, how it is known and place; the time is a usual field of IPFIX.
        let fields = [(1, TEXT), (5, 5), (6, 1), (10, TEXT), (11, 1), (3, TEXT)];
        content.extend(form(2, SENDER, &fields, &[0, 150, 0, 4]));
        let fields = [(1, TEXT), (5, 5), (10, TEXT), (11, 1), (3, TEXT)];
        content.extend(form(2, UNMEASURED, &fields, &[0, 150, 0, 4]));
    }
    let mut receiver = Vec::new();
    text(&mut receiver, &own.call);
    text(&mut receiver, &own.grid);
    text(&mut receiver, &format!("Perfect SDR {}", crate::VERSION));
    content.extend(part(RECEIVER, receiver));
    for kind in [SENDER, UNMEASURED] {
        let mut senders = Vec::new();
        for spot in spots.iter().filter(|s| s.snr.is_some() == (kind == SENDER)) {
            text(&mut senders, &spot.call);
            // Four bytes would end at 4.3 GHz.
            senders.extend(&(spot.frequency.max(0.0) as u64).to_be_bytes()[3..]);
            senders.extend(spot.snr.map(|snr| snr.round() as i8 as u8));
            text(&mut senders, &spot.mode);
            // Found by a program.
            senders.push(1);
            text(&mut senders, &spot.grid);
            senders.extend((spot.time as u32).to_be_bytes());
        }
        if !senders.is_empty() {
            content.extend(part(kind, senders));
        }
    }
    let mut all = 10u16.to_be_bytes().to_vec();
    all.extend((content.len() as u16 + 16).to_be_bytes());
    all.extend((now as u32).to_be_bytes());
    all.extend(sequence.to_be_bytes());
    all.extend(id.to_be_bytes());
    all.extend(content);
    all
}

impl Reports {
    /// Notes somebody for the next packet, unless the station was told not long ago.
    pub fn add(&mut self, spot: Spot, band: &str) {
        let key = (spot.call.clone(), format!("{band} {}", spot.mode));
        let is_new = self
            .told
            .get(&key)
            .is_none_or(|t| (spot.time - t).abs() >= AGAIN);
        if is_new && self.waiting.len() < WAITING {
            self.told.insert(key, spot.time);
            self.waiting.push(spot);
        } else if !spot.grid.is_empty() {
            // Many say only later where they are.
            let same = |s: &&mut Spot| s.call == spot.call && s.grid.is_empty();
            for waiting in self.waiting.iter_mut().filter(same) {
                waiting.grid = spot.grid.clone();
            }
        }
    }

    /// Forgets what was not sent yet and is not wanted any more.
    pub fn keep(&mut self, wanted: impl Fn(&Spot) -> bool) {
        let before = self.waiting.len();
        let told = &mut self.told;
        self.waiting.retain(|spot| {
            let stays = wanted(spot);
            if !stays {
                told.retain(|(call, _), _| *call != spot.call);
            }
            stays
        });
        if before > 0 && self.waiting.is_empty() {
            self.next = None;
        }
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Why the last packet could not be sent.
    pub fn problem(&self) -> Option<String> {
        let problem = self.problem.lock();
        problem.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Sends a packet if it is time for one. `now` is in seconds since 1970.
    pub fn follow(&mut self, own: &Own, now: f64) {
        if self.waiting.is_empty() || self.server.is_empty() {
            return;
        }
        let begin = Instant::now();
        let pause = self.wait + Duration::from_secs(random() % SPREAD).min(self.wait);
        if *self.next.get_or_insert(begin + pause) > begin {
            return;
        }
        self.next = Some(begin + pause);
        self.told.retain(|_, time| now - *time < AGAIN);
        let count = self.waiting.len().min(MOST);
        let spots: Vec<Spot> = self.waiting.drain(..count).collect();
        // A full packet may be followed by another one.
        if !self.waiting.is_empty() {
            self.next = Some(begin + Duration::from_secs(5).min(self.wait));
        }
        let old = self.formed.is_none_or(|f| f.elapsed() >= FORM_AGAIN);
        let forms = self.forms < FORMS || old;
        if forms {
            (self.forms, self.formed) = (self.forms + 1, Some(begin));
        }
        let packet = packet(own, &spots, now, self.sequence, self.id, forms);
        self.sequence = self.sequence.wrapping_add(count as u32);
        self.sent += count;
        // All packets have to come from the same port.
        let socket = match &self.socket {
            Some(socket) => Ok(socket.clone()),
            None => UdpSocket::bind("0.0.0.0:0").map(Arc::new),
        };
        let (server, problem) = (self.server.clone(), self.problem.clone());
        self.socket = socket.as_ref().ok().cloned();
        // To look up the address can take long without a network.
        std::thread::spawn(move || {
            let send = || {
                let socket = socket?;
                let address = server.to_socket_addrs()?.find(|a| a.is_ipv4());
                let address = address.ok_or(std::io::ErrorKind::AddrNotAvailable)?;
                socket.send_to(&packet, address)
            };
            let error = send().err().map(|e: std::io::Error| e.to_string());
            *problem.lock().unwrap_or_else(PoisonError::into_inner) = error;
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Reads packets as the site does, with nothing but the forms in them.
    #[derive(Default)]
    pub struct Site {
        forms: HashMap<u16, Vec<(u16, u16)>>,
    }

    /// Fields by their number.
    pub type Record = HashMap<u16, Vec<u8>>;

    fn short(b: &[u8]) -> u16 {
        u16::from_be_bytes([b[0], b[1]])
    }

    impl Site {
        /// The receiver and those that were heard.
        pub fn read(&mut self, packet: &[u8]) -> (Record, Vec<Record>) {
            assert_eq!(short(packet), 10);
            assert_eq!(short(&packet[2..]) as usize, packet.len());
            let (mut receiver, mut heard) = (Record::new(), Vec::new());
            let mut rest = &packet[16..];
            while !rest.is_empty() {
                let (kind, length) = (short(rest), short(&rest[2..]) as usize);
                assert!(length.is_multiple_of(4));
                let content = &rest[4..length];
                rest = &rest[length..];
                match kind {
                    2 | 3 => self.learn(kind, content),
                    RECEIVER => receiver = self.records(kind, content).remove(0),
                    _ => heard.extend(self.records(kind, content)),
                }
            }
            (receiver, heard)
        }

        fn learn(&mut self, kind: u16, content: &[u8]) {
            let (name, count) = (short(content), short(&content[2..]));
            let mut rest = &content[if kind == 3 { 6 } else { 4 }..];
            let mut fields = Vec::new();
            for _ in 0..count {
                let field = short(rest);
                fields.push((field & 0x7fff, short(&rest[2..])));
                let own = field & 0x8000 != 0;
                if own {
                    assert_eq!(rest[4..8], ENTERPRISE.to_be_bytes());
                }
                rest = &rest[if own { 8 } else { 4 }..];
            }
            assert!(rest.len() < 4);
            self.forms.insert(name, fields);
        }

        fn records(&self, name: u16, mut rest: &[u8]) -> Vec<Record> {
            let form = &self.forms[&name];
            let mut all = Vec::new();
            while rest.len() > 3 {
                let mut record = Record::new();
                for (field, length) in form {
                    let length = match *length {
                        TEXT => {
                            let length = rest[0] as usize;
                            rest = &rest[1..];
                            length
                        }
                        length => length as usize,
                    };
                    record.insert(*field, rest[..length].to_vec());
                    rest = &rest[length..];
                }
                all.push(record);
            }
            assert!(rest.iter().all(|b| *b == 0));
            all
        }
    }

    fn own() -> Own {
        Own {
            call: "Q0OWN".into(),
            grid: "KN41".into(),
        }
    }

    fn spot(call: &str, time: f64) -> Spot {
        Spot {
            call: call.into(),
            grid: "JO62".into(),
            frequency: 14_075_234.0,
            snr: Some(-12.4),
            mode: "FT8".into(),
            time,
        }
    }

    /// The form of the receiver and its record are those of the description.
    #[test]
    fn packets_are_as_described() {
        let packet = packet(&own(), &[], 1_200_960_114.0, 1, 0, true);
        let head = [0, 10, 0, 0, 0x47, 0x95, 0x32, 0x72, 0, 0, 0, 1, 0, 0, 0, 0];
        assert_eq!(packet[..2], head[..2]);
        assert_eq!(packet[4..16], head[4..]);
        #[rustfmt::skip]
        let form = [
            0x00, 0x03, 0x00, 0x24, 0x99, 0x92, 0x00, 0x03, 0x00, 0x01, 0x80, 0x02, 0xff, 0xff, 0x00, 0x00, 0x76, 0x8f,
            0x80, 0x04, 0xff, 0xff, 0x00, 0x00, 0x76, 0x8f, 0x80, 0x08, 0xff, 0xff, 0x00, 0x00, 0x76, 0x8f, 0x00, 0x00,
        ];
        assert_eq!(packet[16..52], form);
        assert_eq!(packet[52..56], [0x00, 0x02, 0x00, 0x3c]);
    }

    #[test]
    fn the_site_can_read_them() {
        let spots = [spot("Q1ABC", 1.8e9), spot("Q2DEF/P", 1.8e9 + 15.0)];
        let far = Spot {
            frequency: 10_489_541_500.0,
            ..spots[0].clone()
        };
        let mut site = Site::default();
        let all = [spots[0].clone(), spots[1].clone(), far];
        let (receiver, heard) = site.read(&packet(&own(), &all, 1.8e9, 0, 7, true));
        assert_eq!(receiver[&2], b"Q0OWN");
        assert_eq!(receiver[&4], b"KN41");
        assert_eq!(heard.len(), 3);
        assert_eq!(heard[1][&1], b"Q2DEF/P");
        assert_eq!(heard[1][&3], b"JO62");
        assert_eq!(heard[0][&5], [0, 0, 214, 197, 98]);
        assert_eq!(heard[2][&5], 10_489_541_500u64.to_be_bytes()[3..]);
        assert_eq!(heard[0][&6], [(-12i8) as u8]);
        assert_eq!(heard[0][&10], b"FT8");
        assert_eq!(heard[0][&11], [1]);
        assert_eq!(heard[1][&150], (1_800_000_015u32).to_be_bytes());
        // A text has no strength, and its own form.
        let text = Spot {
            snr: None,
            mode: "PSK31".into(),
            ..spots[0].clone()
        };
        let mixed = [text, spots[1].clone()];
        let (_, heard) = site.read(&packet(&own(), &mixed, 1.8e9, 0, 7, true));
        assert_eq!((heard.len(), &heard[1][&1][..]), (2, &b"Q1ABC"[..]));
        assert_eq!(heard[1][&10], b"PSK31");
        assert!(!heard[1].contains_key(&6) && heard[0].contains_key(&6));
        // Later packets come without the forms.
        let (_, heard) = site.read(&packet(&own(), &all[..1], 1.8e9, 3, 7, false));
        assert_eq!(heard[0][&1], b"Q1ABC");
    }

    #[test]
    fn a_station_is_told_once_an_hour_on_each_band() {
        let site = UdpSocket::bind("127.0.0.1:0").unwrap();
        site.set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut reports = Reports {
            server: site.local_addr().unwrap().to_string(),
            wait: Duration::ZERO,
            ..Default::default()
        };
        let begin = 1.8e9;
        reports.add(spot("Q1ABC", begin), "20m");
        reports.add(spot("Q1ABC", begin + 30.0), "20m");
        reports.add(spot("Q1ABC", begin + 60.0), "40m");
        assert_eq!(reports.waiting(), 2);
        reports.follow(&own(), begin + 70.0);
        let mut packet = [0; 2000];
        let mut reader = Site::default();
        let (length, first) = site.recv_from(&mut packet).unwrap();
        assert_eq!(reader.read(&packet[..length]).1.len(), 2);
        reports.add(spot("Q1ABC", begin + 90.0), "20m");
        assert_eq!(reports.waiting(), 0);
        reports.add(spot("Q1ABC", begin + 3_700.0), "20m");
        reports.follow(&own(), begin + 3_700.0);
        let (length, second) = site.recv_from(&mut packet).unwrap();
        assert_eq!(reader.read(&packet[..length]).1.len(), 1);
        // Two reports were in the packet before.
        assert_eq!(packet[8..12], [0, 0, 0, 2]);
        assert_eq!(first, second);
        assert_eq!((reports.sent, reports.problem()), (3, None));
    }

    #[test]
    fn what_is_not_wanted_any_more_is_not_sent() {
        let mut reports = Reports::default();
        let mut text = spot("Q2DEF", 1.8e9);
        (text.mode, text.grid) = ("PSK31".into(), String::new());
        reports.add(spot("Q1ABC", 1.8e9), "20m");
        reports.add(text.clone(), "20m");
        // The place comes later, but the station is told only once.
        text.grid = "KN41".into();
        reports.add(text, "20m");
        assert_eq!(reports.waiting(), 2);
        assert_eq!(reports.waiting[1].grid, "KN41");
        reports.keep(|s| s.mode == "PSK31");
        assert_eq!(reports.waiting(), 1);
        reports.keep(|_| false);
        reports.add(spot("Q1ABC", 1.8e9), "20m");
        assert_eq!(reports.waiting(), 1);
    }

    #[test]
    fn the_first_packet_waits() {
        let mut reports = Reports {
            server: "127.0.0.1:9".into(),
            ..Default::default()
        };
        reports.add(spot("Q1ABC", 1.8e9), "20m");
        reports.follow(&own(), 1.8e9);
        assert_eq!((reports.waiting(), reports.sent), (1, 0));
    }
}
