// SPDX-License-Identifier: MPL-2.0

//! Logbook of the World of the ARRL.
//!
//! It takes only contacts that are signed with the certificate of the person. The free program TQSL of the ARRL does
//! that and sends them; here it is only started, as <https://lotw.arrl.org/lotw-help/cmdline/> describes. Fetching what
//! was confirmed is written from <https://lotw.arrl.org/lotw-help/developer-query-qsos-qsls/>.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use perfect_sdr_logbook::new_id;

use crate::mark::{file, record};
use crate::report::{head, read};
use crate::web::{plain, query};
use crate::{Account, Answer, Confirmed, Halt, Item, Tell, Web, in_groups};

const NAME: &str = "LoTW";
/// Contacts in one file.
const GROUP: usize = 5000;
/// Then it probably waits for somebody to press a button.
const LONGEST: Duration = Duration::from_secs(600);

/// A place that was set up in TQSL.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub name: String,
    pub call: String,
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
            let call = station.children().find(|n| n.has_tag_name("CALL"));
            Some(Location {
                name: station.attribute("name")?.to_string(),
                call: call
                    .and_then(|c| c.text())
                    .unwrap_or_default()
                    .trim()
                    .to_uppercase(),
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
    match account.station.trim() {
        "" => Err("Enter the name of your station location in TQSL".into()),
        _ => Ok(()),
    }
}

/// A file that is gone when it is not needed any more.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn upload(_: &Web, account: &Account, items: &[&Item], tell: Tell) -> Result<(), Halt> {
    let program = find_tqsl(&account.place).ok_or_else(|| Halt::Stop("TQSL is gone".into()))?;
    in_groups(items, GROUP, tell, &mut |group| {
        let lines: Vec<String> = group
            .iter()
            .map(|i| record(&i.contact, &account.call))
            .collect();
        let name = format!("perfect-sdr-{}.adi", new_id());
        let log = Passing(std::env::temp_dir().join(name));
        std::fs::write(&log.0, file(&lines))
            .map_err(|e| Halt::later(format!("The file for TQSL cannot be written: {e}")))?;
        let end = run(&program, account.station.trim(), &log.0)?;
        match end.code {
            0 => Ok(Some(Answer::Sent(String::new()))),
            // TQSL has a list of what it has signed. It leaves out as well what is older or newer than the certificate.
            8 | 9 if end.out_of_range && group.len() > 1 => Ok(None),
            8 | 9 if end.out_of_range => Ok(Some(Answer::Refused(
                "Your LoTW certificate is not for the date of this contact".into(),
            ))),
            8 | 9 => Ok(Some(Answer::Known)),
            3 | 11 => Err(Halt::later(format!("TQSL: {}", end.why))),
            _ => Err(Halt::Stop(format!("TQSL: {}", end.why))),
        }
    })
}

/// How TQSL has ended.
#[derive(Debug, PartialEq)]
struct End {
    code: i32,
    why: String,
    /// It has left something out because of its date.
    out_of_range: bool,
}

fn run(program: &Path, station: &str, log: &Path) -> Result<End, Halt> {
    let mut child = Command::new(program)
        .args(["-d", "-u", "-a", "compliant", "-x", "-l", station])
        .arg(log)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Halt::Stop(format!("TQSL does not start: {e}")))?;
    let mut pipe = child.stderr.take();
    let words = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = &mut pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let end = Instant::now() + LONGEST;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Halt::Stop(
                    "TQSL does not finish. Open it and see what it asks for".into(),
                ));
            }
        }
    };
    let words = words.join().unwrap_or_default();
    Ok(understand(&words, status.code()))
}

/// The last line is `05:57:39 PM: Final Status: cancelled by user (1)`.
fn understand(words: &str, code: Option<i32>) -> End {
    let is_last = |line: &&str| line.contains("Final Status:");
    let lines: Vec<&str> = words.lines().filter(|l| !l.trim().is_empty()).collect();
    let before: Vec<&str> = lines.iter().copied().filter(|l| !is_last(l)).collect();
    let out_of_range = before
        .iter()
        .any(|l| l.to_lowercase().contains("date range"));
    let more = before.last().map(|l| plain(l)).unwrap_or_default();
    let Some(last) = lines.iter().rfind(|l| is_last(l)) else {
        let silent = "it does not say what went wrong".to_string();
        return End {
            code: code.unwrap_or(4),
            why: if more.is_empty() { silent } else { more },
            out_of_range,
        };
    };
    let text = last.split_once("Final Status:").map_or(*last, |s| s.1);
    let (text, number) = text.rsplit_once('(').unwrap_or((text, ""));
    let number = number.trim_end().trim_end_matches(')').parse().ok();
    End {
        code: number.or(code).unwrap_or(4),
        // The line before says more.
        why: plain(&format!("{text}. {more}")).replace(" .", "."),
        out_of_range,
    }
}

pub fn confirmations(web: &Web, account: &Account, since: &str) -> Result<Confirmed, Halt> {
    let mut fields = vec![
        ("login", account.user()),
        ("password", account.secret()),
        ("qso_query", "1"),
        ("qso_qsl", "yes"),
        ("qso_qsldetail", "yes"),
        ("qso_withown", "yes"),
        ("qso_owncall", account.call.trim()),
    ];
    // Without a date they would leave out what another program has fetched.
    let since = if since.is_empty() {
        "1945-01-01"
    } else {
        since
    };
    fields.push(("qso_qslsince", since));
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
    let contacts = read(&reply.body).map_err(|e| Halt::later(format!("{NAME}: {e}")))?;
    let next = head(&text, "APP_LoTW_LASTQSL").unwrap_or_else(|| since.into());
    Ok(Confirmed { contacts, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_what_tqsl_says() {
        let words = "05:57:39 PM: Warning: Signing cancelled\n05:57:39 PM: Final Status: cancelled by user (1)\n";
        let end = understand(words, Some(0));
        assert_eq!((end.code, end.out_of_range), (1, false));
        assert!(end.why.starts_with("cancelled by user. "), "{}", end.why);
        assert_eq!(understand("", None).code, 4);
        let crash = understand("Segmentation fault\n", Some(139));
        assert_eq!(
            (crash.code, crash.why.as_str()),
            (139, "Segmentation fault")
        );
        // The usual words for 8 name the date as well and do not count.
        let none = "x: Final Status: No QSOs processed, duplicates or out of date range (8)";
        assert!(!understand(none, None).out_of_range);
        assert!(understand(&format!("1 QSO outside the date range\n{none}"), None).out_of_range);
    }

    #[test]
    fn reads_the_station_locations() {
        let text = "<StationDataFile>\n<StationData name=\"Home\"><CALL>ta0abc</CALL><DXCC>390</DXCC></StationData>\
                    <StationData name=\"On the hill\"><CALL>DL0ABC</CALL></StationData></StationDataFile>";
        let all = read_locations(text);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].name.as_str(), all[0].call.as_str()),
            ("Home", "TA0ABC")
        );
        assert!(read_locations("").is_empty() && read_locations("<a").is_empty());
    }
}
