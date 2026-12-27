// SPDX-License-Identifier: MPL-2.0

//! Who uses LoTW, eQSL and Club Log, and who is a member of a Morse club. The lists come from files that a person loads for
//! own use; the app does not bring them along.

use std::fmt::Write;

use serde::Deserializer as _;
use serde::de::{IgnoredAny, MapAccess, Visitor};

/// The lists, with where they are.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Roster {
    Lotw,
    Eqsl,
    ClubLog,
    Skcc,
    Fists,
}

/// What the lists say about a callsign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Members {
    /// The day of the last upload to LoTW, such as 20261224.
    pub lotw: Option<u32>,
    /// Whether eQSL has checked who it is ("Authenticity Guaranteed"), which its awards ask for.
    pub eqsl: bool,
    pub club_log: bool,
    /// Whether cards can be asked for at Club Log (OQRS).
    pub oqrs: bool,
    /// The number at the Straight Key Century Club with its letters, such as 1234T.
    pub skcc: String,
    /// The number at FISTS.
    pub fists: String,
}

impl Members {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn is_in(&self, roster: Roster) -> bool {
        match roster {
            Roster::Lotw => self.lotw.is_some(),
            Roster::Eqsl => self.eqsl,
            Roster::ClubLog => self.club_log,
            Roster::Skcc => !self.skcc.is_empty(),
            Roster::Fists => !self.fists.is_empty(),
        }
    }

    /// Notes what stands beside the callsign in a list.
    pub fn note(&mut self, roster: Roster, said: &str) {
        match roster {
            Roster::Lotw => self.lotw = Some(said.parse().unwrap_or(0)),
            Roster::Eqsl => self.eqsl = true,
            Roster::ClubLog => (self.club_log, self.oqrs) = (true, said == OQRS),
            Roster::Skcc => self.skcc = said.into(),
            Roster::Fists => self.fists = said.into(),
        }
    }
}

const OQRS: &str = "OQRS";

/// A list in a small form: one text with a line for each callsign, in order, and where the lines begin. The largest one
/// has more than 200 000 callsigns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roll {
    text: String,
    starts: Vec<u32>,
}

/// A callsign in the way it is looked for, or nothing if it is none.
fn call_in(text: &str) -> Option<String> {
    let call = text.trim().to_uppercase();
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'/';
    let good = (3..=20).contains(&call.len()) && call.bytes().all(allowed);
    (good && call.bytes().any(|b| b.is_ascii_digit())).then_some(call)
}

impl Roll {
    fn new(mut all: Vec<(String, String)>) -> Self {
        all.sort();
        // The last one is the newest of a callsign that is there twice.
        all.reverse();
        all.dedup_by(|a, b| a.0 == b.0);
        all.reverse();
        let mut text = String::new();
        for (call, said) in all {
            let _ = writeln!(text, "{call}\t{said}");
        }
        Self::read_kept(text)
    }

    /// Takes a list that [`Roll::text`] gave.
    pub fn read_kept(text: String) -> Self {
        let mut starts = Vec::new();
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            if line.contains('\t') {
                starts.push(at as u32);
            }
            at += line.len();
        }
        Self { text, starts }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    fn line(&self, at: usize) -> (&str, &str) {
        let line = &self.text[self.starts[at] as usize..];
        let line = line.split('\n').next().unwrap_or_default();
        line.split_once('\t').unwrap_or((line, ""))
    }

    /// What stands beside a callsign, if it is in the list. The callsign has to be in capitals.
    pub fn get(&self, call: &str) -> Option<&str> {
        let (mut from, mut to) = (0, self.starts.len());
        while from < to {
            let middle = (from + to) / 2;
            let (known, said) = self.line(middle);
            match known.cmp(call) {
                std::cmp::Ordering::Equal => return Some(said),
                std::cmp::Ordering::Less => from = middle + 1,
                std::cmp::Ordering::Greater => to = middle,
            }
        }
        None
    }
}

/// Takes the callsigns out of the file of Club Log one by one. The file has more than 30 MB.
struct Users(Vec<(String, String)>);

struct User(bool);

impl<'de> serde::Deserialize<'de> for User {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reader;
        impl<'de> Visitor<'de> for Reader {
            type Value = User;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a user of Club Log")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<User, A::Error> {
                let mut oqrs = false;
                while let Some(name) = map.next_key::<String>()? {
                    match name.as_str() {
                        "oqrs" => oqrs = map.next_value::<Option<bool>>()?.unwrap_or(false),
                        _ => drop(map.next_value::<IgnoredAny>()?),
                    }
                }
                Ok(User(oqrs))
            }
        }
        from.deserialize_map(Reader)
    }
}

