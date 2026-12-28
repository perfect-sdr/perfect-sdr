// SPDX-License-Identifier: MPL-2.0

//! What can be done with recordings: find and sort them, say what they are, rename, copy, move and delete them, and play
//! a part of one again and again. `playback.rs` plays them, `tapes_view.rs` has the buttons.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{Pixels, Point};
use perfect_sdr_engine::{Facts, Outline, SHORTEST_LOOP, read_facts, write_facts};
use serde_json::{Value, json};

use crate::commands::Arguments;
use crate::files;
use crate::playback::{Found, named, stem};
use crate::recorder::Recorder;
use crate::records::{Ask, FileWish};
use crate::screen::mhz;
use crate::station::*;

pub const FIND: &str = "Find a recording";
pub const NEW_FOLDER: &str = "Name of the new folder";
pub const TITLE: &str = "Title of the recording";
pub const NOTE: &str = "Note of the recording";
pub const CALL: &str = "Callsign in the recording";
pub const RADIO: &str = "Radio in the recording";
pub const NAME: &str = "Name of the file";
/// What is typed for the moment and is not kept.
pub const TYPED: [&str; 7] = [FIND, NEW_FOLDER, TITLE, NOTE, CALL, RADIO, NAME];
/// The fields about the open recording.
pub const ABOUT: [&str; 5] = [TITLE, NOTE, CALL, RADIO, NAME];

pub const SORT: &str = "Sort recordings";
pub const SORTS: [&str; 7] = [
    NEWEST,
    "Oldest first",
    "By title",
    "By file name",
    "Longest first",
    "Largest first",
    "By frequency",
];
pub const NEWEST: &str = "Newest first";
pub const OPTIONS: [(&str, &str); 1] = [(SORT, NEWEST)];

pub const SPEEDS: [(&str, f64); 6] = [
    ("0.5\u{d7}", 0.5),
    ("0.75\u{d7}", 0.75),
    ("1\u{d7}", 1.0),
    ("1.25\u{d7}", 1.25),
    ("1.5\u{d7}", 1.5),
    ("2\u{d7}", 2.0),
];
/// Lines of the list that are drawn at first, and so many more each time.
pub const LINES: usize = 200;
/// Columns of the picture of the sound.
pub const COLUMNS: usize = 400;
/// A pull shorter than this is a click.
const PULL: f32 = 6.0;

pub const HELP: &[(&str, &str)] = &[
    (
        FIND,
        "Shows only recordings with all of these words in the title, the note, the callsign, the radio, the mode, the frequency, \
         the day or the name of the file.",
    ),
    (SORT, "The order of the list of recordings."),
    (
        "Select recordings",
        "Then touch the recordings that belong together, to copy, move or delete all of them at once.",
    ),
    (
        NEW_FOLDER,
        "Makes a folder inside the folder of the recordings. New recordings still go into the main folder; move them when you \
         tidy up.",
    ),
    (
        "Part of the recording",
        "Plays a part again and again. Pull over the picture of the sound to choose it, or press From here and To here while \
         it plays. A click in the picture goes to that moment.",
    ),
    (
        "Playing speed",
        "Slower to understand fast speech, faster to look through a long recording. The pitch stays the same. Only for sound.",
    ),
    (
        "About the recording",
        "This is written into the file itself, so it goes along when you copy it, and other programs show it too. The callsign \
         stands where music has the artist, and the radio where it has the album.",
    ),
];

/// Where files go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// New recordings are saved there.
    Record,
    Copy,
    Move,
}

/// The files that are copied or moved in a thread of their own.
struct Work {
    way: Way,
    results: Receiver<Result<(PathBuf, PathBuf), String>>,
    done: usize,
    problem: Option<String>,
}

/// What belongs to the list of recordings and to the open one.
pub struct Tapes {
    pub recorder: Recorder,
    /// The folder that is shown inside that of the recordings, or nothing for that itself.
    pub folder: String,
    pub folders: Vec<String>,
    /// Touching a recording marks it.
    pub marking: bool,
    pub marked: BTreeSet<PathBuf>,
    /// The folders to copy or to move to are offered.
    pub going: Option<Way>,
    /// The orders are offered.
    pub sorting: bool,
    pub lines: usize,
    /// Everything about the open recording is shown.
    pub details: bool,
    /// Where the part begins whose end is not chosen yet, in seconds.
    pub from: Option<f64>,
    /// The part under the mouse, in seconds.
    pub pulled: Option<(f64, f64)>,
    outline: Option<Outline>,
    /// What the open recording says about itself.
    facts: Facts,
    work: Option<Work>,
}

