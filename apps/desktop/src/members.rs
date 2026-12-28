// SPDX-License-Identifier: MPL-2.0

//! What is new, worked or confirmed about a station, and which lists it is in: users of LoTW, eQSL and Club Log and the
//! members of Morse clubs.
//!
//! A list comes from its owner when somebody asks for it, or once a week if that is switched on. Nothing about the person
//! is sent, but for Club Log, which wants a token and the callsign of whoever asks.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use perfect_sdr_entity::{
    About, Class, Kind, Members, Proof, Proofs, Roll, Roster, Standings, Status, Worked, band_name,
};
use perfect_sdr_logbook::{activity, band_of};
use serde_json::{Value, json};

use crate::orbit_data::{agent, keep};
use crate::station::{Station, date_at, now};

/// Which proofs make a contact confirmed, such as "card, LoTW".
pub const PROOFS: &str = "What confirms";
/// Of the person at Club Log. It is as secret as a password.
pub const TOKEN: &str = "Club Log token";
/// The lists that are renewed once a week.
pub const WEEKLY: [(Roster, &str); 3] = [
    (Roster::Lotw, "Renew the LoTW list weekly"),
    (Roster::Eqsl, "Renew the eQSL list weekly"),
    (Roster::Skcc, "Renew the SKCC list weekly"),
];

pub const HELP: &[(&str, &str)] = &[
    (
        PROOFS,
        "Which confirmations count for the marks on countries, spots and FT8. ARRL takes cards and LoTW for DXCC. The awards have their own rules and are not changed by this.",
    ),
    (
        "Users and members",
        "Lists of who uses LoTW, eQSL and Club Log, and who is in the Morse clubs SKCC and FISTS. They come from their owners when you press the button, and are marked in FT8, on spots and when you look up a callsign. Only callsigns and numbers are kept.",
    ),
    (
        TOKEN,
        "Club Log gives its list only to people with an account. Make a token there under Settings, API. It is sent to Club Log together with your callsign, and kept on this device only. The list has 5 MB, and the most wanted countries come with it.",
    ),
    (
        "Renew the LoTW list weekly",
        "Asks the owner for a newer list once a week while the app runs. A list that is still the same is not sent again.",
    ),
    (
        "Renew the eQSL list weekly",
        "Asks the owner for a newer list once a week while the app runs. A list that is still the same is not sent again.",
    ),
    (
        "Renew the SKCC list weekly",
        "Asks the owner for a newer list once a week while the app runs. A list that is still the same is not sent again.",
    ),
];

const WANTED_FILE: &str = "most-wanted.tsv";
/// When each list was asked for, and how old it was then.
const NOTES: &str = "members.json";
const WEEK: f64 = 7.0 * 86_400.0;
/// After an error nobody is asked again by itself for so long.
const REST: f64 = 86_400.0;
/// The longest file has 40 MB when it is unpacked.
const LARGEST: u64 = 200 << 20;
const PATIENT: Duration = Duration::from_secs(300);

pub fn switches() -> impl Iterator<Item = &'static str> {
    WEEKLY.into_iter().map(|w| w.1)
}

pub fn texts() -> [(&'static str, String); 2] {
    [(PROOFS, words_of(Worked::usual())), (TOKEN, String::new())]
}

/// What the list is called where it is loaded.
pub fn list_name(roster: Roster) -> &'static str {
    match roster {
        Roster::Lotw => "LoTW users",
        Roster::Eqsl => "eQSL users with AG",
        Roster::ClubLog => "Club Log users",
        Roster::Skcc => "SKCC members",
        Roster::Fists => "FISTS members",
    }
}

fn words_of(proofs: Proofs) -> String {
    let all: Vec<_> = proofs.iter().map(Proof::label).collect();
    all.join(", ")
}

fn file_of(roster: Roster) -> String {
    let name = roster.label().to_lowercase().replace(' ', "-");
    format!("members-{name}.tsv")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    /// What the server said about the age of the file. It is told back, so that nothing is loaded twice.
    pub modified: String,
    /// When the server answered last, in seconds since 1970.
    pub asked: f64,
}

