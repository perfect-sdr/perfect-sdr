// SPDX-License-Identifier: MPL-2.0

//! The client for flrig, a program that controls many radios and lets others take part over XML-RPC. It is only spoken
//! to. What it can do for the connected radio it tells itself, as `system.listMethods`.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::definition::{Control, Kind, When, known, like};
use crate::link::{Link, Portrait};
use crate::{Error, RadioMode, Result, host_and_port, lost};

pub const PORT: u16 = 12345;

const TIMEOUT: Duration = Duration::from_secs(4);
/// More than any answer needs.
const LONGEST: u64 = 1_000_000;

/// Our name, the methods that read and set it, and its unit.
type Level = (&'static str, &'static str, &'static str, &'static str);
const LEVELS: &[Level] = &[
    ("power", "rig.get_power", "rig.set_power", "W"),
    ("af", "rig.get_volume", "rig.set_volume", "%"),
    ("mic", "rig.get_micgain", "rig.set_micgain", "%"),
    ("rf", "rig.get_rfgain", "rig.set_rfgain", "%"),
];
const ACTIONS: &[(&str, &str)] = &[
    ("swap", "rig.swap"),
    ("equal", "rig.vfoA2B"),
    ("tune", "rig.tune"),
];

/// A value to send.
enum Value<'a> {
    Int(i64),
    Double(f64),
    Text(&'a str),
}

#[derive(Debug)]
pub struct Flrig {
    host: String,
    port: u16,
    methods: Vec<String>,
    name: Option<String>,
    modes: Vec<String>,
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn request(method: &str, value: Option<Value>) -> String {
    let value = match value {
        None => String::new(),
        Some(value) => {
            let value = match value {
                Value::Int(n) => format!("<i4>{n}</i4>"),
                Value::Double(n) => format!("<double>{n:.1}</double>"),
                Value::Text(t) => format!("<string>{}</string>", escaped(t)),
            };
            format!("<param><value>{value}</value></param>")
        }
    };
    format!(
        "<?xml version=\"1.0\"?>\r\n<methodCall><methodName>{method}</methodName><params>{value}</params></methodCall>\r\n"
    )
}

/// All plain values in an answer, or `Rejected` if it says that something went wrong.
fn values(answer: &str) -> Result<Vec<String>> {
    let strange = || lost("this is no flrig");
    let document = roxmltree::Document::parse(answer.trim()).map_err(|_| strange())?;
    let root = document.root_element();
    if root.tag_name().name() != "methodResponse" {
        return Err(strange());
    }
    if root.descendants().any(|n| n.has_tag_name("fault")) {
        return Err(Error::Rejected);
    }
    // A value without a type is a text.
    let is_plain = |n: &roxmltree::Node| {
        n.has_tag_name("value")
            && !n
                .descendants()
                .any(|d| d.has_tag_name("array") || d.has_tag_name("struct"))
    };
    Ok(root
        .descendants()
        .filter(is_plain)
        .map(|n| {
            let text: String = n
                .descendants()
                .filter(|d| d.is_text())
                .filter_map(|d| d.text())
                .collect();
            text.trim().to_string()
        })
        .collect())
}

impl Flrig {
    pub fn connect(address: &str) -> Result<Self> {
        let (host, port) = host_and_port(address, PORT)?;
        let mut link = Self {
            host,
            port,
            methods: Vec::new(),
            name: None,
            modes: Vec::new(),
        };
        link.methods = link.call("system.listMethods", None)?;
        if !link.has("rig.get_vfo") && !link.has("rig.get_vfoA") {
            return Err(lost("this is no flrig"));
        }
        // Without a radio it says so here.
        link.name = match link.one("rig.get_xcvr") {
            Ok(name) if name.is_empty() || name.eq_ignore_ascii_case("none") => {
                return Err(lost("flrig runs, but no radio is connected to it"));
            }
            Ok(name) => Some(name),
            Err(Error::Rejected) => None,
            Err(e) => return Err(e),
        };
        link.modes = match link.call("rig.get_modes", None) {
            Ok(modes) => modes.into_iter().filter(|m| !m.is_empty()).collect(),
            Err(Error::Rejected) => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(link)
    }

    fn has(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }

    /// Calls one of its methods. Each call has a connection of its own.
    fn call(&self, method: &str, value: Option<Value>) -> Result<Vec<String>> {
        let place = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut all| all.next())
            .ok_or_else(|| lost(format!("{} is unknown", self.host)))?;
        let mut stream =
            TcpStream::connect_timeout(&place, TIMEOUT).map_err(|e| match e.kind() {
                ErrorKind::ConnectionRefused => lost(format!(
                    "flrig does not run on {}, port {}",
                    self.host, self.port
                )),
                _ => lost(e),
            })?;
        stream.set_nodelay(true).map_err(lost)?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(lost)?;
        stream.set_write_timeout(Some(TIMEOUT)).map_err(lost)?;
        let body = request(method, value);
        let head = format!(
            "POST /RPC2 HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: perfect-sdr\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.host,
            self.port,
            body.len()
        );
        crate::trace::sent(&body);
        stream.write_all((head + &body).as_bytes()).map_err(lost)?;
        // It may keep the connection open, so the length in its answer counts.
        let mut answer = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            if let Some(body) = whole(&answer) {
                crate::trace::heard(body);
                return values(&String::from_utf8_lossy(body));
            }
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => answer.extend(&buffer[..count]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Err(lost("flrig does not answer"));
                }
                Err(e) => return Err(lost(e)),
            }
            if answer.len() as u64 > LONGEST {
                return Err(lost("this is no flrig"));
            }
        }
        let text = String::from_utf8_lossy(&answer);
        let (_, body) = text
            .split_once("\r\n\r\n")
            .ok_or_else(|| lost("this is no flrig"))?;
        values(body)
    }

    fn one(&self, method: &str) -> Result<String> {
        self.call(method, None)?
            .into_iter()
            .next()
            .ok_or(Error::Rejected)
    }

    fn number(&self, method: &str) -> Result<Option<f64>> {
        Ok(self
            .one(method)?
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite()))
    }

    fn tell(&self, method: &str, value: Option<Value>) -> Result<()> {
        // An older one says nothing at all when it does not know a method.
        if !self.has(method) {
            return Err(Error::Rejected);
        }
        self.call(method, value).map(|_| ())
    }

    /// The first of these methods it knows.
    fn known(&self, methods: &[&'static str]) -> Result<&'static str> {
        let found = methods.iter().find(|m| self.has(m));
        found.copied().ok_or(Error::Rejected)
    }
}

/// The content of an answer once all of it has arrived.
fn whole(answer: &[u8]) -> Option<&[u8]> {
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&answer[..end]);
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())?
    })?;
    answer.get(end + 4..end + 4 + length)
}