impl Default for Tapes {
    fn default() -> Self {
        Self {
            recorder: Recorder::default(),
            folder: String::new(),
            folders: Vec::new(),
            marking: false,
            marked: BTreeSet::new(),
            going: None,
            sorting: false,
            lines: LINES,
            details: false,
            from: None,
            pulled: None,
            outline: None,
            facts: Facts::default(),
            work: None,
        }
    }
}

impl Tapes {
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    pub fn columns(&self) -> Vec<f32> {
        self.outline
            .as_ref()
            .map(Outline::columns)
            .unwrap_or_default()
    }
}

/// What the file does not say itself is taken from its name, as far as that says it.
fn with_name(mut facts: Facts, path: &Path) -> Facts {
    if let Some(named) = named(&stem(path)) {
        facts.frequency = facts.frequency.or(Some(named.hz));
        facts.start = facts.start.or(named.start);
        if facts.mode.is_empty() {
            facts.mode = named.mode.unwrap_or_default();
        }
    }
    facts
}

fn seconds(time: SystemTime) -> f64 {
    let since = time.duration_since(UNIX_EPOCH);
    since.map_or(0.0, |d| d.as_secs_f64())
}

impl Found {
    /// With what its name says.
    pub fn about(&self) -> Facts {
        with_name(self.facts.clone(), &self.path)
    }

    /// When it began, in seconds since 1970, or when the file was written.
    pub fn begun(&self) -> f64 {
        seconds(self.about().start.unwrap_or(self.changed))
    }

    /// As `145.8000 MHz NFM`, if it is known.
    pub fn place(&self) -> Option<String> {
        let about = self.about();
        let hz = about.frequency.or(self.center)?;
        let text = format!("{} MHz {}", mhz(hz), about.mode);
        Some(text.trim_end().to_string())
    }

    /// The name a person gave it, in the file or to the file.
    pub fn own_name(&self) -> Option<String> {
        let name = stem(&self.path);
        match &self.facts.title {
            title if !title.is_empty() => Some(title.clone()),
            _ if named(&name).is_none() && name != perfect_sdr_engine::SAMPLE_NAME => Some(name),
            _ => None,
        }
    }

    fn searched(&self) -> String {
        let about = self.about();
        let begun = self.begun();
        let parts = [
            stem(&self.path),
            about.title,
            about.note,
            about.call,
            about.radio,
            about.receiver,
            self.place().unwrap_or_default(),
            date_at(begun),
            clock_at(begun),
        ];
        parts.join("\n").to_lowercase()
    }
}

/// The recordings with all of these words in this order.
fn arranged<'a>(all: &'a [Found], words: &str, order: &str) -> Vec<&'a Found> {
    let words = words.to_lowercase();
    let words: Vec<&str> = words.split_whitespace().collect();
    let fits = |f: &&Found| {
        words.is_empty() || {
            let text = f.searched();
            words.iter().all(|w| text.contains(w))
        }
    };
    let mut shown: Vec<&Found> = all.iter().filter(fits).collect();
    let length = |f: &Found| f.seconds.unwrap_or(-1.0);
    match order {
        "Oldest first" => shown.sort_by_cached_key(|f| (f.begun() * 1e3) as i64),
        "By title" => shown.sort_by_cached_key(|f| {
            let name = f.own_name().map(|n| n.to_lowercase());
            (name.is_none(), name)
        }),
        "By file name" => shown.sort_by_cached_key(|f| stem(&f.path).to_lowercase()),
        "Longest first" => shown.sort_by(|a, b| length(b).total_cmp(&length(a))),
        "Largest first" => shown.sort_by_key(|f| std::cmp::Reverse(f.size)),
        "By frequency" => shown.sort_by_cached_key(|f| {
            let hz = f.about().frequency.or(f.center);
            (hz.is_none(), hz.unwrap_or_default() as i64)
        }),
        _ => shown.sort_by_cached_key(|f| std::cmp::Reverse((f.begun() * 1e3) as i64)),
    }
    shown
}

/// A name for a file or a folder that every system takes, or why not.
fn good_name(name: &str) -> Result<String, String> {
    let clean = files::clean(name.trim());
    let clean = clean.trim_end_matches(['.', ' ']).to_string();
    match clean.is_empty() || clean.starts_with('.') {
        true => Err("Type a name that does not begin with a dot".into()),
        false => Ok(clean),
    }
}

