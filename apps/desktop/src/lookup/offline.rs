// SPDX-License-Identifier: MPL-2.0

//! Callbooks in files on this device: loaded once, then asked without internet.
//!
//! The lists are made by the governments of Canada and the USA, who publish them for everybody. They are loaded when the
//! person asks for it, and never come with the app. See `callbook.rs` in crates/entity for what is in them.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use perfect_sdr_entity::{base_call, read_canada, read_table, read_usa};

use super::ask::{Source, told};
use crate::orbit_data::agent;
use crate::station::Station;

const CANADA: &str = "https://apc-cap.ic.gc.ca/datafiles/amateur_delim.zip";
const USA: &str = "https://data.fcc.gov/download/pub/uls/complete/l_amat.zip";
/// The list of the USA has 200 MB.
const PATIENT: Duration = Duration::from_secs(60 * 60);
const LARGEST: u64 = 1 << 30;

pub(super) fn folder() -> Option<PathBuf> {
    Some(crate::config::folder()?.join("callbooks"))
}

pub fn path(source: Source) -> Option<PathBuf> {
    let name = match source {
        Source::Canada => "canada.tsv",
        Source::Usa => "usa.tsv",
        Source::Own => "own.tsv",
        _ => return None,
    };
    Some(folder()?.join(name))
}

/// Whether the file is there.
pub fn is_there(source: Source) -> bool {
    path(source).is_some_and(|p| p.is_file())
}

/// The line of a callsign, or of the same one without its additions.
pub fn find(path: Option<&Path>, call: &str) -> Result<Option<String>, String> {
    let file = File::open(path.ok_or("there is no home folder")?)
        .map_err(|_| "its file has to be loaded first")?;
    let call = call.trim().to_uppercase();
    let mut file = BufReader::new(file);
    let mut look = |call: &str| find_line(&mut file, call).map_err(|e| e.to_string());
    match look(&call)? {
        None if base_call(&call) != call => look(base_call(&call)),
        found => Ok(found),
    }
}

