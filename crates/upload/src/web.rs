// SPDX-License-Identifier: MPL-2.0

//! Asking the services, and what their answers mean in general.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use perfect_sdr_logbook::{Contact, new_id};
use ureq::Agent;
use ureq::http::Request;

use crate::{Halt, Mark, Service};

/// Where the services are. Only tests have others.
#[derive(Clone)]
pub struct Places {
    pub lotw: String,
    pub eqsl: String,
    pub qrz: String,
    pub club_log: String,
    pub hrd_log: String,
    pub ham_qth: String,
    pub qrzcq: String,
}

impl Places {
    /// All at the same address, for tests.
    pub fn all_at(address: &str) -> Self {
        let there = || address.to_string();
        Self {
            lotw: there(),
            eqsl: there(),
            qrz: there(),
            club_log: there(),
            hrd_log: there(),
            ham_qth: there(),
            qrzcq: there(),
        }
    }
}

impl Default for Places {
    fn default() -> Self {
        Self {
            lotw: "https://lotw.arrl.org".into(),
            eqsl: "https://www.eqsl.cc".into(),
            qrz: "https://logbook.qrz.com".into(),
            club_log: "https://clublog.org".into(),
            hrd_log: "https://robot.hrdlog.net".into(),
            ham_qth: "https://www.hamqth.com".into(),
            qrzcq: "https://ssl.qrzcq.com".into(),
        }
    }
}

/// A whole log of confirmations can be large.
const LARGEST: u64 = 300 << 20;

pub struct Web {
    agent: Agent,
    pub(crate) places: Places,
    /// Name and version of the app.
    name: String,
    /// Between two contacts that are sent one by one.
    pub(crate) pause: Duration,
    said: Mutex<String>,
    /// The home folder of the person, in which TQSL keeps its station locations. Only tests have another one.
    pub home: Option<PathBuf>,
}

pub(crate) struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    /// How long the service wants to be left alone.
    wait: Option<Duration>,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    /// Why nothing more should be sent, unless the answer is a usual one.
    pub fn halt(&self, name: &str, why: &str) -> Halt {
        let why = match plain(why) {
            why if why.is_empty() => String::new(),
            why => format!(": {why}"),
        };
        match self.status {
            401 | 403 => Halt::Stop(format!("{name} refuses the access{why}")),
            429 => {
                let wait = self.wait.unwrap_or(Duration::from_secs(3600));
                Halt::Later(format!("{name} wants a break{why}"), Some(wait))
            }
            300..=399 => Halt::Stop(format!("{name} is at another address now")),
            500..=599 => Halt::Later(
                format!("{name} has a problem (error {}){why}", self.status),
                Some(Duration::from_secs(900)),
            ),
            status => Halt::Stop(format!("{name} answers with error {status}{why}")),
        }
    }
}

/// What a service says, without tags and on one line, short enough for the screen.
pub(crate) fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                plain.push(' ');
            }
            _ if tag => {}
            c => plain.push(if c.is_control() { ' ' } else { c }),
        }
    }
    let words: Vec<_> = plain.split_whitespace().collect();
    words.join(" ").chars().take(200).collect()
}

impl Web {
    /// Uses the encryption and the proxy of `agent`. `name` is that of the app with its version, `perfect-sdr/1.2.3`.
    pub fn new(agent: &Agent, name: &str, places: Places) -> Self {
        let config = agent.config();
        let agent = Agent::config_builder()
            .tls_config(config.tls_config().clone())
            .proxy(config.proxy().cloned())
            // LoTW takes its time.
            .timeout_global(Some(Duration::from_secs(180)))
            .timeout_connect(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            // Passwords must not follow to another place.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        Self {
            agent,
            places,
            name: name.into(),
            pause: Duration::from_millis(300),
            said: Mutex::default(),
            home: std::env::home_dir(),
        }
    }

    /// For tests with a server on this computer.
    pub fn in_a_hurry(mut self) -> Self {
        self.pause = Duration::ZERO;
        self
    }

    /// Keeps what a program such as TQSL has said, for somebody who wants to read all of it.
    pub(crate) fn note_words(&self, words: &str) {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        said.push_str(words.trim_end());
        said.push('\n');
    }