/// Copies or moves a file into another folder. One of the same name stays, and the new one gets a number.
fn bring(way: Way, path: &Path, folder: &Path) -> Result<PathBuf, String> {
    let name = stem(path);
    let because = |e: std::io::Error| format!("{name}: {e}");
    if way == Way::Move && path.parent() == Some(folder) {
        return Err(format!("{name} is in this folder already"));
    }
    std::fs::create_dir_all(folder).map_err(because)?;
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let target = files::free(folder, &name, &ending);
    if way == Way::Move && std::fs::rename(path, &target).is_ok() {
        return Ok(target);
    }
    // The folder can be on another disk. Nobody should see half of a file there.
    let changed = std::fs::metadata(path).and_then(|m| m.modified());
    let half = target.with_extension(format!("{ending}.part"));
    let copied = std::fs::copy(path, &half).and_then(|_| {
        if let Ok(changed) = changed {
            let file = std::fs::File::options().write(true).open(&half)?;
            file.set_modified(changed)?;
        }
        std::fs::rename(&half, &target)
    });
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&half);
        return Err(because(e));
    }
    if way == Way::Move {
        std::fs::remove_file(path).map_err(because)?;
    }
    Ok(target)
}

impl Station {
    pub fn folder_shown(&self) -> PathBuf {
        self.recordings_folder().join(&self.tapes.folder)
    }

    pub fn show_folder(&mut self, folder: String) {
        self.tapes.folder = folder;
        self.tapes.marked.clear();
        self.tapes.lines = LINES;
        self.list_recordings();
    }

    /// Lists the folders of one's own.
    pub fn look_for_folders(&mut self) {
        let entries = std::fs::read_dir(self.recordings_folder());
        let mut folders: Vec<String> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.'))
            .collect();
        folders.sort_by_key(|f| f.to_lowercase());
        self.tapes.folders = folders;
        let shown = &self.tapes.folder;
        if !shown.is_empty() && !self.tapes.folders.contains(shown) {
            self.tapes.folder.clear();
        }
    }

    /// What is not in the list any more is not marked either.
    pub fn forget_missing(&mut self) {
        let unwanted: Vec<PathBuf> = {
            let all = self.player.found.iter().map(|f| f.path.clone());
            all.filter(|p| self.is_unwanted(p)).collect()
        };
        self.player.found.retain(|f| !unwanted.contains(&f.path));
        let found = &self.player.found;
        self.tapes
            .marked
            .retain(|m| found.iter().any(|f| f.path == *m));
    }

    /// The recordings that fit what is looked for, in the chosen order.
    pub fn tapes_shown(&self) -> Vec<&Found> {
        arranged(&self.player.found, self.text(FIND), self.option(SORT))
    }

    pub fn make_folder(&mut self, name: &str) -> Result<String, String> {
        let name = good_name(name)?;
        let path = self.recordings_folder().join(&name);
        if path.symlink_metadata().is_ok() {
            return Err(format!("There is a {name} already"));
        }
        std::fs::create_dir_all(&path).map_err(|e| format!("{name}: {e}"))?;
        self.look_for_folders();
        Ok(name)
    }

    /// Deletes the folder that is shown, if nothing is in it.
    pub fn delete_empty_folder(&mut self) -> Result<String, String> {
        if self.tapes.folder.is_empty() {
            return Err("The main folder stays".into());
        }
        std::fs::remove_dir(self.folder_shown())
            .map_err(|_| "The folder is not empty".to_string())?;
        self.show_folder(String::new());
        Ok("The folder is deleted".into())
    }

    /// What is written at the moment must stay as it is.
    pub fn may_change(&self, path: &Path) -> Result<(), String> {
        let busy = self.files_being_written();
        // Before the radio has told the first name.
        let fresh = |f: &Found| f.changed.elapsed().is_ok_and(|e| e.as_secs() < 10);
        let unknown = busy.is_empty() && self.recording.iter().any(Option::is_some);
        let grows = unknown && self.player.found.iter().any(|f| f.path == path && fresh(f));
        match grows || busy.iter().any(|b| b == path) {
            true => Err("This is being recorded now. Stop it first".into()),
            false => Ok(()),
        }
    }

    // The open recording

    /// A recording was opened.
    pub fn look_at_tape(&mut self, path: &Path) {
        self.tapes.outline = Some(Outline::of(path, COLUMNS));
        self.tapes.from = None;
        self.tapes.pulled = None;
        self.read_tape(path);
    }

    fn read_tape(&mut self, path: &Path) {
        let facts = with_name(read_facts(path).unwrap_or_default(), path);
        let texts = [
            (TITLE, facts.title.clone()),
            (NOTE, facts.note.clone()),
            (CALL, facts.call.clone()),
            (RADIO, facts.radio.clone()),
            (NAME, stem(path)),
        ];
        self.texts.extend(texts);
        self.tapes.facts = facts;
    }