/// Halves the file until the line is found. The lines are in the order of their first word.
fn find_line(file: &mut (impl BufRead + Seek), call: &str) -> std::io::Result<Option<String>> {
    let (mut low, mut high) = (0, file.seek(SeekFrom::End(0))?);
    let mut line = Vec::new();
    while low < high {
        let middle = low + (high - low) / 2;
        file.seek(SeekFrom::Start(middle))?;
        let mut start = middle;
        if middle > 0 {
            // It is somewhere in a line, so go to the next one. One step back finds a line that begins right here.
            file.seek(SeekFrom::Start(middle - 1))?;
            line.clear();
            start = middle - 1 + file.read_until(b'\n', &mut line)? as u64;
        }
        line.clear();
        let length = file.read_until(b'\n', &mut line)? as u64;
        if start >= high || length == 0 {
            high = middle;
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\r', '\n']);
        match text.split('\t').next().unwrap_or_default().cmp(call) {
            std::cmp::Ordering::Equal => return Ok(Some(text.into())),
            std::cmp::Ordering::Less => low = start + length,
            std::cmp::Ordering::Greater => high = middle,
        }
    }
    Ok(None)
}

/// A file inside a ZIP: its name, where it begins, how long it is and how it is packed.
struct Packed {
    name: String,
    header: u64,
    length: u64,
    way: u16,
}

/// The list at the end of a ZIP. See <https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT>.
fn packed_files(file: &mut File) -> std::io::Result<Vec<Packed>> {
    let wrong = || std::io::Error::other("the file is damaged");
    let whole = file.seek(SeekFrom::End(0))?;
    let tail = whole.min(66_000);
    file.seek(SeekFrom::Start(whole - tail))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    let at = end.windows(4).rposition(|w| w == b"PK\x05\x06");
    let at = at.filter(|a| a + 22 <= end.len()).ok_or_else(wrong)?;
    let long = |b: &[u8], at: usize| {
        let part = b.get(at..at + 4).unwrap_or(&[0; 4]);
        u64::from(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    };
    let short = |b: &[u8], at: usize| {
        let part = b.get(at..at + 2).unwrap_or(&[0; 2]);
        u16::from_le_bytes([part[0], part[1]])
    };
    let (size, start) = (long(&end, at + 12), long(&end, at + 16));
    if start + size > whole {
        return Err(wrong());
    }
    file.seek(SeekFrom::Start(start))?;
    let mut list = vec![0; size as usize];
    file.read_exact(&mut list)?;
    let (mut files, mut at) = (Vec::new(), 0);
    while list[at.min(list.len())..].starts_with(b"PK\x01\x02") && at + 46 <= list.len() {
        let one = &list[at..];
        let name = usize::from(short(one, 28));
        files.push(Packed {
            name: String::from_utf8_lossy(one.get(46..46 + name).unwrap_or_default()).into(),
            header: long(one, 42),
            length: long(one, 20),
            way: short(one, 10),
        });
        at += 46 + name + usize::from(short(one, 30)) + usize::from(short(one, 32));
    }
    Ok(files)
}

/// Reads one of the files in a ZIP.
fn open_packed(path: &Path, name: &str) -> Result<Box<dyn BufRead>, String> {
    let text = |e: std::io::Error| e.to_string();
    let mut file = File::open(path).map_err(text)?;
    let files = packed_files(&mut file).map_err(text)?;
    let found = files.iter().find(|f| f.name.eq_ignore_ascii_case(name));
    let found = found.ok_or(format!("{name} is not in it"))?;
    let mut head = [0; 30];
    file.seek(SeekFrom::Start(found.header)).map_err(text)?;
    file.read_exact(&mut head).map_err(text)?;
    let short = |at: usize| i64::from(u16::from_le_bytes([head[at], head[at + 1]]));
    file.seek(SeekFrom::Current(short(26) + short(28)))
        .map_err(text)?;
    let data = file.take(found.length);
    match found.way {
        0 => Ok(Box::new(BufReader::new(data))),
        8 => Ok(Box::new(BufReader::new(flate2::read::DeflateDecoder::new(
            BufReader::new(data),
        )))),
        _ => Err("the file is packed in an unknown way".into()),
    }
}

/// Writes the lines so that there is always a whole file.
fn save(path: &Path, lines: &[String]) -> Result<(), String> {
    let new = path.with_extension("new");
    let write = || {
        std::fs::create_dir_all(path.parent().unwrap_or(path))?;
        let mut file = std::io::BufWriter::new(File::create(&new)?);
        for line in lines {
            writeln!(file, "{line}")?;
        }
        file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&new, path)
    };
    write().map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// How a download goes on.
#[derive(Default)]
struct Progress {
    done: AtomicU64,
    all: AtomicU64,
    stop: AtomicBool,
}

/// A list on its way.
pub struct Loading {
    pub source: Source,
    progress: Arc<Progress>,
    result: Receiver<Result<usize, String>>,
}

fn download(url: &str, to: &Path, progress: &Progress) -> Result<(), String> {
    let answer = agent().get(url).config();
    let answer = answer
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(PATIENT))
        .build()
        .call();
    let mut answer = answer.map_err(told)?;
    if answer.status().as_u16() != 200 {
        return Err(format!(
            "it answered with error {}",
            answer.status().as_u16()
        ));
    }
    let length = answer.body().content_length().unwrap_or(0);
    progress.all.store(length, Ordering::Relaxed);
    let text = |e: std::io::Error| e.to_string();
    let mut from = answer.body_mut().with_config().limit(LARGEST).reader();
    let mut file = File::create(to).map_err(text)?;
    let mut part = vec![0; 1 << 16];
    loop {
        let n = from.read(&mut part).map_err(text)?;
        if n == 0 {
            return file.sync_all().map_err(text);
        }
        if progress.stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        file.write_all(&part[..n]).map_err(text)?;
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
}

fn load(
    source: Source,
    url: &str,
    folder: &Path,
    to: &Path,
    progress: &Progress,
) -> Result<usize, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let packed = folder.join(format!("{}.zip", source as u8));
    let read = || {
        download(url, &packed, progress)?;
        match source {
            Source::Canada => read_canada(open_packed(&packed, "amateur_delim.txt")?),
            _ => read_usa(
                open_packed(&packed, "HD.dat")?,
                open_packed(&packed, "AM.dat")?,
                open_packed(&packed, "EN.dat")?,
            ),
        }
    };
    let lines = read();
    let _ = std::fs::remove_file(&packed);
    let lines = lines?;
    save(to, &lines)?;
    Ok(lines.len())
}

impl Station {
    /// Loads the list of a country, or stops that.
    pub fn load_callbook(&mut self, source: Source) -> Result<(), String> {
        if let Some(loading) = &self.lookup.loading {
            if loading.source != source {
                return Err("Another list is being loaded".into());
            }
            loading.progress.stop.store(true, Ordering::Relaxed);
            return Ok(());
        }
        let url = match (source, &self.lookup.server) {
            (Source::Canada, Some(server)) => format!("{server}/canada.zip"),
            (Source::Usa, Some(server)) => format!("{server}/usa.zip"),
            (Source::Canada, None) => CANADA.into(),
            (Source::Usa, None) => USA.into(),
            _ => {
                return Err(format!(
                    "{} is not loaded from the internet",
                    source.label()
                ));
            }
        };
        let folder = folder().ok_or("there is no home folder")?;
        let to = path(source).ok_or("there is no home folder")?;
        self.lookup.run(source, move |progress| {
            load(source, &url, &folder, &to, progress)
        });
        Ok(())
    }

    /// Takes a file of the person as a callbook.
    pub fn use_callbook_file(&mut self, file: &Path) -> Result<(), String> {
        if self.lookup.loading.is_some() {
            return Err("Another list is being loaded".into());
        }
        let to = path(Source::Own).ok_or("there is no home folder")?;
        let file = file.to_path_buf();
        self.lookup.run(Source::Own, move |_| {
            let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let lines = read_table(&bytes)?;
            save(&to, &lines)?;
            Ok(lines.len())
        });
        Ok(())
    }

    pub fn is_loading_callbook(&self, source: Source) -> bool {
        self.lookup
            .loading
            .as_ref()
            .is_some_and(|l| l.source == source)
    }

    pub fn has_callbook_file(&self, source: Source) -> bool {
        is_there(source)
    }

    /// Removes the file of a callbook from this device.
    pub fn forget_callbook(&mut self, source: Source) {
        if let Some(path) = path(source) {
            let _ = std::fs::remove_file(path);
        }
        self.lookup.forget(source);
    }

    pub(super) fn follow_callbook_files(&mut self) -> bool {
        let Some(loading) = &self.lookup.loading else {
            return false;
        };
        let result = match loading.result.try_recv() {
            // The number of loaded megabytes goes on.
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
            Ok(result) => result,
        };
        let source = loading.source;
        self.lookup.loading = None;
        self.lookup.forget(source);
        match result {
            Ok(count) => {
                if !self.sources().contains(&source) {
                    self.switch_source(source);
                }
                self.say(format!("{}: {count} callsigns", source.label()));
            }
            Err(e) if e == "stopped" => self.say("Stopped"),
            Err(e) => self.complain(
                "callbook",
                format!("{} was not loaded: {e}", source.label()),
            ),
        }
        true
    }

    /// How it stands with the file of a callbook.
    pub fn callbook_file_words(&self, source: Source) -> String {
        if let Some(l) = self.lookup.loading.as_ref().filter(|l| l.source == source) {
            let mb = |n: &AtomicU64| n.load(Ordering::Relaxed) as f64 / 1e6;
            return match (mb(&l.progress.done), mb(&l.progress.all)) {
                (0.0, _) => "Loading".into(),
                // What was loaded is still sorted.
                (done, all) if done >= all => "Reading the file".into(),
                (done, all) => format!("{done:.0} of {all:.0} MB"),
            };
        }
        let changed = path(source).and_then(|p| p.metadata().ok()?.modified().ok());
        let since = changed.and_then(|c| c.duration_since(std::time::UNIX_EPOCH).ok());
        match since {
            Some(since) => format!("Loaded {}", crate::station::date_at(since.as_secs_f64())),
            None => "Not loaded".into(),
        }
    }
}

impl super::Callbook {
    fn run(
        &mut self,
        source: Source,
        work: impl FnOnce(&Progress) -> Result<usize, String> + Send + 'static,
    ) {
        let progress = Arc::new(Progress::default());
        let (sender, result) = channel();
        let told = progress.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work(&told));
        });
        self.loading = Some(Loading {
            source,
            progress,
            result,
        });
    }
}