impl<'de> Visitor<'de> for Users {
    type Value = Vec<(String, String)>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the users of Club Log")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Self::Value, A::Error> {
        while let Some((call, user)) = map.next_entry::<String, User>()? {
            // Logs from several places are there as 1A0C_14.
            if let Some(call) = call_in(call.split('_').next().unwrap_or_default()) {
                let said = if user.0 { OQRS } else { "" };
                self.0.push((call, said.into()));
            }
        }
        Ok(self.0)
    }
}

impl Roster {
    pub const ALL: [Roster; 5] = [
        Roster::Lotw,
        Roster::Eqsl,
        Roster::ClubLog,
        Roster::Skcc,
        Roster::Fists,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Roster::Lotw => "LoTW",
            Roster::Eqsl => "eQSL",
            Roster::ClubLog => "Club Log",
            Roster::Skcc => "SKCC",
            Roster::Fists => "FISTS",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let same = |r: &Roster| r.label().eq_ignore_ascii_case(name.trim());
        Self::ALL.into_iter().find(same)
    }

    /// Where the list is. See the README beside the country file for what their owners say about it.
    pub fn address(self) -> &'static str {
        match self {
            Roster::Lotw => "https://lotw.arrl.org/lotw-user-activity.csv",
            Roster::Eqsl => "https://www.eqsl.cc/qslcard/DownloadedFiles/AGMemberlist.txt",
            Roster::ClubLog => "https://clublog.org/api/v1/reference/clublog-users",
            Roster::Skcc => "https://www.skccgroup.com/membership_data/skccdata.txt",
            Roster::Fists => "https://www.g4bki.com/call_history/fists.txt",
        }
    }

    /// Whether the app may renew it by itself once a week. Club Log wants no downloads by a clock, and the list of FISTS
    /// members is not made any more after 2026.
    pub fn renews(self) -> bool {
        matches!(self, Roster::Lotw | Roster::Eqsl | Roster::Skcc)
    }

    /// Reads the file of the owner.
    pub fn read(self, text: &str) -> Result<Roll, String> {
        let wrong = || format!("This is no list of {}", self.label());
        if self == Roster::ClubLog {
            let mut reader = serde_json::Deserializer::from_str(text);
            let all = reader.deserialize_map(Users(Vec::new()));
            let all = all.map_err(|_| wrong())?;
            return match all.is_empty() {
                true => Err(wrong()),
                false => Ok(Roll::new(all)),
            };
        }
        let mut all = Vec::new();
        let mut lines = 0;
        for line in text.lines().map(str::trim) {
            // Beside people who have died there is a sign in both clubs.
            if line.is_empty() || line.starts_with(['#', '!']) || line.starts_with("List of AG") {
                continue;
            }
            lines += 1;
            all.extend(self.read_line(line));
        }
        // A page that says sorry has some words that look like callsigns.
        if all.len() * 2 <= lines {
            return Err(wrong());
        }
        // The line with the names of the columns, and those who are not there any more.
        all.retain(|a| !a.0.is_empty());
        match all.is_empty() {
            true => Err(wrong()),
            false => Ok(Roll::new(all)),
        }
    }

    fn read_line(self, line: &str) -> Option<(String, String)> {
        match self {
            // 1A0C,2026-07-27,15:21:03
            Roster::Lotw => {
                let (call, rest) = line.split_once(',')?;
                let day = rest.split(',').next()?.replace('-', "");
                let good = day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit());
                Some((call_in(call)?, day)).filter(|_| good)
            }
            Roster::Eqsl => Some((call_in(line.trim_end_matches('*'))?, String::new())),
            // SKCCNR|CALL|NAME|QTH|SPC|OLDCALL|...
            Roster::Skcc => {
                let mut cells = line.split('|');
                let (number, call) = (cells.next()?.trim(), cells.next()?.trim());
                if number == "SKCCNR" {
                    return Some((String::new(), String::new()));
                }
                let good = number.starts_with(|c: char| c.is_ascii_digit());
                // Such as N0CALL/SK, who has died, or an earlier callsign with /EX.
                let there = match call.rsplit_once('/') {
                    Some((_, "SK" | "EX")) => String::new(),
                    _ => call_in(call)?,
                };
                Some((there, number.to_uppercase())).filter(|_| good)
            }
            // CALL,NAME,NUMBER,FISTS, or a list of one's own with the number somewhere behind the callsign.
            Roster::Fists => {
                let mut cells = line.split([',', ';', '\t', ' ']);
                let call = call_in(cells.next()?)?;
                let is_number = |c: &&str| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit());
                Some((call, cells.find(is_number)?.into()))
            }
            Roster::ClubLog => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_files_as_they_are() {
        let lotw =
            "1A0C,2026-07-27,15:21:03\n2A/DL0XYZ,2012-01-04,22:24:58\nDL0XYZ,2026-12-01,00:00:00\n";
        let all = Roster::Lotw.read(lotw).unwrap();
        assert_eq!(
            (all.len(), all.get("DL0XYZ"), all.get("DL0XY")),
            (3, Some("20261201"), None)
        );
        let eqsl =
            "List of AG members as of 31-Oct-2026 08:19 UTC\r\ndl0xyz\r\nQ1ABC/P*\r\n10AD2814\r\n";
        let all = Roster::Eqsl.read(eqsl).unwrap();
        assert_eq!((all.len(), all.get("DL0XYZ")), (3, Some("")));
        assert!(all.get("Q1ABC/P").is_some());
        let club_log = r#"{"DL0XYZ": {"firstqso": "2012-07-01 06:25:58", "oqrs": true, "last-lotw": null},
            "Q1ABC_14": {"lastupload": null, "locator": "JN61FV", "oqrs": false}}"#;
        let all = Roster::ClubLog.read(club_log).unwrap();
        assert_eq!(
            (all.get("DL0XYZ"), all.get("Q1ABC")),
            (Some("OQRS"), Some(""))
        );
        let skcc = "SKCCNR|CALL|NAME|QTH|SPC|OLDCALL|SKCC|DXCODE|JOINDATE\n12S|DL0XYZ|Eva|X|||12|230|02 Jan 2006\n\
            13|Q1ABC/SK|Max|X|||13|230|02 Jan 2006\n";
        let all = Roster::Skcc.read(skcc).unwrap();
        assert_eq!((all.get("DL0XYZ"), all.get("Q1ABC")), (Some("12S"), None));
        let fists = "#SK Q1ABC,Max,172,FISTS\nDL0XYZ,Eva,23516,FISTS\n";
        let all = Roster::Fists.read(fists).unwrap();
        assert_eq!((all.len(), all.get("DL0XYZ")), (1, Some("23516")));
        let own = Roster::Fists.read("DL0XYZ;77\nQ1ABC 78\n").unwrap();
        assert_eq!(own.get("Q1ABC"), Some("78"));
    }

    #[test]
    fn keeps_a_list_small() {
        let text: String = (0..900)
            .map(|n| format!("DL{}AB{n},{n}\n", n % 10))
            .collect();
        let all = Roster::Fists.read(&text).unwrap();
        assert_eq!(all.len(), 900);
        for n in 0..900 {
            let call = format!("DL{}AB{n}", n % 10);
            assert_eq!(all.get(&call), Some(n.to_string().as_str()));
        }
        assert_eq!(Roll::read_kept(all.text().into()), all);
        assert!(Roll::read_kept(String::new()).get("DL0XYZ").is_none());
        // The newest one of two.
        let twice = "DL0XYZ,2012-01-04,1\nDL0XYZ,2026-01-04,1\n";
        assert_eq!(
            Roster::Lotw.read(twice).unwrap().get("DL0XYZ"),
            Some("20260104")
        );
    }

    #[test]
    fn refuses_what_is_no_list() {
        for roster in Roster::ALL {
            for wrong in ["", "<html>\n<p>sorry\n</html>", "{}", "[]", "a,b\n1,2\n"] {
                assert!(roster.read(wrong).is_err(), "{roster:?} {wrong}");
            }
            assert_eq!(Roster::named(&roster.label().to_lowercase()), Some(roster));
        }
    }

    #[test]
    fn puts_the_lists_together() {
        let mut all = Members::default();
        assert!(all.is_empty());
        for (roster, said) in Roster::ALL
            .into_iter()
            .zip(["20261201", "", OQRS, "12S", "7"])
        {
            assert!(!all.is_in(roster));
            all.note(roster, said);
            assert!(all.is_in(roster));
        }
        assert_eq!((all.lotw, all.oqrs), (Some(20261201), true));
    }
}