    /// The recording was closed.
    pub fn leave_tape(&mut self) {
        let tapes = &mut self.tapes;
        (tapes.outline, tapes.from, tapes.pulled) = (None, None, None);
        tapes.facts = Facts::default();
        self.texts.extend(ABOUT.map(|name| (name, String::new())));
    }

    /// Writes what was typed about the open recording into it.
    pub fn save_tape(&mut self) -> Result<String, String> {
        let path = self.player.path.clone().ok_or("No recording is open")?;
        let facts = Facts {
            title: self.text(TITLE).trim().into(),
            note: self.text(NOTE).trim().into(),
            call: self.text(CALL).trim().into(),
            radio: self.text(RADIO).trim().into(),
            ..self.tapes.facts.clone()
        };
        let name = self.text(NAME).to_string();
        self.describe_tape(&path, &facts)?;
        self.rename_tape(&path, &name)?;
        Ok("Saved in the recording".into())
    }

    fn describe_tape(&mut self, path: &Path, facts: &Facts) -> Result<(), String> {
        self.may_change(path)?;
        let old = read_facts(path).map_err(|e| format!("{}: {e}", stem(path)))?;
        if old != *facts {
            write_facts(path, facts).map_err(|e| format!("{}: {e}", stem(path)))?;
        }
        // The file is as old as before, so nobody would notice.
        self.player.found.retain(|f| f.path != path);
        self.list_recordings();
        if self.player.path.as_deref() == Some(path) {
            self.read_tape(path);
        }
        Ok(())
    }

    /// Gives the file another name in the same folder. Its ending stays. Returns where it is now.
    pub fn rename_tape(&mut self, path: &Path, name: &str) -> Result<PathBuf, String> {
        let name = name.trim();
        if name == stem(path) {
            return Ok(path.into());
        }
        self.may_change(path)?;
        let ending = path.extension().unwrap_or_default().to_string_lossy();
        let bare = name.strip_suffix(&format!(".{ending}")).unwrap_or(name);
        let name = good_name(bare)?;
        if name == stem(path) {
            return Ok(path.into());
        }
        let target = path.with_file_name(format!("{name}.{ending}"));
        // On some systems this is the same file when only the size of a letter changes.
        let same = name.to_lowercase() == stem(path).to_lowercase();
        if !same && target.symlink_metadata().is_ok() {
            return Err(format!("There is a {name} already"));
        }
        // The name was perhaps the only place with the frequency and the time.
        if let Ok(old) = read_facts(path) {
            let all = with_name(old.clone(), path);
            if all != old {
                write_facts(path, &all).map_err(|e| format!("{}: {e}", stem(path)))?;
            }
        }
        std::fs::rename(path, &target).map_err(|e| format!("{name}: {e}"))?;
        self.tape_went(path, &target);
        self.list_recordings();
        Ok(target)
    }

    /// The file is somewhere else now. What is played goes on.
    fn tape_went(&mut self, from: &Path, to: &Path) {
        if self.tapes.marked.remove(from) {
            self.tapes.marked.insert(to.into());
        }
        if self.player.path.as_deref() == Some(from) {
            self.player.path = Some(to.into());
            if !self.player.address.is_empty() {
                self.player.address = perfect_sdr_engine::file_address(to);
            }
            self.texts.insert(NAME, stem(to));
        }
    }

    // A part again and again

    pub fn start_again(&mut self) {
        let Some(tape) = self.tape() else {
            return self.say("No recording is open");
        };
        tape.go_to(tape.looped().map_or(0.0, |l| l.0));
        tape.set_paused(false);
    }

    /// The part begins at what is heard now.
    pub fn loop_from_here(&mut self) {
        let Some(tape) = self.tape() else {
            return self.say("No recording is open");
        };
        let now = tape.position();
        match tape.looped() {
            Some((_, end)) if end > now + SHORTEST_LOOP => tape.set_loop(Some((now, end))),
            _ => {
                tape.set_loop(None);
                self.tapes.from = Some(now);
            }
        }
    }

    /// The part ends at what is heard now, and is played again.
    pub fn loop_to_here(&mut self) {
        let Some(tape) = self.tape() else {
            return self.say("No recording is open");
        };
        let now = tape.position();
        let begin = tape.looped().map(|l| l.0).or(self.tapes.from);
        let begin = begin.unwrap_or(0.0);
        if now < begin + SHORTEST_LOOP {
            return self.say("The end of the part has to come after its start");
        }
        self.tapes.from = None;
        tape.set_loop(Some((begin, now)));
    }

    pub fn no_loop(&mut self) {
        self.tapes.from = None;
        if let Some(tape) = self.tape() {
            tape.set_loop(None);
        }
    }