/// A ZIP without packing, for tests.
#[cfg(test)]
pub fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let (mut all, mut list) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let start = all.len() as u32;
        let (n, size) = (name.len() as u16, (text.len() as u32).to_le_bytes());
        all.extend(b"PK\x03\x04");
        all.extend([0; 14]);
        all.extend(size);
        all.extend(size);
        all.extend(n.to_le_bytes());
        all.extend([0; 2]);
        all.extend(name.bytes().chain(text.bytes()));
        list.extend(b"PK\x01\x02");
        list.extend([0; 16]);
        list.extend(size);
        list.extend(size);
        list.extend(n.to_le_bytes());
        list.extend([0; 12]);
        list.extend(start.to_le_bytes());
        list.extend(name.bytes());
    }
    let start = all.len() as u32;
    all.extend(&list);
    all.extend(b"PK\x05\x06");
    all.extend([0; 8]);
    all.extend((list.len() as u32).to_le_bytes());
    all.extend(start.to_le_bytes());
    all.extend([0; 2]);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_line() {
        for count in [0, 1, 2, 3, 50] {
            let calls: Vec<String> = (0..count).map(|n| format!("Q{n:03}ABC")).collect();
            let text: String = calls
                .iter()
                .enumerate()
                .map(|(n, c)| format!("{c}\t{}\n", "x".repeat(n * 7 % 11)))
                .collect();
            let mut file = std::io::Cursor::new(text);
            for call in &calls {
                let found = find_line(&mut file, call).unwrap().unwrap();
                assert!(found.starts_with(call.as_str()), "{call} of {count}");
            }
            for call in ["A", "Q000", "Q001ABD", "Z"] {
                assert_eq!(find_line(&mut file, call).unwrap(), None, "{call}");
            }
        }
    }

    #[test]
    fn opens_a_zip() {
        let folder = crate::test::folder("offline");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.zip");
        std::fs::write(&path, zip_of(&[("a.txt", "one\ntwo"), ("b.txt", "three")])).unwrap();
        let read = |name: &str| {
            let mut text = String::new();
            open_packed(&path, name).map(|mut f| {
                f.read_to_string(&mut text).unwrap();
                text
            })
        };
        assert_eq!(read("b.txt").unwrap(), "three");
        assert_eq!(read("A.TXT").unwrap(), "one\ntwo");
        assert!(read("c.txt").is_err());
        std::fs::write(&path, "<html>nothing</html>").unwrap();
        assert!(read("a.txt").is_err());
    }
}
