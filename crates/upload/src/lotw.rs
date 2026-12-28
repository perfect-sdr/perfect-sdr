// SPDX-License-Identifier: MPL-2.0

//! Logbook of the World of the ARRL.
//!
//! It takes only contacts that are signed with the certificate of the person. The free program TQSL of the ARRL does
//! that and sends them; here it is only started, as <https://lotw.arrl.org/lotw-help/cmdline/> describes. Fetching what
//! was confirmed is written from <https://lotw.arrl.org/lotw-help/developer-query-qsos-qsls/>.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use perfect_sdr_logbook::{Contact, new_id};

use crate::mark::{file, record};
use crate::report::{head, read};
use crate::web::{plain, query};
use crate::{Account, Answer, Confirmed, Halt, Item, Service, Tell, Web};

const NAME: &str = "LoTW";
/// Contacts in one file.
const GROUP: usize = 5000;
/// Then it probably waits for somebody to press a button.
const LONGEST: Duration = Duration::from_secs(600);

/// A place that was set up in TQSL.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Location {
    pub name: String,
    pub call: String,
    /// Its locator, or several with commas between them. Empty if none was entered.
    pub grid: String,
    /// The number of its country in the DXCC list.
    pub dxcc: String,
}

/// Where TQSL is, if it is where its installer puts it. `typed` is what the person says.
pub fn find_tqsl(typed: &str) -> Option<PathBuf> {
    let typed = typed.trim();
    if !typed.is_empty() {
        let path = PathBuf::from(typed);
        // On a Mac a program is a folder.
        let inside = path.join("Contents/MacOS/tqsl");
        return [inside, path].into_iter().find(|p| p.is_file());
    }
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for folder in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(folder) = std::env::var_os(folder) {
                places.push(Path::new(&folder).join("TrustedQSL/tqsl.exe"));
            }
        }
    } else if cfg!(target_os = "macos") {
        for folder in ["/Applications/TrustedQSL", "/Applications"] {
            places.push(Path::new(folder).join("tqsl.app/Contents/MacOS/tqsl"));
        }
    }
    let program = if cfg!(windows) { "tqsl.exe" } else { "tqsl" };
    if let Some(all) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&all).map(|folder| folder.join(program)));
    }
    places.into_iter().find(|p| p.is_file())
}

/// The station locations in the file in which TQSL keeps them, below the home folder of the person.
pub fn locations(home: &Path) -> Vec<Location> {
    let folder = if cfg!(windows) {
        "AppData/Roaming/TrustedQSL"
    } else {
        ".tqsl"
    };
    let text = std::fs::read_to_string(home.join(folder).join("station_data"));
    read_locations(&text.unwrap_or_default())
}

fn read_locations(text: &str) -> Vec<Location> {
    let Ok(document) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    let stations = document
        .descendants()
        .filter(|n| n.has_tag_name("StationData"));
    stations
        .filter_map(|station| {
            let text = |name: &str| {
                let field = station.children().find(|n| n.has_tag_name(name));
                let text = field.and_then(|f| f.text()).unwrap_or_default();
                text.trim().to_string()
            };
            Some(Location {
                name: station.attribute("name")?.to_string(),
                call: text("CALL").to_uppercase(),
                grid: text("GRIDSQUARE").to_uppercase(),
                dxcc: text("DXCC"),
            })
        })
        .collect()
}

pub fn check(account: &Account) -> Result<(), String> {
    if account.call.trim().is_empty() {
        return Err("Enter your callsign in Callsign and place first".into());
    }
    if find_tqsl(&account.place).is_none() {
        return Err(match account.place.trim() {
            "" => "Install the program TQSL of the ARRL first and set up your certificate in it"
                .into(),
            _ => "There is no TQSL at this place".to_string(),
        });
    }
    // Without a name of a station location, each contact finds its own when it is sent.
    Ok(())
}

