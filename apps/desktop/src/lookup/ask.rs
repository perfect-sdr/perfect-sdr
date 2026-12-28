// SPDX-License-Identifier: MPL-2.0

//! Where a callsign can be looked up, and how each of these places is asked.

use std::path::PathBuf;
use std::time::Duration;

use perfect_sdr_entity::{
    HamQth, Person, Qrz, base_call, read_callook, read_hamcall, read_hamqth, read_qrz, read_qrzcq,
};

use super::offline;
use crate::orbit_data::agent;

/// How long to wait for one answer.
const PATIENT: Duration = Duration::from_secs(20);
/// More of an answer nobody reads in the test.
const SHOWN: usize = 20_000;
/// Stands where a password was.
const REMOVED: &str = "(removed)";

/// A place that knows something about a callsign.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Source {
    Logbook,
    HamQth,
    Qrz,
    Qrzcq,
    HamCall,
    Callook,
    Canada,
    Usa,
    Own,
}

/// Text fields of the settings: the user and what is secret.
pub type Fields = (Option<&'static str>, Option<&'static str>);

impl Source {
    pub const ALL: [Source; 9] = [
        Source::Logbook,
        Source::HamQth,
        Source::Qrz,
        Source::Qrzcq,
        Source::HamCall,
        Source::Callook,
        Source::Canada,
        Source::Usa,
        Source::Own,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Logbook => "Your logbook",
            Source::HamQth => super::HAMQTH,
            Source::Qrz => super::QRZ,
            Source::Qrzcq => "QRZCQ",
            Source::HamCall => "HamCall.net",
            Source::Callook => "callook.info",
            Source::Canada => "List of Canada",
            Source::Usa => "List of the USA",
            Source::Own => "Your callbook file",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|s| s.label().eq_ignore_ascii_case(name))
    }

    /// What it is good for, for the settings.
    pub fn about(self) -> &'static str {
        match self {
            Source::Logbook => {
                "What your earlier contacts with a callsign say: name, place, grid, address and more. Nothing is sent."
            }
            Source::HamQth => {
                "Free, from all over the world. Register at HamQTH.com, make a key under Apps and API keys in your profile, and \
                 enter it here. Data provided by HamQTH.com."
            }
            Source::Qrz => {
                "The largest one. Needs your account at QRZ.com. Address, grid, zones and picture need their XML subscription."
            }
            Source::Qrzcq => {
                "From all over the world. Needs your account at QRZCQ.com with premium."
            }
            Source::HamCall => {
                "Needs your account at HamCall.net. With a free one you can look up 30 callsigns a day, with a paid one 1000."
            }
            Source::Callook => {
                "Free, without an account, only for callsigns of the USA. It has what the FCC knows: name, address and license."
            }
            Source::Canada => {
                "All callsigns of Canada, from its government. Loaded once, about 2 MB, and then it works without internet."
            }
            Source::Usa => {
                "All callsigns of the USA, from the FCC. Loaded once, about 200 MB, and then it works without internet."
            }
            Source::Own => {
                "A file of yours: a table with a first line such as Call,Name,Grid, a call history for N1MM, an export of HamCall, \
                 or ADIF."
            }
        }
    }

    /// Only the callsign is sent, and only to these.
    pub fn is_online(self) -> bool {
        matches!(
            self,
            Source::HamQth | Source::Qrz | Source::Qrzcq | Source::HamCall | Source::Callook
        )
    }

    /// Whether it is a file on this device that has to be loaded first.
    pub fn is_file(self) -> bool {
        matches!(self, Source::Canada | Source::Usa | Source::Own)
    }

    pub fn fields(self) -> Fields {
        match self {
            Source::HamQth => (None, Some(super::KEY)),
            Source::Qrz => (Some(super::USER), Some(super::PASSWORD)),
            Source::Qrzcq => (Some(super::QRZCQ_USER), Some(super::QRZCQ_PASSWORD)),
            Source::HamCall => (Some(super::HAMCALL_USER), Some(super::HAMCALL_PASSWORD)),
            _ => (None, None),
        }
    }

    /// Where one gets an account.
    pub fn home(self) -> Option<&'static str> {
        match self {
            Source::HamQth => Some("https://www.hamqth.com"),
            Source::Qrz => Some("https://www.qrz.com"),
            Source::Qrzcq => Some("https://www.qrzcq.com"),
            Source::HamCall => Some("https://hamcall.net"),
            Source::Callook => Some("https://callook.info"),
            _ => None,
        }
    }

    fn server(self) -> &'static str {
        match self {
            Source::HamQth => "https://www.hamqth.com",
            Source::Qrz => "https://xmldata.qrz.com",
            Source::Qrzcq => "https://ssl.qrzcq.com",
            Source::HamCall => "https://hamcall.net",
            Source::Callook => "https://callook.info",
            _ => "",
        }
    }

    /// Whether it can know a callsign at all, so that nobody is asked for nothing.
    pub fn fits(self, call: &str) -> bool {
        let call = base_call(call).to_uppercase();
        let two = call.get(..2).unwrap_or_default();
        let second = two.chars().nth(1).unwrap_or(' ');
        match self {
            Source::Callook | Source::Usa => match call.chars().next() {
                Some('K' | 'N' | 'W') => true,
                Some('A') => ('A'..='L').contains(&second),
                _ => false,
            },
            Source::Canada => match call.chars().next() {
                Some('V') => ('A'..='G').contains(&second) || ['O', 'X', 'Y'].contains(&second),
                Some('C') => ('F'..='K').contains(&second) || ['Y', 'Z'].contains(&second),
                Some('X') => ('J'..='O').contains(&second),
                _ => false,
            },
            _ => true,
        }
    }
}

