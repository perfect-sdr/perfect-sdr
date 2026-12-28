// SPDX-License-Identifier: MPL-2.0

//! New and corrected radio files from the website of the project, without a new version of the app.
//!
//! The list `index.txt` has the line `perfect-sdr radios NUMBER`, then a line for each file with its SHA-256, two blanks
//! and its name, and below that the signature that `ssh-keygen -Y sign -n perfect-sdr-update` makes of these lines. It is
//! signed with the same key as the downloads of the app, see `update/signature.rs`; without a key in the app nothing is
//! taken. The number grows with every list, so an old one never comes back. The files belong to one version of the app:
//! a newer one brings its own.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver as Waits, TryRecvError, channel};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Definition, definitions_in, workshop};

use super::super::*;
use crate::VERSION;
use crate::config;
use crate::orbit_data::agent;
use perfect_sdr_release::Signers;

const PLACE: &str = "https://perfect-sdr.github.io/radios/";
/// The switch for looking without being asked.
pub const BY_ITSELF: &str = "Look for radio files";
/// The number of the list that was taken last.
pub const TAKEN: &str = "Radio files from the web";

const HEAD: &str = "perfect-sdr radios ";
/// No list and no file is nearly as long, in bytes.
const LONGEST: u64 = 256 << 10;
const MOST: usize = 1000;
const SOON: Duration = Duration::from_secs(20);
const LATER: Duration = Duration::from_secs(24 * 3600);

#[derive(Default)]
pub struct Web {
    job: Option<Waits<Result<News, String>>>,
    looked: Option<Instant>,
    started: Option<Instant>,
    said: Option<String>,
    /// A server and a key of a test.
    #[cfg(test)]
    pub test: Option<(String, fn() -> Signers)>,
}

/// What a look has brought.
#[derive(Debug, PartialEq)]
struct News {
    number: u64,
    names: Vec<String>,
}

/// Where the files of this version of the app are.
fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("radios-from-web").join(VERSION))
}

/// The radios of these files.
pub fn models() -> Vec<Arc<Definition>> {
    let folder = folder().filter(|f| f.is_dir());
    folder.map(|f| definitions_in(&f).0).unwrap_or_default()
}

fn load(address: &str) -> Result<Vec<u8>, String> {
    let mut answer = agent()
        .get(address)
        .call()
        .map_err(|e| format!("The website does not answer: {e}"))?;
    let mut bytes = Vec::new();
    let mut body = answer.body_mut().as_reader().take(LONGEST + 1);
    body.read_to_end(&mut bytes)
        .map_err(|e| format!("The website does not answer: {e}"))?;
    match bytes.len() as u64 > LONGEST {
        true => Err("A file of the website is too long".into()),
        false => Ok(bytes),
    }
}

/// The number of a list, and checksum and name of each file.
fn read(list: &str) -> Result<(u64, Vec<(String, String)>), String> {
    let wrong = || "The list of the website makes no sense".to_string();
    let mut lines = list.lines();
    let number = lines.next().and_then(|l| l.strip_prefix(HEAD));
    let number = number
        .and_then(|n| n.trim().parse().ok())
        .ok_or_else(wrong)?;
    let one = |line: &str| {
        let (sum, name) = line.split_once("  ")?;
        let id = name.strip_suffix(".toml")?;
        let is_sum = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
        // A name must never lead out of the folder.
        (is_sum && workshop::is_name(id)).then(|| (sum.to_lowercase(), id.to_string()))
    };
    let files: Option<Vec<_>> = lines.filter(|l| !l.is_empty()).map(one).collect();
    let files = files.filter(|f| f.len() <= MOST).ok_or_else(wrong)?;
    Ok((number, files))
}