/// The name of the station location for a contact. The person has named one, or it is the one that fits.
fn location_of(contact: &Contact, account: &Account, all: &[Location]) -> Result<String, String> {
    let named = account.station.trim();
    if !named.is_empty() {
        return Ok(named.into());
    }
    let call = match contact.get("STATION_CALLSIGN").trim() {
        "" => account.call.trim(),
        call => call,
    }
    .to_uppercase();
    let own: Vec<_> = all.iter().filter(|l| l.call == call).collect();
    match own[..] {
        [] => {
            return Err(format!(
                "TQSL has no station location for {call}. Create one there first"
            ));
        }
        [one] => return Ok(one.name.clone()),
        _ => {}
    }
    let grid = contact.get("MY_GRIDSQUARE").trim().to_uppercase();
    if grid.is_empty() {
        return Err(format!(
            "TQSL has several station locations for {call}, and your own locator is missing in this contact"
        ));
    }
    // The first six letters say more than the first four.
    for letters in [6, 4] {
        let Some(wanted) = grid.get(..letters) else {
            continue;
        };
        let near = |l: &&&Location| {
            let mut grids = l.grid.split(',');
            grids.any(|g| g.trim().get(..letters) == Some(wanted))
        };
        let fits: Vec<_> = own.iter().filter(near).collect();
        match fits[..] {
            [] => {}
            [one] => return Ok(one.name.clone()),
            _ => {
                return Err(format!(
                    "Several station locations in TQSL are for {call} in {wanted}. Choose one of them in the settings"
                ));
            }
        }
    }
    Err(format!(
        "None of your station locations in TQSL is for {call} in {grid}"
    ))
}

/// LoTW knows the states of the USA only by their two letters. `dxcc` is the country of the station location.
fn check_state(contact: &Contact, dxcc: &str) -> Result<(), String> {
    let country = match contact.get("MY_DXCC").trim() {
        "" => dxcc,
        country => country,
    };
    // Alaska and Hawaii are countries of their own for amateurs, and states too.
    let is_american = matches!(country.parse(), Ok(6 | 110 | 291));
    let state = contact.get("MY_STATE").trim();
    let is_code = state.len() == 2 && state.bytes().all(|b| b.is_ascii_alphabetic());
    if is_american && !state.is_empty() && !is_code {
        return Err(format!(
            "Your own state has to be two letters, such as TX for Texas, and not {state}"
        ));
    }
    Ok(())
}

/// Contacts with the station location that signs them.
type Places<'a> = Vec<(String, Vec<&'a Item>)>;

/// Sorts contacts by their station location. The others come with the reason why they have none.
fn by_location<'a>(
    web: &Web,
    account: &Account,
    items: &[&'a Item],
) -> (Places<'a>, Vec<(&'a Item, String)>) {
    let all = web.home.as_deref().map(locations).unwrap_or_default();
    let (mut places, mut without) = (Places::new(), Vec::new());
    for &item in items {
        let place = location_of(&item.contact, account, &all).and_then(|name| {
            let known = all.iter().find(|l| l.name == name);
            check_state(&item.contact, known.map_or("", |l| &l.dxcc))?;
            Ok(name)
        });
        match place {
            Err(why) => without.push((item, why)),
            Ok(name) => match places.iter_mut().find(|p| p.0 == name) {
                Some(place) => place.1.push(item),
                None => places.push((name, vec![item])),
            },
        }
    }
    (places, without)
}

/// A file that is gone when it is not needed any more.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Writes the contacts where TQSL can read them.
fn write_log(account: &Account, group: &[&Item]) -> Result<Passing, Halt> {
    let one = |i: &&Item| record(&i.contact, &account.call);
    let lines: Vec<String> = group.iter().map(one).collect();
    let name = format!("perfect-sdr-{}.adi", new_id());
    let log = Passing(std::env::temp_dir().join(name));
    std::fs::write(&log.0, file(&lines))
        .map_err(|e| Halt::later(format!("The file for TQSL cannot be written: {e}")))?;
    Ok(log)
}

fn program(account: &Account) -> Result<PathBuf, Halt> {
    find_tqsl(&account.place).ok_or_else(|| Halt::Stop("TQSL is gone".into()))
}

