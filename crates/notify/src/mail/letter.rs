// SPDX-License-Identifier: MPL-2.0

//! The text of a letter as it goes over the line (RFC 5322).

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::Letter;

/// A longer line is not allowed in a letter.
const LONGEST: usize = 900;

/// An address that is safe in a command and in a header.
#[derive(Clone, PartialEq, Debug)]
pub struct Address {
    name: String,
    pub plain: String,
}

impl Address {
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (name, plain) = match text.strip_suffix('>').and_then(|t| t.rsplit_once('<')) {
            Some((name, plain)) => (name.trim().trim_matches('"'), plain.trim()),
            None => ("", text),
        };
        let good = |c: char| c.is_ascii_graphic() && !"<>()[],;:\\\"".contains(c);
        let halves = plain.rsplit_once('@');
        let whole = halves.is_some_and(|(user, host)| {
            !user.is_empty() && !host.is_empty() && !user.contains('@') && plain.len() <= 254
        });
        if !whole || !plain.chars().all(good) || text.contains(char::is_control) {
            let shown: String = text.chars().filter(|c| !c.is_control()).take(80).collect();
            return Err(format!("\"{shown}\" is no e-mail address"));
        }
        Ok(Self {
            name: one_line(name),
            plain: plain.into(),
        })
    }

    fn header(&self) -> String {
        if self.name.is_empty() {
            return self.plain.clone();
        }
        let simple = |c: char| c.is_ascii_alphanumeric() || c == ' ';
        let name = match self.name.len() < 60 && self.name.chars().all(simple) {
            true => self.name.clone(),
            false => encoded(&self.name),
        };
        format!("{name} <{}>", self.plain)
    }
}