/// What the owner of a list answered.
#[derive(Debug, PartialEq)]
enum News {
    Same,
    /// The number of callsigns, and what is noted about the file.
    New(usize, String),
}

type Loading = Receiver<Result<News, String>>;

/// The lists that are on this device.
#[derive(Default)]
pub struct Rolls {
    kept: RefCell<HashMap<Roster, Option<Rc<Roll>>>>,
    /// The place of each country on the list of Club Log, by DXCC number.
    wanted: RefCell<Option<Rc<HashMap<u16, u16>>>>,
    notes: RefCell<Option<BTreeMap<String, Note>>>,
    loading: Vec<(Roster, Loading)>,
    /// When it did not work.
    failed: HashMap<Roster, f64>,
    /// Goes up with every list that was loaded.
    pub changes: u64,
    /// Stands for the servers in tests.
    pub server: Option<String>,
}

/// How a server is asked.
pub struct Question {
    pub url: String,
    pub modified: String,
    /// The token and the callsign of the person, only for Club Log.
    pub account: Option<(String, String)>,
}

/// The file and its age, or nothing if it is still the same.
pub fn ask(question: &Question) -> Result<Option<(Vec<u8>, String)>, String> {
    let mut ask = agent().get(&question.url).header("Accept-Encoding", "gzip");
    if !question.modified.is_empty() {
        ask = ask.header("If-Modified-Since", &question.modified);
    }
    if let Some((token, call)) = &question.account {
        // Club Log asks for exactly this form.
        let who = format!("PerfectSDR/{} ({call})", env!("CARGO_PKG_VERSION"));
        ask = ask
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", who);
    }
    let answer = ask
        .config()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(PATIENT))
        .build()
        .call();
    let other = |e: ureq::Error| match e {
        ureq::Error::Timeout(_) => "it does not answer".to_string(),
        ureq::Error::HostNotFound => "it cannot be found, are you online?".into(),
        ureq::Error::Io(e) => e.to_string(),
        _ => "the connection failed".into(),
    };
    let mut answer = answer.map_err(other)?;
    match answer.status().as_u16() {
        200 => {}
        304 => return Ok(None),
        401 | 403 if question.account.is_some() => {
            return Err("Club Log does not accept the token. Make a new one there.".into());
        }
        429 => return Err("it was asked too often, try again tomorrow".into()),
        n => return Err(format!("it answered with error {n}")),
    }
    let modified = answer.headers().get("last-modified");
    let modified = modified.and_then(|m| m.to_str().ok()).unwrap_or("").into();
    let body = answer.body_mut().with_config().limit(LARGEST);
    Ok(Some((
        unpacked(body.read_to_vec().map_err(other)?)?,
        modified,
    )))
}

/// Takes the first file out of a ZIP, or the only one out of a GZIP. Everything else stays as it is.
fn unpacked(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut all = Vec::new();
    let done = if bytes.starts_with(&[0x1f, 0x8b]) {
        let from = flate2::read::GzDecoder::new(&bytes[..]);
        from.take(LARGEST).read_to_end(&mut all)
    } else if bytes.starts_with(b"PK\x03\x04") && bytes.len() > 30 {
        let number = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        // The name and more stand in front of the data, whose end is in the data itself.
        let start = 30 + usize::from(number(26)) + usize::from(number(28));
        let data = bytes.get(start..).unwrap_or_default();
        match number(8) {
            8 => {
                let from = flate2::read::DeflateDecoder::new(data);
                from.take(LARGEST).read_to_end(&mut all)
            }
            _ => return Err("the file is packed in an unknown way".into()),
        }
    } else {
        return Ok(bytes);
    };
    done.map_err(|_| "the file is damaged".to_string())?;
    Ok(all)
}

/// Loads a list and keeps what is needed of it.
fn load(roster: Roster, question: &Question, folder: &Path) -> Result<News, String> {
    let Some((bytes, modified)) = ask(question)? else {
        return Ok(News::Same);
    };
    let roll = roster.read(&String::from_utf8_lossy(&bytes))?;
    keep(folder, &file_of(roster), roll.text())?;
    Ok(News::New(roll.len(), modified))
}