fn control(name: &str, kind: Kind) -> Control {
    let label = known(name).map_or(name, |k| k.0);
    Control {
        name: name.into(),
        label: label.into(),
        settable: !matches!(kind, Kind::Meter { .. }),
        kind,
    }
}

impl Link for Flrig {
    fn portrait(&self) -> Portrait {
        let mut controls = Vec::new();
        if self.has("rig.set_vfoB") {
            controls.push(control("b", Kind::Frequency));
        }
        if self.has("rig.set_split") {
            controls.push(control("split", Kind::Switch));
        }
        if self.has("rig.set_AB") {
            controls.push(control("vfo", Kind::Choice(vec!["A".into(), "B".into()])));
        }
        let meter = |name, high, unit: &str| {
            let unit = unit.into();
            control(
                name,
                Kind::Meter {
                    low: 0.0,
                    high,
                    unit,
                },
            )
        };
        if self.has("rig.get_pwrmeter") {
            controls.push(meter("power_out", 100.0, "%"));
        }
        for (name, read, set, unit) in LEVELS {
            if self.has(read) && self.has(set) {
                let (low, high, step, unit) = (0.0, 100.0, 1.0, unit.to_string());
                controls.push(control(
                    name,
                    Kind::Level {
                        low,
                        high,
                        step,
                        unit,
                    },
                ));
            }
        }
        for (name, method) in ACTIONS {
            if self.has(method) {
                controls.push(control(name, Kind::Action));
            }
        }
        Portrait {
            name: self.name.clone(),
            controls,
            modes: self.modes.clone(),
            keys: self.has("rig.set_ptt"),
            raw: self.has("rig.cat_string"),
            ..Default::default()
        }
    }

    fn frequency(&mut self) -> Result<Option<f64>> {
        let method = self.known(&["rig.get_vfo", "rig.get_vfoA"])?;
        self.number(method)
    }

    fn mode(&mut self) -> Result<Option<RadioMode>> {
        let name = self.one("rig.get_mode")?;
        Ok(Some(name).filter(|n| !n.is_empty()).map(|name| RadioMode {
            like: like(&name),
            name,
        }))
    }

    fn sending(&mut self) -> Result<Option<bool>> {
        if !self.has("rig.get_ptt") {
            return Ok(None);
        }
        Ok(self.number("rig.get_ptt")?.map(|n| n != 0.0))
    }

    fn when(&self, name: &str) -> When {
        match name {
            "s" => When::Receiving,
            "power_out" => When::Sending,
            _ => When::Always,
        }
    }