/// A place with what opens it.
#[derive(Clone, PartialEq, Debug)]
pub struct Access {
    pub source: Source,
    pub user: String,
    /// A password or a key.
    pub secret: String,
    /// Of a callbook on this device.
    pub file: Option<PathBuf>,
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The key or password is wrong, so asking again is no use.
    Refused(String),
    Other(String),
}

/// The answer, and the key of the session for the next question.
pub struct Reply {
    pub person: Result<Option<Person>, Trouble>,
    pub session: Option<String>,
    /// What came back word by word, without what gives access.
    pub raw: String,
}

/// A text as part of an address.
pub(super) fn escape(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    text.bytes()
        .map(|b| match plain(b) {
            true => char::from(b).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect()
}

/// Asks for something. The address of an error could have a password in it, so only the kind of error is told.
pub fn fetch_bytes(
    url: &str,
    key: Option<&str>,
    patience: Duration,
    limit: u64,
) -> Result<(u16, Vec<u8>), String> {
    let mut question = agent().get(url);
    if let Some(key) = key {
        question = question.header("Authorization", format!("Bearer {key}"));
    }
    let answer = question
        .config()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(patience))
        .build()
        .call();
    let mut answer = answer.map_err(told)?;
    let status = answer.status().as_u16();
    let body = answer.body_mut().with_config().limit(limit);
    Ok((status, body.read_to_vec().map_err(told)?))
}

pub fn told(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "it does not answer".into(),
        ureq::Error::HostNotFound => "it cannot be found, are you online?".into(),
        ureq::Error::Io(e) => e.to_string(),
        ureq::Error::BodyExceedsLimit(_) => "the answer is too large".into(),
        _ => "the connection failed".into(),
    }
}

/// The same for a text, whatever its letters are.
pub fn fetch(url: &str, key: Option<&str>, patience: Duration) -> Result<(u16, String), String> {
    let (status, bytes) = fetch_bytes(url, key, patience, 100_000_000)?;
    let text = String::from_utf8(bytes);
    // Some of these servers are old.
    let old = |e: std::string::FromUtf8Error| {
        let bytes = e.into_bytes();
        bytes.into_iter().map(char::from).collect()
    };
    Ok((status, text.unwrap_or_else(old)))
}

/// Takes out what stands between two marks.
fn blank(text: &str, open: &str, shut: &str) -> String {
    let mut all = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        let (before, inside) = rest.split_at(at + open.len());
        all.push_str(before);
        all.push_str(REMOVED);
        rest = inside.find(shut).map_or("", |end| &inside[end..]);
    }
    all + rest
}

/// One talk with a server, which notes what is said.
struct Talk<'a> {
    server: &'a str,
    access: &'a Access,
    raw: String,
}