/// The countries that most people still look for. It comes with the list of Club Log, and may be missing.
fn load_wanted(question: &Question, folder: &Path) -> Result<(), String> {
    let Some((bytes, _)) = ask(question)? else {
        return Ok(());
    };
    // The place, beginning at 1, and the DXCC number, both as a number or a text.
    let all: BTreeMap<String, Value> =
        serde_json::from_slice(&bytes).map_err(|_| "the answer makes no sense")?;
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from);
    let lines: Vec<String> = all
        .iter()
        .map(|(place, number)| format!("{place}\t{}", text(number)))
        .collect();
    match read_wanted(&lines.join("\n")).is_empty() {
        true => Err("the answer makes no sense".into()),
        false => keep(folder, WANTED_FILE, &lines.join("\n")),
    }
}

fn read_wanted(text: &str) -> HashMap<u16, u16> {
    let line = |l: &str| {
        let (place, number) = l.split_once('\t')?;
        Some((number.parse().ok()?, place.parse().ok()?))
    };
    text.lines().filter_map(line).collect()
}

impl Station {
    // How it stands

    /// What makes a contact confirmed. The person chooses it.
    pub fn proofs(&self) -> Proofs {
        let named = |t: &str| {
            Proof::ALL
                .into_iter()
                .find(|p| p.label().eq_ignore_ascii_case(t.trim()))
        };
        let all: Vec<Proof> = self.text(PROOFS).split(',').filter_map(named).collect();
        Proofs::of(&all)
    }

    pub fn toggle_proof(&mut self, proof: Proof) {
        let now = self.proofs();
        self.set_proofs(now.with(proof, !now.has(proof)));
    }

    pub fn set_proofs(&mut self, proofs: Proofs) {
        self.texts.insert(PROOFS, words_of(proofs));
        self.unsaved = true;
    }

    /// What a contact with a station on this frequency in Hz and in this mode would be worth in every way that is told
    /// apart. Fast enough for each line of a list. A mode that is not known, such as "", leaves the kind of mode out.
    pub fn standings(&self, call: &str, frequency: f64, mode: &str, about: &About) -> Standings {
        let log = self.award_log();
        let on = band_of(frequency).and_then(band_name);
        let countries = self.countries();
        log.worked
            .standings(&countries, call, about, on, Class::of(mode))
    }

    /// On which bands and in which kinds of modes something was worked, for example the country 230 of [`Kind::Entity`].
    pub fn worked_places(&self, kind: Kind, key: &str) -> Vec<(&'static str, Class, Status)> {
        self.award_log().worked.places(kind, key)
    }

    // The lists

    pub fn roll(&self, roster: Roster) -> Option<Rc<Roll>> {
        let read = || {
            let text = std::fs::read_to_string(crate::awards::folder()?.join(file_of(roster)));
            Some(Rc::new(Roll::read_kept(text.ok()?)))
        };
        let mut all = self.members.kept.borrow_mut();
        all.entry(roster).or_insert_with(read).clone()
    }

    /// Which lists a callsign is in. Fast enough for each line of a list.
    pub fn member_of(&self, call: &str) -> Members {
        let call = call.trim().to_uppercase();
        let mut all = Members::default();
        for roster in Roster::ALL {
            let Some(roll) = self.roll(roster) else {
                continue;
            };
            // A person is a member on holiday too, but a certificate of LoTW is for one callsign.
            let is_club = matches!(roster, Roster::Skcc | Roster::Fists);
            let at_home = || is_club.then(|| roll.get(activity::home(&call))).flatten();
            if let Some(said) = roll.get(&call).or_else(at_home) {
                all.note(roster, said);
            }
        }
        all
    }