    fn value(&mut self, name: &str) -> Result<Option<f64>> {
        if let Some((_, read, ..)) = LEVELS.iter().find(|l| l.0 == name) {
            return self.number(read);
        }
        match name {
            // Its scale has S9 in the middle and S9 +60 dB at the end.
            "s" if self.has("rig.get_smeter") => {
                Ok(self.number("rig.get_smeter")?.map(|n| match n {
                    n if n <= 50.0 => (n - 50.0) * 54.0 / 50.0,
                    n => (n - 50.0) * 60.0 / 50.0,
                }))
            }
            "power_out" if self.has("rig.get_pwrmeter") => self.number("rig.get_pwrmeter"),
            "b" => self.number("rig.get_vfoB"),
            "split" if self.has("rig.get_split") => self.number("rig.get_split"),
            "vfo" if self.has("rig.get_AB") => Ok(match self.one("rig.get_AB")?.as_str() {
                "A" => Some(0.0),
                "B" => Some(1.0),
                _ => None,
            }),
            _ => Err(Error::Rejected),
        }
    }

    fn set_frequency(&mut self, hz: f64) -> Result<()> {
        let method = self.known(&["rig.set_vfo", "rig.set_frequency", "rig.set_vfoA"])?;
        self.tell(method, Some(Value::Double(hz)))
    }

    fn set_mode(&mut self, name: &str) -> Result<()> {
        let same = |m: &&String| m.eq_ignore_ascii_case(name);
        let mode = self.modes.iter().find(same).or_else(|| {
            let wanted = like(name)?;
            let mut all: Vec<_> = self
                .modes
                .iter()
                .filter(|m| like(m) == Some(wanted))
                .collect();
            all.sort_by_key(|m| m.len());
            all.first().copied()
        });
        let mode = mode.cloned().ok_or(Error::Rejected)?;
        self.tell("rig.set_mode", Some(Value::Text(&mode)))
    }

    fn set(&mut self, name: &str, value: f64) -> Result<()> {
        let whole = Some(Value::Int(value.round() as i64));
        if let Some((_, _, set, _)) = LEVELS.iter().find(|l| l.0 == name) {
            return self.tell(set, whole);
        }
        if let Some((_, method)) = ACTIONS.iter().find(|a| a.0 == name) {
            return self.tell(method, None);
        }
        match name {
            "b" => self.tell("rig.set_vfoB", Some(Value::Double(value))),
            "split" => self.tell("rig.set_split", whole),
            "vfo" => self.tell(
                "rig.set_AB",
                Some(Value::Text(if value == 0.0 { "A" } else { "B" })),
            ),
            _ => Err(Error::Rejected),
        }
    }

    fn sends(&self, name: &str) -> bool {
        name == "tune"
    }

    fn key(&mut self, on: bool, _: bool) -> Result<()> {
        self.tell("rig.set_ptt", Some(Value::Int(on.into())))
    }

    /// A command for the radio. What it does nobody here knows, so it always counts as one that transmits.
    fn raw(&mut self, text: &str) -> Result<String> {
        if !self.has("rig.cat_string") {
            return Err(Error::Rejected);
        }
        let answer = self.call("rig.cat_string", Some(Value::Text(text)))?;
        Ok(answer.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read() {
        let one = |v: &str| {
            format!(
                "<?xml version=\"1.0\"?>\r\n<methodResponse><params><param><value>{v}</value></param></params></methodResponse>"
            )
        };
        assert_eq!(values(&one("14070000")), Ok(vec!["14070000".into()]));
        assert_eq!(values(&one("<string>USB</string>")), Ok(vec!["USB".into()]));
        assert_eq!(values(&one("<i4>1</i4>")), Ok(vec!["1".into()]));
        let list =
            "<array><data><value>LSB</value><value><string>USB</string></value></data></array>";
        assert_eq!(values(&one(list)), Ok(vec!["LSB".into(), "USB".into()]));
        let fault = "<methodResponse><fault><value><struct/></value></fault></methodResponse>";
        assert_eq!(values(fault), Err(Error::Rejected));
        assert!(matches!(values("<html/>"), Err(Error::Lost(_))));
        assert!(matches!(values("no"), Err(Error::Lost(_))));
    }

    #[test]
    fn texts_are_escaped() {
        let body = request("rig.cat_string", Some(Value::Text("a<b&c")));
        assert!(body.contains("<string>a&lt;b&amp;c</string>"));
    }

    #[test]
    fn an_answer_is_whole_when_its_length_says_so() {
        let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\n\r\nabcd";
        assert_eq!(whole(answer), Some(&b"abcd"[..]));
        assert_eq!(whole(&answer[..answer.len() - 1]), None);
    }
}