    /// The moment of the open recording at this place of its picture.
    fn moment_at(&self, x: Pixels) -> Option<f64> {
        let place = self.places.borrow().get(&Place::Tape).copied()?;
        let width = f32::from(place.size.width);
        let part = f32::from(x - place.origin.x) / width.max(1.0);
        Some(self.tape()?.length() * f64::from(part.clamp(0.0, 1.0)))
    }

    /// The mouse or a finger is pulled over the picture.
    pub fn pull_tape(&mut self, from: Pixels, position: Point<Pixels>) {
        let far = f32::from(position.x - from).abs() >= PULL;
        if (far || self.tapes.pulled.is_some())
            && let Some((a, b)) = self.moment_at(from).zip(self.moment_at(position.x))
        {
            self.tapes.pulled = Some((a.min(b), a.max(b)));
        }
    }

    /// It was let go.
    pub fn drop_tape(&mut self, from: Pixels) {
        let Some(tape) = self.tape() else { return };
        match self.tapes.pulled.take() {
            Some(part) => {
                self.tapes.from = None;
                tape.set_loop(Some(part));
                tape.go_to(part.0);
            }
            None => {
                if let Some(moment) = self.moment_at(from) {
                    tape.go_to(moment);
                }
            }
        }
    }

    pub fn play_at_speed(&mut self, speed: f64) -> Result<(), String> {
        let tape = self.player.sound.as_ref();
        let tape = tape.ok_or("Only a recording of sound can be played faster or slower")?;
        tape.set_speed(speed);
        Ok(())
    }

    // Several at once

    /// A recording in the list was touched.
    pub fn touch_tape(&mut self, path: &Path) {
        if self.tapes.marking {
            if !self.tapes.marked.remove(path) {
                self.tapes.marked.insert(path.into());
            }
        } else if self.player.path.as_deref() == Some(path) {
            self.close_recording();
        } else {
            self.try_recording(path);
        }
    }

    pub fn toggle_marking(&mut self) {
        self.tapes.marking = !self.tapes.marking;
        self.tapes.marked.clear();
        self.tapes.going = None;
    }

    /// Marks everything that is shown, or nothing if it is marked already.
    pub fn mark_all(&mut self) {
        let shown: BTreeSet<PathBuf> = self.tapes_shown().iter().map(|f| f.path.clone()).collect();
        self.tapes.marked = match self.tapes.marked == shown {
            true => BTreeSet::new(),
            false => shown,
        };
    }

    pub fn ask_delete_marked(&mut self) {
        let marked: Vec<PathBuf> = self.tapes.marked.iter().cloned().collect();
        match marked.is_empty() {
            true => self.say("Select recordings first"),
            false => self.ask(Ask::DeleteRecordings(marked)),
        }
    }

    pub fn delete_recordings(&mut self, paths: &[PathBuf]) -> Result<String, String> {
        for path in paths {
            self.delete_recording(path)?;
        }
        self.end_marking();
        match paths.len() {
            1 => Ok("The recording is deleted".into()),
            n => Ok(format!("{n} recordings are deleted")),
        }
    }

    fn end_marking(&mut self) {
        self.tapes.marking = false;
        self.tapes.marked.clear();
        self.tapes.going = None;
    }

    /// Copies or moves what is marked into this folder.
    pub fn bring_marked(&mut self, way: Way, folder: PathBuf) {
        let marked: Vec<PathBuf> = self.tapes.marked.iter().cloned().collect();
        let result = match marked.is_empty() {
            true => Err("Select recordings first".into()),
            false => self.bring_tapes(way, marked, folder),
        };
        match result {
            Ok(()) => self.end_marking(),
            Err(e) => self.say(e),
        }
    }