    /// The lists a callsign is in, in one line, such as "LoTW, eQSL, SKCC 123S".
    pub fn member_words(&self, m: &Members) -> String {
        let of = |roster: Roster| match roster {
            _ if !m.is_in(roster) => None,
            Roster::Skcc => Some(format!("SKCC {}", m.skcc)),
            Roster::Fists => Some(format!("FISTS {}", m.fists)),
            other => Some(other.label().to_string()),
        };
        let all: Vec<_> = Roster::ALL.into_iter().filter_map(of).collect();
        all.join(", ")
    }

    /// The place of a country among those that most people still look for, as Club Log counts it.
    pub fn most_wanted(&self, dxcc: u16) -> Option<u16> {
        let read = || {
            let folder = crate::awards::folder();
            let text = folder.and_then(|f| std::fs::read_to_string(f.join(WANTED_FILE)).ok());
            Rc::new(read_wanted(&text.unwrap_or_default()))
        };
        let mut all = self.members.wanted.borrow_mut();
        all.get_or_insert_with(read).get(&dxcc).copied()
    }

    pub fn note_of(&self, name: &str) -> Note {
        let mut notes = self.members.notes.borrow_mut();
        let all = notes.get_or_insert_with(|| {
            let folder = crate::awards::folder();
            let text = folder.and_then(|f| std::fs::read_to_string(f.join(NOTES)).ok());
            let all: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
            let note = |v: &Value| Note {
                modified: v["modified"].as_str().unwrap_or("").into(),
                asked: v["asked"].as_f64().unwrap_or(0.0),
            };
            let all = all.as_object().into_iter().flatten();
            all.map(|(name, v)| (name.clone(), note(v))).collect()
        });
        all.get(name).cloned().unwrap_or_default()
    }

    pub fn set_note(&self, name: &str, note: Note) -> Result<(), String> {
        self.note_of(name);
        let mut notes = self.members.notes.borrow_mut();
        let all = notes.get_or_insert_default();
        all.insert(name.into(), note);
        let all: serde_json::Map<String, Value> = all
            .iter()
            .map(|(name, n)| {
                let note = json!({"modified": n.modified, "asked": n.asked});
                (name.clone(), note)
            })
            .collect();
        let folder = crate::awards::folder().ok_or("there is no home folder")?;
        keep(&folder, NOTES, &Value::Object(all).to_string())
    }

    pub fn is_loading_roll(&self, roster: Roster) -> bool {
        self.members.loading.iter().any(|l| l.0 == roster)
    }

    /// How many callsigns a list has, and of when it is.
    pub fn roll_words(&self, roster: Roster) -> String {
        if self.is_loading_roll(roster) {
            return "Loading".into();
        }
        match self.roll(roster) {
            Some(roll) if !roll.is_empty() => {
                let day = date_at(self.note_of(roster.label()).asked);
                format!("{} callsigns, {day}", roll.len())
            }
            _ => "Not loaded".into(),
        }
    }