impl Talk<'_> {
    fn get(&mut self, path: &str, key: Option<&str>) -> Result<(u16, String), Trouble> {
        let url = format!("{}{path}", self.server);
        let answer = fetch(&url, key, PATIENT);
        let (status, text) = answer.map_err(|e| {
            self.note(&e);
            Trouble::Other(e)
        })?;
        self.note(&format!("{status}\n{text}"));
        Ok((status, text))
    }

    fn note(&mut self, text: &str) {
        let mut text = blank(text, "<Key>", "</Key>");
        text = blank(&text, "\"token\":", ",");
        for secret in [&self.access.secret, &escape(&self.access.secret)] {
            // A short word could be part of any other.
            if secret.trim().len() > 3 {
                text = text.replace(secret.as_str(), REMOVED);
            }
        }
        if !self.raw.is_empty() {
            self.raw.push_str("\n\n");
        }
        self.raw.extend(text.trim().chars().take(SHOWN));
    }

    fn hamqth(&mut self, call: &str) -> Result<Option<Person>, Trouble> {
        let path = format!(
            "/api/v2/callbook/{}?app=perfect-sdr&include=bio",
            escape(call)
        );
        let (status, text) = self.get(&path, Some(&self.access.secret))?;
        match status {
            404 => Ok(None),
            401 | 403 => Err(Trouble::Refused(
                "HamQTH does not accept the key. Make a new one there.".into(),
            )),
            200 => match read_hamqth(&text) {
                Some(HamQth::Person(person)) => Ok(Some(*person)),
                _ => Err(nonsense()),
            },
            429 => Err(Trouble::Other("it was asked too often".into())),
            n => Err(error(n)),
        }
    }

    /// QRZ.com and QRZCQ work the same way: a sign-in, and then questions with the key from it.
    fn qrz(&mut self, call: &str, session: &mut Option<String>) -> Result<Option<Person>, Trouble> {
        let program = concat!("perfect-sdr-", env!("CARGO_PKG_VERSION"));
        let name = self.access.source.label();
        let (path, read): (_, fn(&str) -> Option<Qrz>) = match self.access.source {
            Source::Qrz => ("/xml/current/", read_qrz),
            _ => ("/xml", read_qrzcq),
        };
        let ask = |talk: &mut Self, question: String| {
            let (status, text) = talk.get(&format!("{path}?{question};agent={program}"), None)?;
            read(&text).ok_or(match status {
                200 => nonsense(),
                n => error(n),
            })
        };
        // A key that was kept can have ended meanwhile; then one new sign-in is fair.
        for _ in 0..2 {
            let known = session.is_some();
            if session.is_none() {
                let (user, password) = (escape(&self.access.user), escape(&self.access.secret));
                let answer = ask(self, format!("username={user};password={password}"))?;
                *session = answer.key;
                if session.is_none() {
                    let why = answer.error.unwrap_or("no key".into());
                    return Err(Trouble::Refused(format!("{name} says: {why}")));
                }
            }
            let key = session.clone().unwrap_or_default();
            let answer = ask(self, format!("s={key};callsign={}", escape(call)))?;
            if let Some(person) = answer.person {
                return Ok(Some(person));
            }
            let error = answer.error.unwrap_or_default();
            if error.to_lowercase().starts_with("not found") {
                return Ok(None);
            }
            if answer.key.is_some() {
                return Err(Trouble::Other(format!("{name} says: {error}")));
            }
            *session = None;
            if !known {
                return Err(Trouble::Refused(format!("{name} says: {error}")));
            }
        }
        Err(Trouble::Other("the sign-in does not last".into()))
    }

    fn hamcall(&mut self, call: &str) -> Result<Option<Person>, Trouble> {
        let path = format!(
            "/call?username={}&password={}&rawlookupcsv=1&callsign={}&program=perfect-sdr",
            escape(&self.access.user),
            escape(&self.access.secret),
            escape(base_call(call)),
        );
        let (status, text) = self.get(&path, None)?;
        let text = text.trim();
        let said = |mark: &str| {
            let start = text.get(..mark.len())?;
            let rest = text.get(mark.len()..)?;
            start.eq_ignore_ascii_case(mark).then(|| rest.trim())
        };
        if said("NOT FOUND").is_some() {
            return Ok(None);
        }
        // A wrong password, or more than the account allows for a day.
        if let Some(why) = said("ERROR:") {
            return Err(Trouble::Refused(format!("HamCall.net says: {why}")));
        }
        match read_hamcall(text) {
            Some(person) => Ok(Some(person)),
            None if status != 200 => Err(error(status)),
            None => Err(nonsense()),
        }
    }

    fn callook(&mut self, call: &str) -> Result<Option<Person>, Trouble> {
        let (status, text) = self.get(&format!("/{}/json", escape(base_call(call))), None)?;
        match read_callook(&text) {
            Some(answer) => answer.map_err(Trouble::Other),
            None if status != 200 => Err(error(status)),
            None => Err(nonsense()),
        }
    }
}

fn nonsense() -> Trouble {
    Trouble::Other("the answer makes no sense".into())
}

fn error(status: u16) -> Trouble {
    Trouble::Other(format!("it answered with error {status}"))
}