fn sum_of(bytes: &[u8]) -> String {
    let sum = ring::digest::digest(&ring::digest::SHA256, bytes);
    sum.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Brings what is new. All files come before the first is written, so there is never half of a list.
fn look(place: &str, signers: &Signers, taken: u64, into: &Path) -> Result<News, String> {
    if signers.is_empty() {
        return Err(
            "This version of the app has no key to check radio files with, so it takes none".into(),
        );
    }
    let list = load(&format!("{place}index.txt"))?;
    let list = String::from_utf8(list).map_err(|_| "The list of the website makes no sense")?;
    let list = signers
        .text(&list)
        .ok_or("The list of the website is not signed by the project")?;
    let (number, files) = read(list)?;
    if number < taken {
        return Err("The list of the website is older than the one that was taken last".into());
    }
    let mut new = Vec::new();
    for (sum, id) in files {
        let path = into.join(format!("{id}.toml"));
        let there = std::fs::read(&path).ok().map(|b| sum_of(&b));
        let inside = workshop::text_of(&id).map(|t| sum_of(t.as_bytes()));
        if there.as_ref() == Some(&sum) || there.is_none() && inside.as_ref() == Some(&sum) {
            continue;
        }
        let bytes = load(&format!("{place}{id}.toml"))?;
        if sum_of(&bytes) != sum {
            return Err(format!("The file {id}.toml is damaged"));
        }
        let text =
            String::from_utf8(bytes).map_err(|_| format!("The file {id}.toml is damaged"))?;
        new.push((id, path, text));
    }
    for (_, path, text) in &new {
        config::write_private(path, text)
            .map_err(|e| format!("The radio files cannot be saved: {e}"))?;
    }
    // Those of older versions of the app.
    let all = into.parent().and_then(|p| std::fs::read_dir(p).ok());
    for old in all.into_iter().flatten().flatten().map(|e| e.path()) {
        if old != into {
            let _ = std::fs::remove_dir_all(old);
        }
    }
    Ok(News {
        number,
        names: new.into_iter().map(|n| n.0).collect(),
    })
}

impl Station {
    /// Asks the website for new and corrected radio files.
    pub fn look_for_radio_files(&mut self) -> Result<(), String> {
        if self.tools.web.job.is_some() {
            return Ok(());
        }
        let into = folder().ok_or("There is no folder for the files")?;
        // The number belongs to the version of the app too.
        let taken = self.text(TAKEN).split_once(' ');
        let taken = taken
            .filter(|t| t.1 == VERSION)
            .and_then(|t| t.0.parse().ok());
        let taken = taken.unwrap_or(0);
        #[cfg(test)]
        let test = self.tools.web.test.clone();
        #[cfg(not(test))]
        let test: Option<(String, fn() -> Signers)> = None;
        let (place, signers) = test.unwrap_or((PLACE.into(), Signers::known));
        let (send, waits) = channel();
        std::thread::spawn(move || _ = send.send(look(&place, &signers(), taken, &into)));
        self.tools.web.looked = Some(Instant::now());
        self.tools.web.job = Some(waits);
        Ok(())
    }

    pub(super) fn follow_web(&mut self) {
        let web = &mut self.tools.web;
        let started = *web.started.get_or_insert_with(Instant::now);
        let is_time = match web.looked {
            None => started.elapsed() > SOON,
            Some(looked) => looked.elapsed() > LATER,
        };
        if self.is_on(BY_ITSELF) && is_time {
            let done = self.look_for_radio_files();
            self.or_say(done);
        }
        let Some(waits) = &self.tools.web.job else {
            return;
        };
        let news = match waits.try_recv() {
            Ok(news) => news,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The search has broken off".into()),
        };
        self.tools.web.job = None;
        self.tools.web.said = Some(match news {
            Err(e) => e,
            Ok(News { number, names }) => {
                self.texts.insert(TAKEN, format!("{number} {VERSION}"));
                self.unsaved = true;
                setup::forget_models();
                match names.len() {
                    0 => "All radio files are up to date".into(),
                    1 => format!("1 new radio file: {}", names[0]),
                    n => format!("{n} new radio files: {}", names.join(", ")),
                }
            }
        });
    }

    pub fn web_words(&self) -> String {
        let web = &self.tools.web;
        match &web.said {
            _ if web.job.is_some() => "Asks the website".into(),
            Some(said) => said.clone(),
            None => "Not looked yet".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perfect_sdr_release::trial::Signer;

    const RADIO: &str =
        "base = \"icom-modern\"\nmaker = \"Icom\"\nname = \"IC-0000\"\naddress = 0x01\n";

    fn leaked(text: String) -> &'static str {
        text.leak()
    }

    fn list(number: u32, text: &str, name: &str) -> &'static str {
        let list = format!("{HEAD}{number}\n{}  {name}\n", sum_of(text.as_bytes()));
        leaked(Signer::new().sign(&list, b"perfect-sdr-update"))
    }

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("radios-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root.join("1.0.0")
    }

    #[test]
    fn takes_only_what_is_signed() {
        let into = folder("signed");
        let old = into.with_file_name("0.9.0");
        std::fs::create_dir_all(&old).unwrap();
        let signers = Signer::new().signers();
        let ok = "200 OK";
        let good = list(5, RADIO, "icom-ic-0000.toml");
        let (place, server) = crate::test::web(vec![(ok, good), (ok, RADIO)]);
        let news = look(&format!("{place}/"), &signers, 4, &into).unwrap();
        assert_eq!((news.number, news.names), (5, vec!["icom-ic-0000".into()]));
        let asked = server.join().unwrap();
        assert!(asked[1].starts_with("GET /icom-ic-0000.toml"), "{asked:?}");
        let (found, bad) = definitions_in(&into);
        assert_eq!((found.len(), bad.len()), (1, 0));
        assert!(!old.exists());
        // It is not loaded again.
        let (place, server) = crate::test::web(vec![(ok, good)]);
        let news = look(&format!("{place}/"), &signers, 5, &into).unwrap();
        assert!(news.names.is_empty());
        server.join().unwrap();

        std::fs::remove_dir_all(&into).unwrap();
        let changed = leaked(good.replace("icom-ic-0000", "icom-ic-0001"));
        let outside = list(6, RADIO, "../icom.toml");
        for (answers, word) in [
            (vec![(ok, changed)], "signed"),
            (vec![(ok, leaked(format!("{HEAD}6\n")))], "signed"),
            (vec![(ok, outside)], "sense"),
            (vec![(ok, list(4, RADIO, "a.toml"))], "older"),
            (vec![(ok, good), (ok, "name = \"X\"")], "damaged"),
            (vec![("404 Not Found", "")], "website"),
        ] {
            let (place, server) = crate::test::web(answers);
            let error = look(&format!("{place}/"), &signers, 5, &into).unwrap_err();
            assert!(error.contains(word), "{word}: {error}");
            assert!(!into.exists());
            server.join().unwrap();
        }
        let none = look("http://127.0.0.1:1/", &Signers::none(), 0, &into);
        assert!(none.unwrap_err().contains("no key"));
    }

    #[test]
    fn a_list_has_to_make_sense() {
        assert_eq!(read(&format!("{HEAD}3\n")), Ok((3, Vec::new())));
        for bad in [
            "",
            "perfect-sdr v1.0.0\n",
            "perfect-sdr radios x\n",
            "perfect-sdr radios 3\nabc  a.toml",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