    /// The names of the lists that were never loaded. Club Log wants a token of ones own, so it does not count without.
    pub fn lists_not_here(&self) -> Vec<&'static str> {
        let missing = |r: &Roster| {
            let may = *r != Roster::ClubLog || !self.text(TOKEN).trim().is_empty();
            may && self.roll(*r).is_none()
        };
        let all = Roster::ALL.into_iter().filter(missing);
        all.map(Roster::label).collect()
    }

    pub fn load_missing_lists(&mut self) {
        let missing = self.lists_not_here();
        for roster in Roster::ALL {
            if missing.contains(&roster.label())
                && let Err(e) = self.load_roll(roster)
            {
                self.complain("members", e);
            }
        }
    }

    /// Loads a list from its owner.
    pub fn load_roll(&mut self, roster: Roster) -> Result<(), String> {
        if self.is_loading_roll(roster) {
            return Ok(());
        }
        let folder = crate::awards::folder().ok_or("there is no home folder")?;
        let account = match roster {
            Roster::ClubLog => {
                let (token, call) = (self.text(TOKEN).trim(), self.first_callsign());
                if token.is_empty() {
                    return Err(
                        "Club Log wants a token of your own. Make it at clublog.org under Settings, API."
                            .into(),
                    );
                }
                if call.is_empty() {
                    return Err(
                        "Club Log wants to know your callsign. Enter it in Settings.".into(),
                    );
                }
                Some((token.to_string(), call))
            }
            _ => None,
        };
        // Without the list there is nothing the server could call the same.
        let modified = match self.roll(roster) {
            Some(_) => self.note_of(roster.label()).modified,
            None => String::new(),
        };
        let at = |url: &str| match &self.members.server {
            Some(server) => format!("{server}/{}", url.rsplit('/').next().unwrap_or_default()),
            None => url.into(),
        };
        let wanted = account.clone().map(|account| Question {
            url: at("https://clublog.org/api/v1/most-wanted"),
            modified: String::new(),
            account: Some(account),
        });
        let question = Question {
            url: at(roster.address()),
            modified,
            account,
        };
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let done = load(roster, &question, &folder);
            if let (Ok(_), Some(wanted)) = (&done, wanted)
                && let Err(e) = load_wanted(&wanted, &folder)
            {
                log::warn!(target: "awards", "The most wanted countries were not loaded: {e}");
            }
            let _ = sender.send(done);
        });
        self.members.loading.push((roster, result));
        Ok(())
    }

    /// Starts to load a list, and says why if it cannot.
    pub fn renew_roll(&mut self, roster: Roster) {
        if let Err(e) = self.load_roll(roster) {
            self.say(e);
        }
    }

    /// Whether it is time to renew a list by itself.
    fn is_due(&self, roster: Roster, now: f64) -> bool {
        let switch = WEEKLY.iter().find(|w| w.0 == roster);
        let failed = self.members.failed.get(&roster);
        switch.is_some_and(|w| self.is_on(w.1))
            && roster.renews()
            && !self.is_loading_roll(roster)
            && failed.is_none_or(|f| now - f > REST)
            && (now - self.note_of(roster.label()).asked > WEEK || self.roll(roster).is_none())
    }

    pub fn follow_members(&mut self) -> bool {
        let now = now();
        for (roster, _) in WEEKLY {
            if self.is_due(roster, now) && self.load_roll(roster).is_err() {
                self.members.failed.insert(roster, now);
            }
        }
        let mut done = Vec::new();
        self.members.loading.retain(|(roster, result)| {
            let result = match result.try_recv() {
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
                Ok(result) => result,
            };
            done.push((*roster, result));
            false
        });
        let changed = !done.is_empty();
        for (roster, result) in done {
            self.take_roll(roster, result, now);
        }
        changed
    }

    fn take_roll(&mut self, roster: Roster, result: Result<News, String>, now: f64) {
        self.members.kept.borrow_mut().remove(&roster);
        self.members.changes += 1;
        self.members.wanted.take();
        let name = roster.label();
        let noted = result.and_then(|news| {
            let (modified, words) = match news {
                News::Same => (
                    self.note_of(name).modified,
                    format!("The list of {name} is still the newest"),
                ),
                News::New(count, modified) => {
                    (modified, format!("{count} callsigns of {name} are here"))
                }
            };
            let asked = now;
            self.set_note(name, Note { modified, asked })?;
            Ok(words)
        });
        match noted {
            Ok(words) => {
                self.members.failed.remove(&roster);
                self.say(words);
            }
            Err(e) => {
                self.members.failed.insert(roster, now);
                self.complain("awards", format!("The list of {name} was not loaded: {e}"));
            }
        }
    }

    /// The lists, for the tools.
    pub fn members_json(&self) -> Value {
        let of = |roster: Roster| {
            let note = self.note_of(roster.label());
            let weekly = WEEKLY.iter().find(|w| w.0 == roster);
            json!({
                "name": roster.label(),
                "callsigns": self.roll(roster).map(|r| r.len()),
                "loaded": Some(note.asked).filter(|a| *a > 0.0).map(date_at),
                "loading": self.is_loading_roll(roster),
                "renews_weekly": weekly.map(|w| self.is_on(w.1)),
            })
        };
        json!(Roster::ALL.map(of))
    }

    /// The lists a callsign is in, for the tool `lookup`.
    pub fn member_json(&self, call: &str) -> Value {
        let m = self.member_of(call);
        let some = |t: &str| Some(t.to_string()).filter(|t| !t.is_empty());
        json!({
            "lotw_last_upload": m.lotw, "eqsl_ag": m.eqsl, "club_log": m.club_log,
            "club_log_oqrs": m.oqrs, "skcc": some(&m.skcc), "fists": some(&m.fists),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::web;

    fn question(server: &str, modified: &str) -> Question {
        Question {
            url: server.into(),
            modified: modified.into(),
            account: None,
        }
    }

    #[test]
    fn loads_a_list_only_if_it_is_new() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        std::fs::create_dir_all(&folder).unwrap();
        let age = "Sun, 27 Dec 2026 04:02:39 GMT";
        let (server, asked) = web(vec![
            (
                "200 OK\r\nLast-Modified: Sun, 27 Dec 2026 04:02:39 GMT",
                "DL0XYZ,2026-12-01,00:00:00\nQ1ABC,2026-12-02,00:00:00\n",
            ),
            ("304 Not Modified", ""),
            ("200 OK", "<html>"),
            ("404 Not Found", ""),
        ]);
        let go = |modified| load(Roster::Lotw, &question(&server, modified), &folder);
        assert_eq!(go(""), Ok(News::New(2, age.into())));
        assert_eq!(go(age), Ok(News::Same));
        assert!(go("").is_err());
        assert!(go("").is_err());
        // What was there stays.
        let kept = std::fs::read_to_string(folder.join("members-lotw.tsv")).unwrap();
        assert_eq!(Roll::read_kept(kept).get("DL0XYZ"), Some("20261201"));
        let asked = asked.join().unwrap();
        let says = |n: usize, t: &str| asked[n].to_lowercase().contains(&t.to_lowercase());
        assert!(!says(0, "If-Modified-Since"));
        assert!(says(1, &format!("If-Modified-Since: {age}")));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn tells_club_log_who_asks() {
        let (server, asked) = web(vec![("401 Unauthorized", "{}")]);
        let mut question = question(&server, "");
        question.account = Some(("cl_1".into(), "Q1ABC".into()));
        let e = ask(&question).unwrap_err();
        assert!(e.contains("token"), "{e}");
        let asked = asked.join().unwrap().remove(0);
        assert!(asked.contains("Bearer cl_1"), "{asked}");
        assert!(asked.contains(" (Q1ABC)\r\n"), "{asked}");
    }

    #[test]
    fn unpacks_what_comes() {
        use std::io::Write;
        let text = b"DL0XYZ".repeat(50);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&text).unwrap();
        assert_eq!(unpacked(gz.finish().unwrap()).unwrap(), text);
        let mut raw = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        raw.write_all(&text).unwrap();
        let mut zip = b"PK\x03\x04\x14\0\0\0\x08\0".to_vec();
        zip.extend([0; 16]);
        zip.extend([5, 0, 0, 0]);
        zip.extend(b"a.txt");
        zip.extend(raw.finish().unwrap());
        zip.extend(b"PK\x01\x02 and so on");
        assert_eq!(unpacked(zip.clone()).unwrap(), text);
        zip.truncate(40);
        assert!(unpacked(zip).is_err());
        assert_eq!(unpacked(text.clone()).unwrap(), text);
    }

    #[test]
    fn reads_the_most_wanted_countries() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        std::fs::create_dir_all(&folder).unwrap();
        let (server, _) = web(vec![("200 OK", r#"{"1":"344","2":123}"#), ("200 OK", "[]")]);
        assert_eq!(load_wanted(&question(&server, ""), &folder), Ok(()));
        assert!(load_wanted(&question(&server, ""), &folder).is_err());
        let all = read_wanted(&std::fs::read_to_string(folder.join(WANTED_FILE)).unwrap());
        assert_eq!((all[&344], all[&123]), (1, 2));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