/// Asks one place. `server` stands for the real ones in a test.
pub fn ask(
    server: Option<&str>,
    access: &Access,
    call: &str,
    mut session: Option<String>,
) -> Reply {
    let source = access.source;
    let mut talk = Talk {
        server: server.unwrap_or(source.server()),
        access,
        raw: String::new(),
    };
    let person = match source {
        Source::HamQth => talk.hamqth(call),
        Source::Qrz | Source::Qrzcq => talk.qrz(call, &mut session),
        Source::HamCall => talk.hamcall(call),
        Source::Callook => talk.callook(call),
        Source::Canada | Source::Usa | Source::Own => {
            let found = offline::find(access.file.as_deref(), call).map_err(Trouble::Other);
            if let Ok(Some(line)) = &found {
                talk.raw.push_str(line);
            }
            found.map(|line| line.and_then(|l| Person::from_line(&l)))
        }
        // The app knows it itself.
        Source::Logbook => Ok(None),
    };
    Reply {
        person,
        session,
        raw: talk.raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::web;

    const PERSON: &str =
        r#"{"callsign":"DL0XYZ","nick":"Eva","qth":"Teststadt","location":{"grid":"JO40"}}"#;
    const NO_SESSION: &str =
        "<QRZDatabase><Session><Error>Session Timeout</Error></Session></QRZDatabase>";
    const SIGNED_IN: &str = "<QRZDatabase><Session><Key>k1</Key></Session></QRZDatabase>";
    const FOUND: &str = "<QRZDatabase><Callsign><call>DL0XYZ</call><fname>Eva</fname></Callsign>\
        <Session><Key>k1</Key></Session></QRZDatabase>";
    const NOT_FOUND: &str =
        "<QRZDatabase><Session><Key>k1</Key><Error>Not found: Q1</Error></Session></QRZDatabase>";
    const WRONG: &str =
        "<QRZDatabase><Session><Error>Username/password incorrect</Error></Session></QRZDatabase>";

    fn access(source: Source, user: &str, secret: &str) -> Access {
        Access {
            source,
            user: user.into(),
            secret: secret.into(),
            file: None,
        }
    }

    #[test]
    fn asks_hamqth() {
        let key = access(Source::HamQth, "", "hqk_1");
        let answer = |status, body| {
            let (server, asked) = web(vec![(status, body)]);
            let reply = ask(Some(&server), &key, "DL0XYZ/P", None).person;
            (reply, asked.join().unwrap().remove(0))
        };
        let (reply, asked) = answer("200 OK", PERSON);
        assert_eq!(reply.unwrap().unwrap().name, "Eva");
        assert!(asked.starts_with("GET /api/v2/callbook/DL0XYZ%2FP?app=perfect-sdr&include=bio "));
        assert!(
            asked
                .to_lowercase()
                .contains("authorization: bearer hqk_1\r\n")
        );
        assert_eq!(answer("404 Not Found", "{}").0, Ok(None));
        assert!(matches!(
            answer("401 Unauthorized", "{}").0,
            Err(Trouble::Refused(_))
        ));
        for (status, body) in [
            ("200 OK", "<html>"),
            ("429 Too Many Requests", ""),
            ("500 Internal Server Error", ""),
        ] {
            assert!(
                matches!(answer(status, body).0, Err(Trouble::Other(_))),
                "{status}"
            );
        }
        let nobody = ask(Some("http://127.0.0.1:1"), &key, "DL0XYZ", None).person;
        assert!(matches!(nobody, Err(Trouble::Other(_))));
    }

    #[test]
    fn signs_in_at_qrz_only_when_needed() {
        let service = access(Source::Qrz, "q1abc", "a;b&c");
        let run = |answers: Vec<&'static str>, session: Option<&str>| {
            let (server, asked) = web(answers.into_iter().map(|a| ("200 OK", a)).collect());
            let reply = ask(Some(&server), &service, "DL0XYZ", session.map(String::from));
            let asked = asked.join().unwrap();
            let first = |t: String| t.lines().next().unwrap().to_string();
            (reply, asked.into_iter().map(first).collect::<Vec<_>>())
        };
        let (reply, asked) = run(vec![SIGNED_IN, FOUND], None);
        assert_eq!(reply.person.unwrap().unwrap().name, "Eva");
        assert_eq!(reply.session.as_deref(), Some("k1"));
        // What the test shows has no key in it.
        assert!(reply.raw.contains("<fname>Eva") && !reply.raw.contains("k1"));
        assert!(asked[0].contains("username=q1abc;password=a%3Bb%26c;agent=perfect-sdr-"));
        assert!(asked[1].contains("/xml/current/?s=k1;callsign=DL0XYZ;agent=perfect-sdr-"));
        // With a key that is still good, and with one that has ended.
        assert!(run(vec![FOUND], Some("k1")).0.person.unwrap().is_some());
        let (reply, asked) = run(vec![NO_SESSION, SIGNED_IN, FOUND], Some("old"));
        assert!(reply.person.unwrap().is_some());
        assert_eq!(asked.len(), 3);
        assert_eq!(run(vec![NOT_FOUND], Some("k1")).0.person, Ok(None));
        let (reply, _) = run(vec![WRONG], None);
        assert!(matches!(reply.person, Err(Trouble::Refused(t)) if t.contains("incorrect")));
        let (reply, _) = run(vec!["<html>"], Some("k1"));
        assert!(matches!(reply.person, Err(Trouble::Other(_))));
    }

    #[test]
    fn asks_the_others() {
        let run = |access: Access, answers: Vec<&'static str>, call: &str| {
            let (server, asked) = web(answers.into_iter().map(|a| ("200 OK", a)).collect());
            let reply = ask(Some(&server), &access, call, None);
            (reply, asked.join().unwrap())
        };
        let found = "<QRZCQDatabase><Callsign><call>DL0XYZ</call><name>Eva Example</name></Callsign>\
            <Session><Key>k1</Key></Session></QRZCQDatabase>";
        let qrzcq = access(Source::Qrzcq, "q1abc", "secret");
        let (reply, asked) = run(qrzcq.clone(), vec![SIGNED_IN, found], "DL0XYZ");
        assert_eq!(reply.person.unwrap().unwrap().name, "Eva");
        assert!(asked[0].starts_with("GET /xml?username=q1abc;password=secret;agent="));
        let premium =
            "<QRZCQDatabase><Session><Error>Premium Required</Error></Session></QRZCQDatabase>";
        let (reply, _) = run(qrzcq, vec![premium], "DL0XYZ");
        assert_eq!(
            reply.person,
            Err(Trouble::Refused("QRZCQ says: Premium Required".into()))
        );

        let hamcall = access(Source::HamCall, "q1abc", "secret");
        let line = "DL0XYZ, , AZ, , , Eva Example, , Test Road 1, GERMANY, , Teststadt, , , , , , , , , , , , , , , , , , , ,";
        let (reply, asked) = run(hamcall.clone(), vec![line], "OE/DL0XYZ");
        assert_eq!(reply.person.unwrap().unwrap().city, "Teststadt");
        assert!(asked[0].contains(
            "/call?username=q1abc&password=secret&rawlookupcsv=1&callsign=DL0XYZ&program=perfect-sdr "
        ));
        let (reply, _) = run(hamcall.clone(), vec!["NOT FOUND: DL0XYZ"], "DL0XYZ");
        assert_eq!(reply.person, Ok(None));
        let (reply, _) = run(
            hamcall,
            vec!["ERROR: Wrong password secret for this user"],
            "DL0XYZ",
        );
        assert!(matches!(reply.person, Err(Trouble::Refused(_))));
        assert!(reply.raw.contains("(removed)") && !reply.raw.contains("secret"));

        let callook = access(Source::Callook, "", "");
        let (reply, asked) = run(
            callook.clone(),
            vec![r#"{"status": "INVALID"}"#],
            "KZ9ZZZ/P",
        );
        assert_eq!(reply.person, Ok(None));
        assert!(asked[0].starts_with("GET /KZ9ZZZ/json "));
        let (reply, _) = run(callook, vec!["<html>"], "KZ9ZZZ");
        assert!(matches!(reply.person, Err(Trouble::Other(_))));
    }

    #[test]
    fn asks_only_who_can_know() {
        for (source, call, fits) in [
            (Source::Callook, "KZ9ZZZ", true),
            (Source::Callook, "DL/AB1ZZZ", true),
            (Source::Callook, "AP2ZZZ", false),
            (Source::Callook, "DL0XYZ", false),
            (Source::Canada, "VE9ZZZ", true),
            (Source::Canada, "VK9ZZZ", false),
            (Source::HamQth, "DL0XYZ", true),
        ] {
            assert_eq!(source.fits(call), fits, "{call}");
        }
        for source in Source::ALL {
            assert_eq!(Source::named(source.label()), Some(source));
        }
        assert_eq!(
            blank("a<Key>x</Key>b", "<Key>", "</Key>"),
            "a<Key>(removed)</Key>b"
        );
        assert_eq!(blank("a<Key>x", "<Key>", "</Key>"), "a<Key>(removed)");
    }
}