    /// All that was said since the last question.
    pub fn words(&self) -> String {
        std::mem::take(&mut *self.said.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Club Log wants to know who the account belongs to that is asking.
    pub(crate) fn name_with(&self, call: &str) -> String {
        format!("{} ({})", self.name, call.to_uppercase())
    }

    pub(crate) fn ask(
        &self,
        service: &str,
        method: &str,
        address: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Reply, Halt> {
        self.ask_at_most(service, method, address, headers, body, LARGEST)
    }

    /// Does not read an answer that has more bytes than `most`.
    fn ask_at_most(
        &self,
        service: &str,
        method: &str,
        address: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        most: u64,
    ) -> Result<Reply, Halt> {
        // The address can have a password in it, so an error must not repeat it.
        let wrong = || Halt::Stop(format!("The address of {service} is wrong"));
        let mut request = Request::builder().method(method).uri(address);
        if headers.iter().all(|h| h.0 != "User-Agent") {
            request = request.header("User-Agent", &self.name);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let result = match method {
            "GET" | "DELETE" => self.agent.run(request.body(()).map_err(|_| wrong())?),
            _ => self.agent.run(request.body(body).map_err(|_| wrong())?),
        };
        let silent = |e: ureq::Error| {
            let why = match e {
                ureq::Error::Timeout(_) => "it takes too long",
                ureq::Error::HostNotFound => "there is no way to it",
                ureq::Error::ConnectionFailed | ureq::Error::Io(_) => "there is no connection",
                ureq::Error::BadUri(_) => return wrong(),
                ureq::Error::BodyExceedsLimit(_) => {
                    return Halt::Stop(format!("{service} sends more than the app can take"));
                }
                _ => "the connection failed",
            };
            Halt::later(format!("{service} does not answer, {why}"))
        };
        let mut answer = result.map_err(silent)?;
        let wait = answer.headers().get("Retry-After");
        let wait = wait.and_then(|w| w.to_str().ok()?.trim().parse().ok());
        let status = answer.status().as_u16();
        let body = answer.body_mut().with_config().limit(most);
        Ok(Reply {
            status,
            body: body.read_to_vec().map_err(silent)?,
            wait: wait.map(Duration::from_secs),
        })
    }

    pub(crate) fn get(&self, service: &str, address: &str) -> Result<Reply, Halt> {
        self.ask(service, "GET", address, &[], &[])
    }

    /// Fetches something that should be small.
    pub(crate) fn get_at_most(
        &self,
        service: &str,
        address: &str,
        most: u64,
    ) -> Result<Reply, Halt> {
        self.ask_at_most(service, "GET", address, &[], &[], most)
    }

    /// Sends the fields of a form.
    pub(crate) fn form(
        &self,
        service: &str,
        address: &str,
        fields: &[(&str, &str)],
    ) -> Result<Reply, Halt> {
        let headers = [("Content-Type", "application/x-www-form-urlencoded")];
        let body = query(fields);
        self.ask(service, "POST", address, &headers, body.as_bytes())
    }

    /// Sends the fields of a form and a file.
    pub(crate) fn file(
        &self,
        service: &str,
        address: &str,
        fields: &[(&str, &str)],
        (name, content): (&str, &str),
    ) -> Result<Reply, Halt> {
        let edge = new_id();
        let mut body = String::new();
        for (name, value) in fields {
            body += &format!(
                "--{edge}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            );
        }
        body += &format!(
            "--{edge}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"log.adi\"\r\n\
             Content-Type: text/plain\r\n\r\n{content}\r\n--{edge}--\r\n"
        );
        let kind = format!("multipart/form-data; boundary={edge}");
        let headers = [("Content-Type", kind.as_str())];
        self.ask(service, "POST", address, &headers, body.as_bytes())
    }
}

/// The contact as the service has got it, to find it there. Without a note about that it is as the logbook has it now.
pub(crate) fn as_sent(service: Service, contact: &Contact) -> Contact {
    let before = Mark::read(service, contact).map(|m| m.before());
    let before = before.filter(|b| !b.get("CALL").is_empty());
    before.unwrap_or_else(|| contact.clone())
}

/// Everything but letters and digits is written as a number, so that nothing gets a meaning it should not have.
pub(crate) fn encoded(text: &str) -> String {
    let one = |b: u8| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    };
    text.bytes().map(one).collect()
}

pub(crate) fn query(fields: &[(&str, &str)]) -> String {
    let one = |(name, value): &(&str, &str)| format!("{}={}", encoded(name), encoded(value));
    fields.iter().map(one).collect::<Vec<_>>().join("&")
}