pub fn upload(web: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let program = program(account)?;
    let (places, without) = by_location(web, account, items);
    for (item, why) in without {
        if !tell(&item.id, Answer::Refused(why)) {
            return Ok(());
        }
    }
    for (station, items) in &places {
        let mut groups: Vec<&[&Item]> = items.chunks(GROUP).rev().collect();
        while let Some(group) = groups.pop() {
            let log = write_log(account, group)?;
            let end = run(web, &program, account, station, &log.0, None)?;
            if !matches!(end.code, 0 | 8 | 9) {
                return Err(end.halt());
            }
            let Some(answers) = end.answers(group, &log.0) else {
                // It is not clear which ones were left out. What was sent meanwhile is known the second time.
                let (first, second) = group.split_at(group.len() / 2);
                groups.extend([second, first]);
                continue;
            };
            for (item, answer) in group.iter().zip(answers) {
                if !tell(&item.id, answer) {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

/// How TQSL has ended.
#[derive(Debug, PartialEq)]
struct End {
    code: i32,
    /// Its last words, on one line.
    why: String,
    /// All it has said but the last line, without the time.
    lines: Vec<String>,
}

/// A contact that TQSL has left out, with its reason and the fields by which it names the contact.
#[derive(Debug, Default, PartialEq)]
struct LeftOut {
    why: String,
    fields: Vec<(String, String)>,
}

impl LeftOut {
    fn is(&self, contact: &Contact) -> bool {
        let field = |name: &str| self.fields.iter().find(|f| f.0 == name).map(|f| &*f.1);
        let same =
            |name: &str| field(name).is_some_and(|f| f.eq_ignore_ascii_case(contact.get(name)));
        // Seconds can be missing on one side.
        let minute = |text: &str| text.get(..4).map(String::from);
        let time = field("TIME_ON").and_then(minute);
        let has_band = field("BAND").is_some() && !contact.get("BAND").is_empty();
        same("CALL")
            && same("QSO_DATE")
            && time.is_some()
            && time == minute(contact.get("TIME_ON"))
            && (!has_band || same("BAND"))
    }
}

impl End {
    fn halt(&self) -> Halt {
        let why = format!("TQSL: {}", self.why);
        match self.code {
            // Another TQSL is open and keeps its list to itself.
            13 => Halt::later("TQSL is busy, it may be open in another window"),
            3 | 11 => Halt::later(why),
            _ => Halt::Stop(why),
        }
    }

    /// The contacts that it names. The sentence comes first, then lines such as `CALL: DL0ABC`. The sentences are in
    /// the language of the person, but the names of the fields are not.
    fn left_out(&self) -> Vec<LeftOut> {
        let mut all: Vec<LeftOut> = Vec::new();
        let (mut sentence, mut inside) = ("", false);
        for line in &self.lines {
            match named_field(line) {
                Some(field) => {
                    if !inside {
                        all.push(LeftOut {
                            why: sentence.into(),
                            fields: Vec::new(),
                        });
                    }
                    if let Some(last) = all.last_mut() {
                        last.fields.push(field);
                    }
                    inside = true;
                }
                None => {
                    sentence = line;
                    inside = false;
                }
            }
        }
        all
    }

    /// How many contacts it had signed before: `/tmp/a.adi: 414 QSO records were already uploaded`, also in other
    /// languages.
    fn known(&self, log: &Path) -> Option<usize> {
        let log = log.display().to_string();
        let count = |line: &String| {
            let rest = line.split_once(&log)?.1.strip_prefix(':')?;
            let number = rest.split_whitespace().next()?;
            number.parse().ok().filter(|_| !line.contains(".tq8"))
        };
        self.lines.iter().find_map(count)
    }

    /// How many contacts it has sent: `Attempting to upload 2 QSOs`. Only in English, so it is often missing.
    fn tried(&self) -> Option<usize> {
        let count = |line: &String| {
            let rest = line.split_once("Attempting to upload ")?.1;
            rest.split_whitespace().next()?.parse().ok()
        };
        self.lines.iter().find_map(count)
    }

    /// What became of each contact of a group. Nothing if that is not clear and the group has to be halved.
    ///
    /// The code alone only says that some were left out, not which ones, and nobody may believe that these are at LoTW.
    /// So all numbers have to fit together.
    fn answers(&self, group: &[&Item], log: &Path) -> Option<Vec<Answer>> {
        if let [_] = group {
            return Some(vec![self.answer(log)]);
        }
        let left_out = self.left_out();
        let mut answers: Vec<Option<Answer>> = vec![None; group.len()];
        for one in &left_out {
            let mut same = (0..group.len()).filter(|&i| one.is(&group[i].contact));
            let (Some(i), None) = (same.next(), same.next()) else {
                return None;
            };
            answers[i].get_or_insert_with(|| reason(&one.why));
        }
        let rest = answers.iter().filter(|a| a.is_none()).count();
        let (known, tried) = (self.known(log), self.tried());
        let before = known.unwrap_or(0);
        let other = match (self.code, tried) {
            (0, None) if left_out.is_empty() => Answer::Sent(String::new()),
            (8, None) if rest == before => Answer::Known,
            // It says nothing about any of them, so halving would not tell more either.
            (8, None) if left_out.is_empty() && known.is_none() && !self.names_a_date() => {
                self.answer(log)
            }
            (_, Some(sent)) if sent + before == rest => match before {
                0 => Answer::Sent(String::new()),
                // Which ones are new is not said, but all are there.
                _ => Answer::Known,
            },
            _ => return None,
        };
        Some(
            answers
                .into_iter()
                .map(|a| a.unwrap_or_else(|| other.clone()))
                .collect(),
        )
    }

    fn names_a_date(&self) -> bool {
        self.lines.iter().any(|l| is_about_date(l))
    }

    /// What became of the only contact in the file.
    fn answer(&self, log: &Path) -> Answer {
        if let Some(one) = self.left_out().first() {
            return reason(&one.why);
        }
        if self.code == 0 {
            return Answer::Sent(String::new());
        }
        if self.known(log).is_some_and(|n| n > 0) {
            return Answer::Known;
        }
        let telling = |l: &&String| is_known(l) || is_about_date(l);
        match self.lines.iter().find(telling).or(self.lines.last()) {
            Some(line) => reason(line),
            None => Answer::Refused("TQSL has left this contact out and does not say why".into()),
        }
    }
}

/// `CALL: DL0ABC` or `my_state: Texas`.
fn named_field(line: &str) -> Option<(String, String)> {
    const SHORT: [&str; 6] = ["CALL", "BAND", "MODE", "SUBMODE", "FREQ", "OPERATOR"];
    let (name, value) = line.split_once(':')?;
    let name = name.trim().to_uppercase();
    let is_name = name.contains('_') && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_');
    (is_name || SHORT.contains(&&*name)).then(|| (name, value.trim().into()))
}

/// How TQSL says in its languages that a contact was signed before.
const SIGNED_BEFORE: [&str; 18] = [
    "already uploaded",
    "previously signed",
    "duplicate",
    "bereits hochgeladene",
    "daha önce",
    "signat prèviament",
    "firmados anterio",
    "aiemmin allekirjoitettu",
    "précédemment signés",
    "पहले से हस्ताक्षरित",
    "precedentemente firmato",
    "以前に署名",
    "previamente assinado",
    "ранее подписанн",
    "tidigare signerat",
    "先前签名",
    "以前簽名",
    "wcześniej podpisan",
];
/// How it says that some were left out because of their date.
const OUT_OF_RANGE: [&str; 16] = [
    "date range",
    "ausgewählten zeitraums",
    "tarih aralığı",
    "interval de dates",
    "rango de fechas",
    "päivämääräalueen",
    "plage de date",
    "तिथि सीमा",
    "intervallo di date",
    "日付範囲外",
    "intervalo de datas",
    "временного интервала",
    "datumintervallet",
    "日期范围",
    "日期範圍",
    "zakresem daty",
];

fn is_about_date(line: &str) -> bool {
    has_one_of(line, &OUT_OF_RANGE)
}

fn is_known(line: &str) -> bool {
    has_one_of(line, &SIGNED_BEFORE)
}

fn has_one_of(line: &str, all: &[&str]) -> bool {
    let line = line.to_lowercase();
    all.iter().any(|words| line.contains(words))
}

/// A sentence of TQSL about a contact that it has left out, in plain words.
fn reason(sentence: &str) -> Answer {
    // `… on line 24` means a file that is gone.
    let words = sentence.split(" on line ").next().unwrap_or_default();
    let words = plain(words.trim().trim_start_matches("Error:"));
    let words = words.trim_end_matches('.');
    if is_about_date(words) {
        return Answer::Refused("Your LoTW certificate is not for the date of this contact".into());
    }
    if is_known(words) {
        return Answer::Known;
    }
    let lower = words.to_lowercase();
    if lower.contains("invalid amateur call") {
        let call = words.split_once('(').and_then(|w| w.1.split_once(')'));
        let call = call.map_or("this", |c| c.0);
        return Answer::Refused(format!(
            "TQSL does not take {call} as the callsign of an amateur"
        ));
    }
    // The Station Location 'US State' has value 'RI' while QSO has 'Rhode Island'
    if lower.contains("station location") && lower.contains("has value") {
        let parts: Vec<&str> = words.split('\'').collect();
        if let [_, what, _, there, _, here, ..] = parts[..] {
            let what = match what.to_lowercase() {
                w if w.contains("grid") => "locator".into(),
                w if w.contains("state") => "state".into(),
                w if w.contains("county") => "county".into(),
                w if w.contains("dxcc") => "country".into(),
                _ => what.replace("Zone", "zone"),
            };
            return Answer::Refused(match there {
                "" => format!(
                    "Your {what} is {here} in this contact and missing in the station location of TQSL"
                ),
                _ => format!(
                    "Your {what} is {here} in this contact and {there} in the station location of TQSL"
                ),
            });
        }
    }
    Answer::Refused(match words {
        "" => "TQSL has left this contact out and does not say why".into(),
        words => format!("TQSL has left this contact out: {words}"),
    })
}

/// Signs what is in `log`, and sends it if there is no file to write.
fn run(
    web: &Web,
    program: &Path,
    account: &Account,
    station: &str,
    log: &Path,
    signed: Option<&Path>,
) -> Result<End, Halt> {
    let mut words: Vec<OsString> = ["-d", "-a", "compliant", "-x", "-l", station]
        .map(Into::into)
        .into();
    match signed {
        Some(file) => words.extend(["-o".into(), file.into()]),
        None => words.push("-u".into()),
    }
    // Other people on this computer can see it while TQSL runs, but TQSL takes it in no other way.
    if !account.certificate.is_empty() {
        words.extend(["-p".into(), (&account.certificate).into()]);
    }
    let mut child = Command::new(program)
        .args(words)
        .arg(log)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Halt::Stop(format!("TQSL does not start: {e}")))?;
    let said = Arc::new(Mutex::new(Vec::new()));
    let (mut pipe, keeps) = (child.stderr.take(), said.clone());
    // Piece by piece, so that there is something to read even if it never finishes.
    let reader = std::thread::spawn(move || {
        let mut piece = [0; 4096];
        while let Some(pipe) = &mut pipe
            && let Ok(count @ 1..) = pipe.read(&mut piece)
        {
            let mut said = keeps.lock().unwrap_or_else(PoisonError::into_inner);
            said.extend_from_slice(&piece[..count]);
        }
    });
    let end = Instant::now() + LONGEST;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    if status.is_some() {
        let _ = reader.join();
    }
    let words = {
        let said = said.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&said).into_owned()
    };
    web.note_words(&words);
    match status {
        Some(status) => Ok(understand(&words, status.code())),
        None => Err(Halt::Stop(
            "TQSL does not finish. Open it and see what it asks for".into(),
        )),
    }
}

/// A line without the time in front of it, which is not always there.
fn without_time(line: &str) -> &str {
    let is_time = |t: &str| {
        let t = t.trim_end_matches(" AM").trim_end_matches(" PM");
        t.contains(':') && t.bytes().all(|b| b.is_ascii_digit() || b == b':')
    };
    match line.split_once(": ") {
        Some((time, rest)) if is_time(time) => rest.trim(),
        _ => line.trim(),
    }
}

/// The last line is `05:57:39 PM: Final Status: cancelled by user (1)`. It is in English everywhere.
fn understand(words: &str, code: Option<i32>) -> End {
    let is_last = |line: &str| line.contains("Final Status:");
    let all = words.lines().map(without_time).filter(|l| !l.is_empty());
    let (last, before): (Vec<&str>, Vec<&str>) = all.partition(|l| is_last(l));
    let more = before.last().map(|l| plain(l)).unwrap_or_default();
    let lines = before.into_iter().map(String::from).collect();
    let Some(last) = last.last() else {
        let silent = "it does not say what went wrong".to_string();
        return End {
            code: code.unwrap_or(4),
            why: if more.is_empty() { silent } else { more },
            lines,
        };
    };
    let text = last.split_once("Final Status:").map_or(*last, |s| s.1);
    let (text, number) = text.rsplit_once('(').unwrap_or((text, ""));
    let number = number.trim_end().trim_end_matches(')').parse().ok();
    End {
        code: number.or(code).unwrap_or(4),
        // The line before says more.
        why: plain(&format!("{text}. {more}")).replace(" .", "."),
        lines,
    }
}

pub fn confirmations(web: &Web, account: &Account, since: &str) -> Result<Confirmed, Halt> {
    // Without a date they would leave out what another program has fetched.
    let since = if since.is_empty() { FIRST } else { since };
    let more = [("qso_qsl", "yes"), ("qso_qslsince", since)];
    let (text, contacts) = report(web, account, &more)?;
    let next = head(&text, "APP_LoTW_LASTQSL").unwrap_or_else(|| since.into());
    Ok(Confirmed { contacts, next })
}

/// Before there was anything at LoTW.
const FIRST: &str = "1945-01-01";

/// Asks for a list of contacts, and gives back the file as well.
fn report(
    web: &Web,
    account: &Account,
    more: &[(&str, &str)],
) -> Result<(String, Vec<Contact>), Halt> {
    let mut fields = vec![
        ("login", account.user()),
        ("password", account.secret()),
        ("qso_query", "1"),
        ("qso_qsldetail", "yes"),
        ("qso_withown", "yes"),
        ("qso_owncall", account.call.trim()),
    ];
    fields.extend(more);
    let address = format!(
        "{}/lotwuser/lotwreport.adi?{}",
        web.places.lotw,
        query(&fields)
    );
    let reply = web.get(NAME, &address)?;
    if reply.status != 200 {
        return Err(reply.halt(NAME, ""));
    }
    let text = reply.text();
    let lower = text.to_ascii_lowercase();
    // Everything that goes wrong is a web page.
    if !lower.contains("<eoh>") {
        return Err(match lower.contains("password") {
            true => Halt::Stop(format!("{NAME} refuses the user name or the password")),
            false => Halt::later(format!("{NAME} gives no list at the moment")),
        });
    }
    // The head says how many there are. If some are missing, the next question must not begin after them.
    let count = head(&text, "APP_LoTW_NUMREC").and_then(|n| n.parse().ok());
    if count.is_some_and(|n: usize| lower.matches("<eor>").count() < n) {
        return Err(Halt::later(format!(
            "{NAME} has sent only a part of the list"
        )));
    }
    let contacts = read(&reply.body).map_err(|e| Halt::later(format!("{NAME}: {e}")))?;
    Ok((text, contacts))
}

/// The own contacts at LoTW, confirmed or not.
pub fn whole_log(web: &Web, account: &Account) -> Result<Vec<Contact>, Halt> {
    let more = [
        ("qso_qsl", "no"),
        ("qso_qsorxsince", FIRST),
        ("qso_mydetail", "yes"),
    ];
    let mut contacts = report(web, account, &more)?.1;
    contacts.iter_mut().for_each(as_own);
    Ok(contacts)
}

/// LoTW writes its confirmation into the fields that everywhere else mean a paper card.
fn as_own(contact: &mut Contact) {
    let date = contact.get("QSLRDATE").to_string();
    if contact.get("QSL_RCVD").eq_ignore_ascii_case("Y") {
        contact.set("LOTW_QSL_RCVD", "Y");
        contact.set("LOTW_QSLRDATE", &date);
    }
    contact.set("QSL_RCVD", "");
    contact.set("QSLRDATE", "");
    contact.set("LOTW_QSL_SENT", "Y");
    // `2026-12-24 21:47:03`, when LoTW got it.
    let received = contact.get("APP_LOTW_RXQSO").chars();
    let day: String = received.filter(char::is_ascii_digit).take(8).collect();
    contact.set("LOTW_QSLSDATE", &day);
    // Notes of LoTW for itself, except which awards count the contact.
    let is_own = |name: &str| name.starts_with("APP_LOTW_") && !name.contains("CREDIT");
    contact.fields.retain(|name, _| !is_own(name));
}

/// Signs contacts and writes them into `file`, without sending them.
///
/// A signed file is for one station location. If there are several, each gets a file of its own with the name of the
/// location added: `log.tq8` becomes `log Home.tq8` and `log On the hill.tq8`. These never replace a file that is there
/// already.
///
/// TQSL counts what it has signed as sent. If the person does not send the file, LoTW never gets these contacts, and
/// [`upload`] would find them [`Answer::Known`].
pub fn sign(web: &Web, account: &Account, items: &[Item], file: &Path) -> Result<String, Halt> {
    let program = program(account)?;
    let (mut fine, mut words) = (Vec::new(), String::new());
    let mut leave_out = |item: &Item, why: &str| {
        let c = &item.contact;
        words += &format!("{} {} {}: {why}\n", c.get("CALL"), c.date(), c.time());
    };
    for item in items {
        match crate::check(Service::Lotw, &item.contact) {
            Ok(()) => fine.push(item),
            Err(why) => leave_out(item, &why),
        }
    }
    let (places, without) = by_location(web, account, &fine);
    for (item, why) in &without {
        leave_out(item, why);
    }
    let (mut signed, mut problem) = (0, None);
    for (station, items) in &places {
        let path = match places.len() {
            1 => file.to_path_buf(),
            _ => beside(file, station),
        };
        let result = sign_one(web, &program, account, station, items, &path);
        if places.len() > 1 {
            words += &format!("{}\n", path.display());
        }
        match result {
            Ok(said) => {
                signed += 1;
                words += &format!("{said}\n");
            }
            Err(halt) => {
                let (Halt::Later(why, _) | Halt::Stop(why)) = &halt;
                words += &format!("{why}\n");
                problem.get_or_insert(halt);
            }
        }
    }
    match (signed, problem) {
        (0, Some(halt)) => Err(halt),
        // The first reason is enough here.
        (0, None) => Err(Halt::Stop(match words.lines().next() {
            Some(why) => format!("None of these contacts can be signed. {why}"),
            None => "There are no contacts to sign".into(),
        })),
        _ => Ok(words.trim_end().into()),
    }
}

/// The path with the name of a station location in it. It is a free one.
fn beside(file: &Path, station: &str) -> PathBuf {
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, end) = (part(file.file_stem()), part(file.extension()));
    let end = if end.is_empty() { "tq8".into() } else { end };
    let safe = |c: char| {
        if c.is_alphanumeric() || " -_".contains(c) {
            c
        } else {
            '-'
        }
    };
    let station: String = station.chars().map(safe).collect();
    let numbers = std::iter::once(String::new()).chain((2..).map(|n| format!(" {n}")));
    let mut paths = numbers.map(|n| file.with_file_name(format!("{stem} {station}{n}.{end}")));
    paths.find(|p| !p.exists()).unwrap_or_default()
}

fn sign_one(
    web: &Web,
    program: &Path,
    account: &Account,
    station: &str,
    items: &[&Item],
    file: &Path,
) -> Result<String, Halt> {
    let log = write_log(account, items)?;
    let end = run(web, program, account, station, &log.0, Some(file))?;
    match end.code {
        0 | 9 if file.is_file() => Ok(match end.lines.is_empty() {
            true => end.why,
            false => end.lines.join("\n"),
        }),
        0 | 9 => Err(Halt::Stop("TQSL has written no signed file".into())),
        8 if end.known(&log.0).is_some_and(|n| n >= items.len()) => Err(Halt::Stop(
            "All of these contacts were signed or sent before".into(),
        )),
        8 => Err(Halt::Stop(format!(
            "TQSL has signed none of these contacts: {}",
            end.why
        ))),
        _ => Err(end.halt()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_what_tqsl_says() {
        let words = "05:57:39 PM: Warning: Signing cancelled\n05:57:39 PM: Final Status: cancelled by user (1)\n";
        let end = understand(words, Some(0));
        assert_eq!(end.code, 1);
        assert_eq!(end.why, "cancelled by user. Warning: Signing cancelled");
        assert_eq!(understand("", None).code, 4);
        let crash = understand("Segmentation fault\n", Some(139));
        assert_eq!(
            (crash.code, crash.why.as_str()),
            (139, "Segmentation fault")
        );
        assert!(matches!(understand("", Some(13)).halt(), Halt::Later(..)));
        assert_eq!(without_time("17:21:32 PM: /Signing"), "/Signing");
        assert_eq!(without_time("06:05:56: C:\\a.adi: 1"), "C:\\a.adi: 1");
    }

    #[test]
    fn finds_the_numbers_in_any_language() {
        let log = Path::new("/tmp/a.adi");
        let end = |words| understand(words, Some(9));
        for (words, known, tried) in [
            (
                "6:05:56 PM: /tmp/a.adi: 414 QSO records were duplicates",
                Some(414),
                None,
            ),
            ("/tmp/a.adi: 7 Verbindungen waren schon da", Some(7), None),
            ("/tmp/a.adi: wrote 1 records to /tmp/a.tq8", None, None),
            ("/tmp/a.adi: 1 geschrieben nach /tmp/a.tq8", None, None),
            ("/tmp/b.adi: 414 QSO records were duplicates", None, None),
            ("17:21:32 PM: /Attempting to upload 2 QSOs", None, Some(2)),
            (
                "/tmp/a.adi: Log uploaded successfully with result \"File queued for processing\"!",
                None,
                None,
            ),
        ] {
            assert_eq!(
                (end(words).known(log), end(words).tried()),
                (known, tried),
                "{words}"
            );
        }
    }

    #[test]
    fn says_in_plain_words_why_a_contact_was_left_out() {
        for (sentence, plain) in [
            (
                "Error: QSO date is not within the date range specified on your Callsign Certificate on line 42",
                "Your LoTW certificate is not for the date of this contact",
            ),
            (
                "The Station Location 'US State' has value 'RI' while QSO has 'Rhode Island' on line 24",
                "Your state is Rhode Island in this contact and RI in the station location of TQSL",
            ),
            (
                "The Station Location 'Gridsquare' has value '' while QSO has 'KM38' on line 24",
                "Your locator is KM38 in this contact and missing in the station location of TQSL",
            ),
            (
                "Invalid amateur CALL (I1-21171) on line 2228",
                "TQSL does not take I1-21171 as the callsign of an amateur",
            ),
            (
                "Error: It is Monday. on line 3",
                "TQSL has left this contact out: It is Monday",
            ),
            ("", "TQSL has left this contact out and does not say why"),
        ] {
            assert_eq!(reason(sentence), Answer::Refused(plain.into()));
        }
        assert_eq!(reason("1 QSO record was already uploaded"), Answer::Known);
    }

    #[test]
    fn reads_the_station_locations() {
        let text = "<StationDataFile>\n<StationData name=\"Home\"><CALL>ta0abc</CALL><DXCC>390</DXCC></StationData>\
                    <StationData name=\"On the hill\"><CALL>DL0ABC</CALL><GRIDSQUARE>JO62qm</GRIDSQUARE></StationData></StationDataFile>";
        let all = read_locations(text);
        assert_eq!(all.len(), 2);
        assert_eq!((&*all[0].name, &*all[0].call), ("Home", "TA0ABC"));
        assert_eq!((&*all[0].dxcc, &*all[0].grid), ("390", ""));
        assert_eq!(all[1].grid, "JO62QM");
        assert!(read_locations("").is_empty() && read_locations("<a").is_empty());
    }
}