/// Nothing in it can begin another header.
fn one_line(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words as in RFC 2047, for letters that a header cannot have otherwise.
fn encoded(text: &str) -> String {
    let mut words = vec![String::new()];
    for c in text.chars() {
        // 45 bytes become 60 letters, and a word may have 75.
        if words.last().is_some_and(|w| w.len() + c.len_utf8() > 45) {
            words.push(String::new());
        }
        words.last_mut().expect("there is one").push(c);
    }
    let words: Vec<_> = words
        .iter()
        .map(|w| format!("=?utf-8?B?{}?=", STANDARD.encode(w)))
        .collect();
    words.join("\r\n ")
}

fn subject(text: &str) -> String {
    let text = one_line(text);
    match text.is_ascii() && text.len() < 200 && !text.contains("=?") {
        true => text,
        false => encoded(&text),
    }
}

/// Year, month and day of a day since 1970. Years begin in March here, so that the odd day comes last.
fn date(day: u64) -> (u64, u64, u64) {
    let day = day + 719_468;
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (era * 400 + year + u64::from(month <= 2), month, day)
}

/// The time as a letter has it, in UTC.
fn stamp(seconds: u64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = date(days);
    format!(
        "{}, {day:02} {} {year} {:02}:{:02}:{:02} +0000",
        DAYS[(days % 7) as usize],
        MONTHS[month as usize - 1],
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// The text with line ends as in letters, and how it is encoded.
fn body(text: &str) -> (&'static str, String) {
    let lines: Vec<_> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let plain = |c: char| c == '\t' || c == ' ' || c.is_ascii_graphic();
    if lines
        .iter()
        .all(|l| l.len() < LONGEST && l.chars().all(plain))
    {
        return ("7bit", lines.join("\r\n"));
    }
    let letters = STANDARD.encode(lines.join("\r\n"));
    let lines: Vec<_> = letters
        .as_bytes()
        .chunks(76)
        .map(|l| str::from_utf8(l).expect("base64 is ASCII"))
        .collect();
    ("base64", lines.join("\r\n"))
}

/// Everything between `DATA` and the point that ends it.
pub fn write(letter: &Letter, from: &Address, to: &[Address]) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let host = from.plain.rsplit('@').next().unwrap_or_default();
    let to: Vec<_> = to.iter().map(Address::header).collect();
    let (encoding, text) = body(&letter.text);
    let head = [
        format!("Date: {}", stamp(now)),
        format!("From: {}", from.header()),
        format!("To: {}", to.join(",\r\n ")),
        format!("Subject: {}", subject(&letter.subject)),
        format!("Message-ID: <{}@{host}>", uuid::Uuid::new_v4()),
        "MIME-Version: 1.0".into(),
        "Content-Type: text/plain; charset=utf-8".into(),
        format!("Content-Transfer-Encoding: {encoding}"),
    ];
    format!("{}\r\n\r\n{text}\r\n", head.join("\r\n"))
}

/// A line with only a point would end the letter, so every point at the start of a line is doubled.
pub fn stuffed(text: &str) -> String {
    let text = text.replace("\r\n.", "\r\n..");
    match text.starts_with('.') {
        true => format!(".{text}"),
        false => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        let read = |text| Address::read(text).map(|a| a.header());
        assert_eq!(read(" q1abc@example.org ").unwrap(), "q1abc@example.org");
        let named = read("\"Shack PC\" <q1abc@example.org>").unwrap();
        assert_eq!(named, "Shack PC <q1abc@example.org>");
        let named = read("Zoë <q1abc@example.org>").unwrap();
        assert_eq!(named, "=?utf-8?B?Wm/Dqw==?= <q1abc@example.org>");
        for wrong in [
            "",
            "q1abc",
            "@example.org",
            "q1abc@",
            "a@b@c",
            "a b@example.org",
            "q1abc@example.org\r\nRCPT TO:<q2xyz@example.org>",
            "q1abc@example.org\r\nBcc: q2xyz@example.org",
            "A\nBcc: b <q1abc@example.org>",
            "a@example.org>, <b@example.org",
            "a@example.org, b@example.org",
            "zoë@example.org",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn nothing_adds_a_header() {
        let letter = Letter {
            subject: "New\r\nBcc: q2xyz@example.org\n\nHello".into(),
            text: "Body".into(),
            ..Letter::default()
        };
        let from = Address::read("Q1ABC <q1abc@example.org>").unwrap();
        let text = write(&letter, &from, std::slice::from_ref(&from));
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert_eq!(body, "Body\r\n");
        let names: Vec<_> = head
            .split("\r\n")
            .map(|l| l.split(':').next().unwrap())
            .collect();
        let expected = [
            "Date",
            "From",
            "To",
            "Subject",
            "Message-ID",
            "MIME-Version",
            "Content-Type",
            "Content-Transfer-Encoding",
        ];
        assert_eq!(names, expected);
        assert!(!head.replace("\r\n", "").contains(['\r', '\n']));
        assert!(head.contains("\r\nSubject: New Bcc: q2xyz@example.org Hello\r\n"));
    }

    #[test]
    fn encodes_a_subject() {
        assert_eq!(subject("Q1ABC on 20 m"), "Q1ABC on 20 m");
        assert_eq!(subject("Grüße"), "=?utf-8?B?R3LDvMOfZQ==?=");
        let long = "ü".repeat(200);
        let sent = subject(&long);
        let mut back = Vec::new();
        for line in sent.split("\r\n ") {
            assert!(line.len() <= 75);
            let word = line.strip_prefix("=?utf-8?B?").unwrap();
            let word = STANDARD.decode(word.strip_suffix("?=").unwrap()).unwrap();
            // Every word has to be readable by itself.
            back.push(String::from_utf8(word).unwrap());
        }
        assert_eq!(back.concat(), long);
    }

    #[test]
    fn writes_the_time() {
        assert_eq!(stamp(0), "Thu, 01 Jan 1970 00:00:00 +0000");
        assert_eq!(stamp(951_782_400), "Tue, 29 Feb 2000 00:00:00 +0000");
        assert_eq!(stamp(1_772_323_199), "Sat, 28 Feb 2026 23:59:59 +0000");
        assert_eq!(stamp(1_772_323_200), "Sun, 01 Mar 2026 00:00:00 +0000");
    }

    #[test]
    fn writes_the_body() {
        assert_eq!(
            body("one\ntwo\r\n.three"),
            ("7bit", "one\r\ntwo\r\n.three".into())
        );
        let (encoding, sent) = body(&"Grüße\n".repeat(30));
        assert_eq!(encoding, "base64");
        assert!(sent.split("\r\n").all(|l| l.len() <= 76));
        let back = STANDARD.decode(sent.replace("\r\n", "")).unwrap();
        assert_eq!(back, "Grüße\r\n".repeat(30).as_bytes());
        // A single return is not allowed in a letter, and neither is a very long line.
        assert_eq!(body("a\rb").0, "base64");
        assert_eq!(body(&"a".repeat(2000)).0, "base64");
        assert_eq!(stuffed(".\r\n.a\r\nb."), "..\r\n..a\r\nb.");
    }
}