    pub fn bring_tapes(
        &mut self,
        way: Way,
        paths: Vec<PathBuf>,
        folder: PathBuf,
    ) -> Result<(), String> {
        if self.tapes.work.is_some() {
            return Err("Other recordings are still copied. Try again when that is done".into());
        }
        for path in &paths {
            self.may_change(path)?;
        }
        let (sender, results) = channel();
        std::thread::Builder::new()
            .name("sdr-files".into())
            .spawn(move || {
                for path in paths {
                    let went = bring(way, &path, &folder).map(|to| (path, to));
                    // Nobody waits any more when the app is closed.
                    if sender.send(went).is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        self.tapes.work = Some(Work {
            way,
            results,
            done: 0,
            problem: None,
        });
        Ok(())
    }

    /// Runs with every refresh.
    pub fn follow_tapes(&mut self) {
        let Some(mut work) = self.tapes.work.take() else {
            return;
        };
        loop {
            match work.results.try_recv() {
                Ok(Ok((from, to))) => {
                    work.done += 1;
                    if work.way == Way::Move {
                        self.tape_went(&from, &to);
                    }
                }
                Ok(Err(problem)) => work.problem = Some(problem),
                Err(TryRecvError::Empty) => {
                    self.tapes.work = Some(work);
                    return;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
        self.list_recordings();
        let result = match (work.problem, work.way, work.done) {
            (Some(problem), Way::Move, _) => Err(format!("Not everything is moved: {problem}")),
            (Some(problem), ..) => Err(format!("Not everything is copied: {problem}")),
            (None, Way::Move, 1) => Ok("The recording is moved".into()),
            (None, Way::Move, n) => Ok(format!("{n} recordings are moved")),
            (None, _, 1) => Ok("The recording is copied".into()),
            (None, _, n) => Ok(format!("{n} recordings are copied")),
        };
        self.tell(result);
    }

    /// The person chose a folder in a window of the desktop.
    pub fn use_tape_folder(&mut self, way: Way, folder: &Path) {
        if way != Way::Record {
            return self.bring_marked(way, folder.into());
        }
        let music = files::desktop(files::Folder::Music).unwrap_or_default();
        let inside = folder.strip_prefix(&music).ok();
        let inside = inside.filter(|p| !p.as_os_str().is_empty());
        let text = inside.unwrap_or(folder).to_string_lossy().into_owned();
        self.texts.insert("Folder", text);
        self.unsaved = true;
        self.show_folder(String::new());
    }

    pub fn choose_tape_folder(&mut self, way: Way) {
        self.file_wish = Some(FileWish::TapeFolder(way));
    }

    /// Enter was pressed in one of [`TYPED`].
    pub fn tape_typed(&mut self, field: &str) {
        match field {
            FIND => {}
            NEW_FOLDER => self.make_typed_folder(),
            _ => self.save_typed_tape(),
        }
    }

    pub fn make_typed_folder(&mut self) {
        let name = self.text(NEW_FOLDER).to_string();
        match self.make_folder(&name) {
            Ok(name) => {
                self.texts.insert(NEW_FOLDER, String::new());
                self.tell(Ok(format!(
                    "The folder {} is made",
                    crate::words::raw(name)
                )));
            }
            Err(e) => self.say(e),
        }
    }

    pub fn save_typed_tape(&mut self) {
        let result = self.save_tape();
        self.tell(result);
    }

    pub fn tape_functions(&self) -> Vec<(&'static str, &'static str, fn(&mut Self))> {
        vec![
            (FIND, FIND, |s| {
                s.show_recordings();
                s.edit(FIND);
            }),
            ("Select recordings", "Select recordings", |s| {
                s.show_recordings();
                if !s.tapes.marking {
                    s.toggle_marking();
                }
            }),
            (
                "Start the recording again",
                "Part of the recording",
                Self::start_again,
            ),
            (
                "Repeat a part from here",
                "Part of the recording",
                Self::loop_from_here,
            ),
            (
                "Repeat a part to here",
                "Part of the recording",
                Self::loop_to_here,
            ),
            (
                "Repeat no part of the recording",
                "Part of the recording",
                Self::no_loop,
            ),
            ("Describe the recording", "About the recording", |s| {
                s.show_recordings();
                match s.player.path.is_some() {
                    true => {
                        s.tapes.details = true;
                        s.edit(TITLE);
                    }
                    false => s.say("Open a recording first"),
                }
            }),
            ("Choose the folder for recordings", "Folder", |s| {
                match cfg!(target_os = "ios") {
                    true => s.open_settings("Recording"),
                    false => s.choose_tape_folder(Way::Record),
                }
            }),
        ]
    }

    // For other programs

    /// The path of a recording in the folder that is shown, in one of the others, or anywhere.
    fn tape_named(&self, name: &str) -> PathBuf {
        // The list also has what was fetched from other stations.
        let listed = |f: &&Found| f.path.file_name().is_some_and(|n| n == name);
        if let Some(found) = self.player.found.iter().find(listed) {
            return found.path.clone();
        }
        let shown = self.folder_shown().join(name);
        match shown.is_file() {
            true => shown,
            false => self.recordings_folder().join(name),
        }
    }

    /// The same for what is changed, which has to be a recording of this app.
    fn own_tape(&self, name: &str) -> Result<PathBuf, String> {
        let path = self.tape_named(name);
        let up = path.components().any(|c| c.as_os_str() == "..");
        let inside = path.starts_with(self.recordings_folder()) && !up;
        let known = path
            .extension()
            .is_some_and(|e| crate::playback::is_recording(&e.to_string_lossy()));
        match inside && known && path.is_file() {
            true => Ok(path),
            false => Err(format!("There is no recording {name} in the folder")),
        }
    }

    pub fn recordings_command(&mut self, given: &Arguments) -> Result<Value, String> {
        let text = |name: &str| match given.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(format!("{name} must be text")),
        };
        let number = |name: &str| match given.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or(format!("{name} must be a number")),
        };
        let action = text("action")?;
        let action = action.as_deref().unwrap_or("list");
        let file = text("file")?;
        let files = match given.get("files") {
            None | Some(Value::Null) => file.iter().cloned().collect(),
            Some(value) => serde_json::from_value::<Vec<String>>(value.clone())
                .map_err(|_| "files must be a list of names")?,
        };
        let several: Result<Vec<PathBuf>, String> = match files.is_empty() {
            true => Err("file or files is missing".into()),
            false => files.iter().map(|f| self.own_tape(f)).collect(),
        };
        let one = || several.clone().map(|mut all| all.swap_remove(0));
        if let Some(folder) = text("folder")?
            && action == "list"
        {
            self.look_for_folders();
            if !folder.is_empty() && !self.tapes.folders.contains(&folder) {
                return Err(format!("There is no folder {folder}"));
            }
            self.show_folder(folder);
        }
        let mut answer = Value::Null;
        match action {
            "rename" => {
                let name = text("name")?.ok_or("name is missing")?;
                let path = one()?;
                self.rename_tape(&path, &name)?;
            }
            "describe" => {
                let path = one()?;
                let old = read_facts(&path).map_err(|e| e.to_string())?;
                let mut facts = with_name(old, &path);
                for (name, place) in [
                    ("title", &mut facts.title),
                    ("note", &mut facts.note),
                    ("callsign", &mut facts.call),
                    ("radio", &mut facts.radio),
                ] {
                    if let Some(new) = text(name)? {
                        *place = new.trim().into();
                    }
                }
                self.describe_tape(&path, &facts)?;
            }
            "copy" | "move" => {
                let way = match action {
                    "copy" => Way::Copy,
                    _ => Way::Move,
                };
                let paths = several.clone()?;
                let folder = text("folder")?.ok_or("folder is missing, \"\" is the main one")?;
                let folder = match folder.is_empty() {
                    true => self.recordings_folder(),
                    false => self.recordings_folder().join(good_name(&folder)?),
                };
                self.bring_tapes(way, paths, folder)?;
                answer = "It is done in a moment; list them again".into();
            }
            "delete" => {
                let paths = several.clone()?;
                answer = self.delete_recordings(&paths)?.into();
            }
            "make_folder" => {
                let name = text("name")?.ok_or("name is missing")?;
                self.make_folder(&name)?;
            }
            "pause_recording" | "go_on_recording" => {
                if self.recording.iter().all(Option::is_none) {
                    return Err("Nothing is recorded now".into());
                }
                self.pause_recording(action == "pause_recording");
            }
            "restart_recording" => self.restart_recording()?,
            "reset_recording" => answer = self.reset_recording()?.into(),
            _ => self.play_command(action, file.as_deref(), number("seconds")?)?,
        }
        let part = (number("loop_from")?, number("loop_to")?);
        if part != (None, None) {
            let tape = self.tape().ok_or("No recording is open")?;
            let end = part.1.unwrap_or(tape.length());
            let begin = part.0.unwrap_or(0.0);
            if begin < 0.0 || end < begin + SHORTEST_LOOP {
                return Err(format!(
                    "loop_to must be at least {SHORTEST_LOOP} seconds after loop_from"
                ));
            }
            self.tapes.from = None;
            tape.set_loop(Some((begin, end)));
        }
        if let Some(speed) = number("speed")? {
            if !(0.5..=2.0).contains(&speed) {
                return Err("speed must be a number from 0.5 to 2".into());
            }
            self.play_at_speed(speed)?;
        }
        self.list_recordings();
        let words = text("find")?.unwrap_or_default();
        Ok(self.tapes_json(&words, answer))
    }

    /// What is about playing.
    fn play_command(
        &mut self,
        action: &str,
        file: Option<&str>,
        seconds: Option<f64>,
    ) -> Result<(), String> {
        if let Some(file) = file {
            // A name from the list, or a path.
            self.open_recording(&self.tape_named(file))?;
            if let Some(tape) = self.tape().filter(|_| action == "pause") {
                tape.set_paused(true);
            }
        }
        if let Some(seconds) = seconds {
            // The engine of a band that was just opened begins in a moment.
            let tape = self.tape().ok_or("Nothing is played yet; try again")?;
            tape.go_to(seconds);
        }
        match action {
            "list" => {}
            "play" | "pause" if file.is_some() => {}
            "play" | "pause" => self
                .tape()
                .ok_or("No recording is open")?
                .set_paused(action == "pause"),
            "again" => {
                self.tape().ok_or("No recording is open")?;
                self.start_again();
            }
            "no_loop" => self.no_loop(),
            "close" => self.close_recording(),
            "sample" => self.play_sample(),
            _ => {
                return Err("action must be list, play, pause, again, no_loop, close, sample, rename, describe, copy, \
                            move, delete, make_folder, pause_recording, go_on_recording, restart_recording or \
                            reset_recording"
                    .into());
            }
        }
        Ok(())
    }

    fn tapes_json(&self, words: &str, answer: Value) -> Value {
        let some = |text: String| (!text.is_empty()).then_some(text);
        let shown = arranged(&self.player.found, words, self.option(SORT));
        let count = shown.len();
        let files: Vec<Value> = shown
            .into_iter()
            .take(LINES)
            .map(|f| {
                let about = f.about();
                json!({
                    "file": f.path.file_name().unwrap_or_default().to_string_lossy(),
                    "seconds": f.seconds.map(f64::round),
                    "center_hz": f.center,
                    "bytes": f.size,
                    "title": some(about.title),
                    "note": some(about.note),
                    "callsign": some(about.call),
                    "radio": some(about.radio),
                    "receiver": some(about.receiver),
                    "frequency_hz": about.frequency,
                    "mode": some(about.mode),
                    "start": about.start.map(perfect_sdr_engine::iso),
                    "unread": f.unread.then_some(true),
                })
            })
            .collect();
        json!({
            "answer": answer,
            "playing": self.playback_state(),
            "recording": self.recorder_state(),
            "folder": self.recordings_folder(),
            "shown_folder": self.tapes.folder,
            "folders": self.tapes.folders,
            "count": count,
            "files": files,
        })
    }
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    (name == SORT).then(|| SORTS.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, title: &str, seconds: f64) -> Found {
        Found {
            path: name.into(),
            changed: UNIX_EPOCH,
            size: seconds as u64,
            center: None,
            seconds: Some(seconds),
            facts: Facts {
                title: title.into(),
                note: "Weak signal".into(),
                ..Default::default()
            },
            unread: false,
        }
    }

    #[test]
    fn finds_and_sorts() {
        let all = [
            found("20261224_040506Z_145800000Hz_NFM.wav", "Station", 3.0),
            found("20261225_040506Z_7100000Hz_LSB.mp3", "", 9.0),
            found("my net.flac", "", 5.0),
        ];
        let names = |words: &str, order: &str| -> Vec<usize> {
            let shown = arranged(&all, words, order);
            let place = |f: &Found| all.iter().position(|a| a.path == f.path).unwrap();
            shown.into_iter().map(place).collect()
        };
        assert_eq!(names("", NEWEST), [1, 0, 2]);
        assert_eq!(names("", "Oldest first"), [2, 0, 1]);
        assert_eq!(names("", "Longest first"), [1, 2, 0]);
        assert_eq!(names("", "Largest first"), [1, 2, 0]);
        assert_eq!(names("", "By frequency"), [1, 0, 2]);
        assert_eq!(names("", "By title"), [2, 0, 1]);
        assert_eq!(names("", "By file name"), [0, 1, 2]);
        assert_eq!(names("145.8 nfm", NEWEST), [0]);
        assert_eq!(names("WEAK 2026-12-25", NEWEST), [1]);
        assert_eq!(names("nothing", NEWEST), [] as [usize; 0]);
        // Every order that is offered is one of its own.
        for order in SORTS {
            assert_eq!(names("", order).len(), 3, "{order}");
        }
    }

    #[test]
    fn takes_names_that_every_system_can_have() {
        assert_eq!(good_name(" Net: 80 m. ").unwrap(), "Net- 80 m");
        assert_eq!(good_name("a/b").unwrap(), "a-b");
        for bad in ["", "  ", ".", "..", ".hidden"] {
            assert!(good_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn copies_and_moves_without_writing_over_anything() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-bring-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("a.wav"), folder.join("Nets"));
        std::fs::write(&from, "one").unwrap();
        let before = std::fs::metadata(&from).unwrap().modified().unwrap();
        let copy = bring(Way::Copy, &from, &to).unwrap();
        assert_eq!(copy, to.join("a.wav"));
        let after = std::fs::metadata(&copy).unwrap().modified().unwrap();
        assert_eq!(before, after);
        let second = bring(Way::Move, &from, &to).unwrap();
        assert_eq!(second, to.join("a 2.wav"));
        assert!(!from.exists());
        assert!(bring(Way::Move, &second, &to).is_err());
        assert!(bring(Way::Copy, &from, &to).is_err());
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
