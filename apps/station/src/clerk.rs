// SPDX-License-Identifier: MPL-2.0

//! Keeps the plans, has the radios record when it is time, and looks after the files.
//!
//! It works without anybody being connected. Apps ask it over a line of their own, see `office.rs` in `crates/remote`.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_engine::{Format, center_for};
use perfect_sdr_remote::{Answer, Link, Message, Mouth, PIECE, Piece, Plan, Rights, When};
use perfect_sdr_tailnet::Tailnet;
use serde_json::{Value, json};

use crate::config::Config;
use crate::disk::{self, Disk};
use crate::room::{Room, Take, Taken};
use crate::setup::Setup;
use crate::sky::Sky;
use crate::update::Updates;
use crate::users::Users;
use crate::web::Server;
use crate::{journal, lock, power};

/// The clock of a computer without a battery begins somewhere in the past. This program is younger than this.
const SOME_TIME_AGO: f64 = 1_798_000_000.0;
/// So much always stays free on the disk, or the computer itself gets into trouble.
const RESERVE: u64 = 300 << 20;
/// Once it was full, so much has to be free again, so that it does not begin and end all the time.
const AGAIN: u64 = 200 << 20;
const LOOK_AT_SPACE: Duration = Duration::from_secs(5);
/// How far ahead conflicts are searched, in seconds.
const AHEAD: f64 = 8.0 * 86_400.0;
/// So many recordings that are over are remembered.
const HISTORY: usize = 100;
/// Files in one answer, which has to fit into a message.
const FILES: usize = 300;
const GONE: &str = "This recording is not there any more";
/// Lines of the journal that the owner sees.
const LINES: usize = 40;
/// An update needs less time than this, in seconds.
const SOON: f64 = 300.0;
const LONGEST_WELCOME: usize = 300;
const NOT_THE_OWNER: &str = "Only the owner of the station may do this";
/// Apps that ask at the same time.
const MOST_ASKING: usize = 16;

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs_f64()
}

/// What to do when there is no more space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum WhenFull {
    #[default]
    Stop,
    /// The oldest files go, but not those that somebody has marked.
    DeleteOldest,
}

/// What is kept in a file.
#[derive(Clone, Debug, Default, PartialEq)]
struct Book {
    plans: Vec<Plan>,
    last_id: u64,
    /// The chosen disk. Nothing is the folder of the settings.
    folder: Option<PathBuf>,
    /// Most bytes of all recordings, 0 for no limit.
    limit: u64,
    when_full: WhenFull,
    /// Names of files that are never deleted by themselves.
    marked: BTreeSet<String>,
    /// Recordings that are over, the newest last.
    history: Vec<Value>,
    /// What everybody reads who connects.
    welcome: String,
}

impl Book {
    fn json(&self) -> Value {
        json!({
            "plans": self.plans.iter().map(Plan::json).collect::<Vec<_>>(),
            "last_id": self.last_id,
            "folder": self.folder,
            "limit": self.limit,
            "delete_oldest": self.when_full == WhenFull::DeleteOldest,
            "marked": self.marked,
            "history": self.history,
            "welcome": self.welcome,
        })
    }

    fn read(value: &Value) -> Self {
        let plans = value["plans"].as_array().into_iter().flatten();
        let marked = value["marked"].as_array().into_iter().flatten();
        Self {
            plans: plans
                .filter_map(Plan::read)
                .filter(|p| p.check().is_ok())
                .collect(),
            last_id: value["last_id"].as_u64().unwrap_or(0),
            folder: value["folder"].as_str().map(Into::into),
            limit: value["limit"].as_u64().unwrap_or(0),
            when_full: match value["delete_oldest"].as_bool() {
                Some(true) => WhenFull::DeleteOldest,
                _ => WhenFull::Stop,
            },
            marked: marked
                .filter_map(|m| Some(m.as_str()?.to_string()))
                .collect(),
            history: value["history"].as_array().cloned().unwrap_or_default(),
            welcome: value["welcome"].as_str().unwrap_or_default().into(),
        }
    }
}

struct Entry {
    name: String,
    bytes: u64,
    /// When it was written to last, in seconds since 1970.
    time: f64,
}

/// The recordings of a folder, the newest first.
fn recordings(folder: &Path) -> Vec<Entry> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let entry = |file: std::fs::DirEntry| {
        let name = file.file_name().into_string().ok()?;
        let is_sound = [".wav", ".flac"].iter().any(|e| name.ends_with(e));
        // Does not follow links, which could lead anywhere. What the folder itself knows is old on Windows.
        let told = std::fs::symlink_metadata(file.path())
            .ok()
            .filter(|m| is_sound && m.is_file())?;
        let time = told.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Entry {
            name,
            bytes: told.len(),
            time: time.as_secs_f64(),
        })
    };
    let mut all: Vec<Entry> = all.filter_map(entry).collect();
    all.sort_by(|a, b| b.time.total_cmp(&a.time).then(b.name.cmp(&a.name)));
    all
}

#[derive(Default)]
struct Inner {
    book: Book,
    /// What runs now, by plan: when it began, and what it has made so far.
    running: HashMap<u64, (f64, Taken)>,
    /// Files whose recording has just ended, and when. Their end may still be on its way.
    ending: Vec<(f64, String)>,
    /// Why nothing can be recorded, if there is no space.
    full: Option<String>,
    looked: Option<Instant>,
    /// The chosen disk is not plugged in.
    is_away: bool,
    asking: Vec<Mouth>,
}

impl Inner {
    /// Whether a file is still written. The last sound of a recording reaches the disk a moment after its end.
    fn grows(&self, file: &Entry, now: f64) -> bool {
        let mut growing = self.running.values().flat_map(|r| &r.1.growing);
        let mut ending = self.ending.iter().filter(|e| (now - e.0).abs() < 2.0);
        growing.any(|name| *name == file.name)
            || ending.any(|e| e.1 == file.name)
            || (now - file.time).abs() < 2.0
    }
}

pub struct Clerk {
    /// The file with the book. Without one nothing is remembered.
    path: Option<PathBuf>,
    /// The usual folder.
    folder: PathBuf,
    rooms: Arc<Mutex<Vec<Room>>>,
    inner: Mutex<Inner>,
    sky: Mutex<Sky>,
    users: Arc<Users>,
    name: String,
    began: f64,
    /// Whether it can start again, and whether it is to.
    restarts: bool,
    restart: Arc<AtomicBool>,
    updates: Arc<Updates>,
    setup: Setup,
    /// What another program on this computer has for the page, since the owner has asked for it.
    moving: Mutex<Value>,
    tailnet: Option<Arc<Tailnet>>,
    page: Option<Arc<Server>>,
}

impl Clerk {
    pub fn new(
        config: &Config,
        folder: PathBuf,
        rooms: Arc<Mutex<Vec<Room>>>,
        users: Arc<Users>,
        tailnet: Option<Arc<Tailnet>>,
        page: Option<Arc<Server>>,
    ) -> Self {
        let path = config.plans.clone();
        let mut book = Book::default();
        if let Some(path) = &path {
            match std::fs::read(path) {
                Ok(text) => match serde_json::from_slice(&text) {
                    Ok(value) => book = Book::read(&value),
                    Err(e) => {
                        log::warn!("{}: {e}. It is kept beside a new one", path.display());
                        let _ = std::fs::rename(path, path.with_extension("damaged"));
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => log::warn!("{}: {e}", path.display()),
            }
        }
        // Beside the plans, where an app on the same computer has its orbits too.
        let beside = path.as_ref().and_then(|p| p.parent());
        let orbits = beside
            .unwrap_or(&folder)
            .join(perfect_sdr_orbit_data::FOLDER);
        Self {
            sky: Mutex::new(Sky::new(orbits)),
            users,
            name: config.name.clone(),
            began: now(),
            restarts: config.restarts,
            restart: Arc::default(),
            updates: Arc::new(Updates::new(path.as_deref(), config.restarts)),
            setup: Setup::new(config),
            moving: Mutex::default(),
            tailnet,
            page,
            path,
            folder,
            rooms,
            inner: Mutex::new(Inner {
                book,
                ..Default::default()
            }),
        }
    }

    pub fn welcome(&self) -> String {
        lock(&self.inner).book.welcome.clone()
    }

    pub fn wants_restart(&self) -> bool {
        self.restart.load(Ordering::Relaxed)
    }

    fn save(&self, book: &Book) {
        let Some(path) = &self.path else { return };
        // Never there with only a part of its content.
        let new = path.with_extension("new");
        // Windows only lets the one who writes it wait for the disk.
        let done = File::create(&new)
            .and_then(|mut file| {
                file.write_all(book.json().to_string().as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&new, path));
        if let Err(e) = done {
            log::warn!("The plans could not be saved in {}: {e}", path.display());
        }
    }

    /// Where recordings go now, and whether the chosen disk is away.
    fn place(&self, book: &Book) -> (PathBuf, bool) {
        match &book.folder {
            None => (self.folder.clone(), false),
            Some(folder) => match disk::plugged_in().iter().any(|d| d.folder == *folder) {
                true => (folder.clone(), false),
                false => (self.folder.clone(), true),
            },
        }
    }

    /// Runs once a second.
    pub fn tick(&self) {
        if power::look() {
            log::warn!("{}", power::WEAK);
        }
        let mut inner = lock(&self.inner);
        let inner = &mut *inner;
        let now = now();
        let (folder, is_away) = self.place(&inner.book);
        if is_away != inner.is_away {
            inner.is_away = is_away;
            if is_away {
                log::warn!(
                    "The disk for the recordings is gone. They go to {}",
                    folder.display()
                );
            }
        }
        self.look_at_space(inner, &folder);
        let mut sky = lock(&self.sky);
        if now > SOME_TIME_AGO {
            sky.follow(&mut inner.book.plans, now);
        }
        let mut due: Vec<(f64, Plan)> = Vec::new();
        // Without the right time nobody can say what is due.
        if now > SOME_TIME_AGO && inner.full.is_none() {
            let running = inner.book.plans.iter().filter_map(|plan| {
                let (start, _) = plan.next(now).filter(|(start, _)| *start <= now)?;
                Some((start, plan.clone()))
            });
            due.extend(running);
            // Who came first has the band.
            due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        }
        let rooms = lock(&self.rooms);
        for (place, room) in rooms.iter().enumerate() {
            let id = room.name().id;
            let is_here = |plan: &Plan| plan.radio == id || plan.radio.is_empty() && place == 0;
            let takes = due
                .iter()
                .filter(|(_, plan)| is_here(plan))
                .map(|(_, plan)| Take {
                    id: plan.id,
                    name: plan.name.clone(),
                    channels: plan.channels.clone(),
                    folder: folder.clone(),
                    format: Format::Flac,
                    only_signals: plan.only_signals,
                    sound: plan.sound,
                    raw: plan.raw,
                    flight: sky.flight(plan),
                });
            room.record(takes.collect());
        }
        let mut taken: HashMap<u64, Taken> = HashMap::new();
        for made in rooms.iter().flat_map(Room::taken) {
            taken.insert(made.id, made);
        }
        drop(rooms);
        drop(sky);
        for (start, plan) in &due {
            let entry = inner.running.entry(plan.id);
            let known = entry.or_insert_with(|| {
                log::info!("Recording begins: {}", title(plan));
                (*start, Taken::default())
            });
            known.1 = taken.remove(&plan.id).unwrap_or_else(|| Taken {
                problem: Some("This radio is not plugged in".into()),
                ..std::mem::take(&mut known.1)
            });
        }
        let is_due = |id: &u64| due.iter().any(|(_, plan)| plan.id == *id);
        let over: Vec<u64> = inner
            .running
            .keys()
            .filter(|id| !is_due(id))
            .copied()
            .collect();
        let mut is_new = !over.is_empty();
        for id in over {
            let (start, made) = inner.running.remove(&id).unwrap_or_default();
            inner.ending.retain(|e| now - e.0 < 2.0);
            let ending = made.growing.iter().map(|name| (now, name.clone()));
            inner.ending.extend(ending);
            let name = inner.book.plans.iter().find(|p| p.id == id).map(title);
            let name = name.unwrap_or_else(|| made.title.clone());
            log::info!("Recording ends: {name}, {} files", made.files);
            inner.book.history.push(json!({
                "name": name,
                "start": start,
                "end": now,
                "files": made.files,
                "problem": made.problem,
            }));
        }
        if now > SOME_TIME_AGO {
            let gone = |plan: &Plan| plan.next(now).is_none() && !plan.waits();
            for plan in inner.book.plans.iter().filter(|p| gone(p)) {
                is_new = true;
                // It had no chance to begin.
                if plan.over == 0.0
                    && let When::At { start, .. } = plan.when
                    && !inner.book.history.iter().any(|h| {
                        h["name"] == title(plan) && h["end"].as_f64().is_some_and(|e| e > start)
                    })
                {
                    inner.book.history.push(json!({
                        "name": title(plan),
                        "start": start,
                        "end": start,
                        "files": 0,
                        "problem": "The station was off, or its disk was full",
                    }));
                }
            }
            inner.book.plans.retain(|p| !gone(p));
        }
        if is_new {
            let old = inner.book.history.len().saturating_sub(HISTORY);
            inner.book.history.drain(..old);
            self.save(&inner.book);
        }
    }

    fn look_at_space(&self, inner: &mut Inner, folder: &Path) {
        if inner.looked.is_some_and(|l| l.elapsed() < LOOK_AT_SPACE) {
            return;
        }
        inner.looked = Some(Instant::now());
        let mut files = recordings(folder);
        let mut used: u64 = files.iter().map(|f| f.bytes).sum();
        let Ok((mut free, _)) = disk::space(folder) else {
            return;
        };
        let book = &inner.book;
        let more = if inner.full.is_some() { AGAIN } else { 0 };
        let has_room = |used: u64, free: u64| {
            free > RESERVE + more
                && (book.limit == 0 || used + more.min(book.limit / 20) < book.limit)
        };
        if !has_room(used, free) && book.when_full == WhenFull::DeleteOldest {
            let now = now();
            files.retain(|f| !book.marked.contains(&f.name) && !inner.grows(f, now));
            while !has_room(used, free) {
                let Some(oldest) = files.pop() else { break };
                match std::fs::remove_file(folder.join(&oldest.name)) {
                    Ok(()) => {
                        log::info!("{} was deleted to make space", oldest.name);
                        used -= oldest.bytes;
                        free += oldest.bytes;
                    }
                    Err(e) => log::warn!("{} cannot be deleted: {e}", oldest.name),
                }
            }
        }
        let full = match has_room(used, free) {
            true => None,
            false if free <= RESERVE + more => Some("The disk is full"),
            false => Some("The recordings have reached their limit"),
        };
        if full.is_some() && inner.full.is_none() {
            log::warn!("Nothing is recorded: {}", full.unwrap_or_default());
        }
        inner.full = full.map(Into::into);
    }

    /// Answers one app until it goes. `user` is whose it is, empty for the owner.
    pub fn serve(self: &Arc<Self>, mut link: Link, user: String) {
        let mut inner = lock(&self.inner);
        inner.asking.retain(|m| !m.is_dead());
        if inner.asking.len() >= MOST_ASKING {
            return link.leave("Too many devices use the remote station now");
        }
        inner.asking.push(link.mouth());
        drop(inner);
        let clerk = self.clone();
        std::thread::spawn(move || {
            while let Ok(message) = link.hear() {
                let Message::Ask(ask) = message else { continue };
                let number = ask.number;
                // Looked up each time, because the owner may have changed it.
                let Some(rights) = clerk.users.rights(&user) else {
                    link.leave("Your access to this station has ended");
                    return;
                };
                link.say(match ask.what.as_str() {
                    "read" if rights.records => match clerk.read(&ask.with) {
                        Ok((from, bytes)) => Message::Piece(Piece {
                            number,
                            from,
                            bytes,
                        }),
                        Err(why) => Message::Answer(Answer {
                            number,
                            result: Err(why),
                        }),
                    },
                    what => Message::Answer(Answer {
                        number,
                        result: clerk.answer_to(&user, rights, what, &ask.with),
                    }),
                });
            }
        });
    }

    pub fn close(&self) {
        for mouth in lock(&self.inner).asking.drain(..) {
            mouth.close();
        }
    }

    /// The path of a recording. Only those in the folder count, whatever is asked for.
    fn file(&self, name: &str) -> Result<PathBuf, String> {
        let folder = self.place(&lock(&self.inner).book).0;
        let is_there = recordings(&folder).iter().any(|f| f.name == name);
        match is_there {
            true => Ok(folder.join(name)),
            false => Err(GONE.into()),
        }
    }

    fn read(&self, with: &Value) -> Result<(u64, Vec<u8>), String> {
        let from = with["from"].as_u64().unwrap_or(0);
        let path = self.file(with["name"].as_str().unwrap_or_default())?;
        let mut bytes = Vec::new();
        let done = File::open(&path).and_then(|mut file| {
            file.seek(SeekFrom::Start(from))?;
            file.take(PIECE as u64).read_to_end(&mut bytes)
        });
        done.map_err(|e| format!("The recording cannot be read: {e}"))?;
        Ok((from, bytes))
    }

    /// Answers only what this person may know and do.
    fn answer_to(
        &self,
        user: &str,
        rights: Rights,
        what: &str,
        with: &Value,
    ) -> Result<Value, String> {
        let is_owner = user.is_empty();
        match what {
            "welcome" | "add_user" | "change_user" | "remove_user" | "restart"
            | "look_for_update" | "update" | "setup" | "page" | "block" | "allow" | "notice"
            | "remove_letter" | "look_to_move_in" | "move_in"
                if !is_owner =>
            {
                Err(NOT_THE_OWNER.into())
            }
            "overview" if is_owner => {
                self.updates.look(false);
                let mut told = self.overview();
                told["station"] = self.about();
                Ok(told)
            }
            _ if !rights.records => {
                Err("The owner of this station has not allowed you to use its recordings".into())
            }
            _ => self.answer(what, with),
        }
    }

    /// Everything only the owner sees.
    fn about(&self) -> Value {
        json!({
            "name": self.name,
            "version": crate::VERSION,
            "began": self.began,
            "welcome": self.welcome(),
            "users": self.users.json(),
            "lines": journal::last(LINES),
            "restarts": self.restarts,
            "update": self.updates.json(),
            "setup": self.setup.json(self.tailnet.as_deref()),
            "page": self.page(),
            "moving": *lock(&self.moving),
        })
    }

    /// The page for everybody: how it is set, who listens and who is blocked. `Null` if there is none and none can be made.
    fn page(&self) -> Value {
        let settings = self.setup.page();
        let Some(page) = &self.page else {
            return match settings {
                Value::Null => Value::Null,
                settings => json!({"on": false, "settings": settings}),
            };
        };
        let mut told = page.json();
        told["on"] = true.into();
        told["port"] = page.address().port().into();
        told["settings"] = settings;
        told
    }

    /// Nothing may break off a recording.
    fn is_idle(&self) -> Result<(), String> {
        let inner = lock(&self.inner);
        let now = now();
        let next = inner.book.plans.iter().filter_map(|p| p.next(now));
        if !inner.running.is_empty() {
            return Err("The station records now. End the recording first".into());
        }
        match next.map(|n| n.0).any(|start| start < now + SOON) {
            true => Err("A recording begins in a few minutes. Try it after that".into()),
            false => Ok(()),
        }
    }

    fn update(&self) -> Result<Value, String> {
        self.is_idle()?;
        let restart = self.restart.clone();
        self.updates
            .install(move || restart.store(true, Ordering::Relaxed))?;
        Ok(Value::Null)
    }

    fn restart(&self) -> Result<Value, String> {
        if !self.restarts {
            return Err("This station belongs to an app. Start the app again".into());
        }
        self.is_idle()?;
        log::info!("Starts again, as the owner wants");
        self.restart.store(true, Ordering::Relaxed);
        Ok(Value::Null)
    }

    fn answer(&self, what: &str, with: &Value) -> Result<Value, String> {
        let name = with["name"].as_str().unwrap_or_default();
        let id = with["id"].as_u64().unwrap_or(0);
        let names = || -> Vec<String> {
            let names = with["names"].as_array().into_iter().flatten();
            names
                .filter_map(|n| Some(n.as_str()?.to_string()))
                .collect()
        };
        match what {
            "overview" => Ok(self.overview()),
            "files" => Ok(self.files(with["from"].as_u64().unwrap_or(0) as usize)),
            "file" => {
                let path = self.file(with["name"].as_str().unwrap_or_default())?;
                let told = path.metadata().map_err(|e| e.to_string())?;
                Ok(json!({"bytes": told.len()}))
            }
            "add" => self.add(with),
            "remove" => {
                let mut inner = lock(&self.inner);
                let plan = inner.book.plans.iter().position(|p| p.id == id);
                let plan = plan.ok_or("This recording is not planned any more")?;
                let plan = inner.book.plans.remove(plan);
                if let Some((_, taken)) = inner.running.get_mut(&id) {
                    taken.title = title(&plan);
                }
                self.save(&inner.book);
                drop(inner);
                self.tick();
                Ok(Value::Null)
            }
            "stop" => {
                let mut inner = lock(&self.inner);
                let runs = inner.running.contains_key(&id);
                let plan = inner.book.plans.iter_mut().find(|p| p.id == id);
                let plan = plan.filter(|_| runs).ok_or("This is not recorded now")?;
                plan.over = now();
                self.save(&inner.book);
                drop(inner);
                self.tick();
                Ok(Value::Null)
            }
            "settings" => self.change(with),
            "welcome" => {
                let text = with["text"].as_str().unwrap_or_default().trim();
                if text.chars().count() > LONGEST_WELCOME {
                    return Err("This text is too long".into());
                }
                let mut inner = lock(&self.inner);
                inner.book.welcome = text.into();
                self.save(&inner.book);
                Ok(Value::Null)
            }
            "add_user" => {
                let code = self.users.add(name, Rights::read(&with["rights"]))?;
                Ok(json!({"code": code}))
            }
            "change_user" => {
                let rights = Rights::read(&with["rights"]);
                self.users.allow(name, rights).map(|()| Value::Null)
            }
            "remove_user" => self.users.remove(name).map(|()| Value::Null),
            "restart" => self.restart(),
            "setup" => {
                self.is_idle()?;
                self.setup.change(with)?;
                self.restart()
            }
            "page" => {
                self.is_idle()?;
                self.setup.change_page(with)?;
                self.restart()
            }
            "look_to_move_in" => {
                let looked = self.setup.move_in(with, false);
                *lock(&self.moving) = looked.as_ref().ok().cloned().unwrap_or_default();
                looked.map(|_| Value::Null)
            }
            "move_in" => {
                self.is_idle()?;
                self.setup.move_in(with, true)?;
                self.restart()
            }
            "block" | "allow" | "notice" | "remove_letter" => {
                let page = self.page.as_ref();
                let guard = page.ok_or("The public page is not switched on")?.guard();
                match what {
                    "block" => guard.block(&with["whom"], with["hours"].as_f64()),
                    "notice" => {
                        guard.tell_all(with["text"].as_str().unwrap_or_default());
                        Ok(())
                    }
                    "remove_letter" => guard.remove_letter(with["id"].as_u64().unwrap_or(u64::MAX)),
                    _ => guard.allow(with["address"].as_str().unwrap_or_default()),
                }
                .map(|()| Value::Null)
            }
            "update" => self.update(),
            "look_for_update" => {
                self.updates.look(true);
                Ok(Value::Null)
            }
            "delete" => {
                let mut inner = lock(&self.inner);
                let folder = self.place(&inner.book).0;
                let (all, now) = (recordings(&folder), now());
                for name in names() {
                    let file = all.iter().find(|f| f.name == name).ok_or(GONE)?;
                    if inner.grows(file, now) {
                        return Err("This is recorded now. End the recording first".into());
                    }
                    std::fs::remove_file(folder.join(&name))
                        .map_err(|e| format!("{name} cannot be deleted: {e}"))?;
                }
                for name in names() {
                    inner.book.marked.remove(&name);
                }
                inner.looked = None;
                self.save(&inner.book);
                Ok(Value::Null)
            }
            "mark" => {
                let mut inner = lock(&self.inner);
                for name in names() {
                    match with["on"].as_bool().unwrap_or(true) {
                        true => inner.book.marked.insert(name),
                        false => inner.book.marked.remove(&name),
                    };
                }
                self.save(&inner.book);
                Ok(Value::Null)
            }
            _ => Err(perfect_sdr_remote::TOO_OLD.into()),
        }
    }

    fn overview(&self) -> Value {
        let radios: Vec<Value> = (lock(&self.rooms).iter().map(Room::name))
            .map(|r| json!({"id": r.id, "name": r.name}))
            .collect();
        let inner = lock(&self.inner);
        let sky = lock(&self.sky);
        let now = now();
        let (folder, is_away) = self.place(&inner.book);
        let plans: Vec<Value> = (inner.book.plans.iter())
            .map(|plan| {
                let mut told = plan.json();
                let next = plan.next(now);
                told["next"] = json!(next.map(|n| n.0));
                told["problem"] = json!(sky.problem(plan));
                told["end"] = json!(next.map(|n| n.1).filter(|e| e.is_finite()));
                if let Some((start, made)) = inner.running.get(&plan.id) {
                    told["running"] = json!({
                        "since": start,
                        "files": made.files,
                        "growing": made.growing,
                        "hears": made.hears,
                        "problem": made.problem,
                    });
                }
                told
            })
            .collect();
        let own = Disk {
            name: String::new(),
            folder: self.folder.clone(),
        };
        let disks: Vec<Value> = (std::iter::once(own).chain(disk::plugged_in()))
            .map(|disk| {
                let space = disk::space(&disk.folder).ok();
                json!({
                    "name": disk.name,
                    "folder": disk.folder,
                    "chosen": disk.folder == folder,
                    "free": space.map(|s| s.0),
                    "size": space.map(|s| s.1),
                })
            })
            .collect();
        let used: u64 = recordings(&folder).iter().map(|f| f.bytes).sum();
        json!({
            "time": now,
            "clock_is_wrong": now <= SOME_TIME_AGO,
            "power_is_weak": power::is_weak(),
            "radios": radios,
            "plans": plans,
            "history": inner.book.history.iter().rev().take(30).collect::<Vec<_>>(),
            "disks": disks,
            "disk_is_away": is_away,
            "used": used,
            "limit": inner.book.limit,
            "delete_oldest": inner.book.when_full == WhenFull::DeleteOldest,
            "full": inner.full,
        })
    }

    fn files(&self, from: usize) -> Value {
        let inner = lock(&self.inner);
        let all = recordings(&self.place(&inner.book).0);
        let now = now();
        let some: Vec<Value> = (all.iter().skip(from).take(FILES))
            .map(|f| {
                json!({
                    "name": f.name,
                    "bytes": f.bytes,
                    "time": f.time,
                    "marked": inner.book.marked.contains(&f.name),
                    "grows": inner.grows(f, now),
                })
            })
            .collect();
        json!({"all": all.len(), "files": some})
    }

    fn add(&self, with: &Value) -> Result<Value, String> {
        let mut plan = Plan::read(with).ok_or(perfect_sdr_remote::TOO_OLD)?;
        plan.check()?;
        plan.over = 0.0;
        let now = now();
        if let When::Now { since, .. } = &mut plan.when {
            // The clock of the app may go differently.
            *since = now;
        }
        if let When::Passes {
            satellite, coming, ..
        } = &mut plan.when
        {
            // Worked out here, with the clock of the station.
            coming.clear();
            let mut sky = lock(&self.sky);
            sky.learn(*satellite, with["orbit"].as_str().unwrap_or_default());
            sky.follow(std::slice::from_mut(&mut plan), now);
        }
        if plan.next(now).is_none() && !plan.waits() {
            return Err("This time is over".into());
        }
        let rooms = lock(&self.rooms);
        let room = match plan.radio.is_empty() {
            true => rooms.first(),
            false => rooms.iter().find(|r| r.name().id == plan.radio),
        };
        let room = room.ok_or("The remote station does not have this radio")?;
        plan.radio = room.name().id;
        let width = room.width();
        drop(rooms);
        if !fits(&[&plan], width) {
            return Err("These frequencies are too far apart for one radio".into());
        }
        let mut inner = lock(&self.inner);
        let clashes: Vec<String> = (inner.book.plans.iter())
            .filter(|other| clash(&plan, other, width, now))
            .map(title)
            .collect();
        inner.book.last_id += 1;
        plan.id = inner.book.last_id;
        log::info!("Planned: {}", title(&plan));
        inner.book.plans.push(plan);
        self.save(&inner.book);
        let id = inner.book.last_id;
        drop(inner);
        self.tick();
        Ok(json!({"id": id, "conflicts": clashes}))
    }

    fn change(&self, with: &Value) -> Result<Value, String> {
        let mut inner = lock(&self.inner);
        if let Some(folder) = with["folder"].as_str().map(PathBuf::from) {
            // Only what the station itself has offered.
            let is_known = disk::plugged_in().iter().any(|d| d.folder == folder);
            inner.book.folder = match folder == self.folder {
                true => None,
                false if is_known => {
                    std::fs::create_dir_all(&folder)
                        .map_err(|e| format!("Nothing can be written to this disk: {e}"))?;
                    Some(folder)
                }
                false => return Err("This disk is not plugged in at the station".into()),
            };
        }
        if let Some(limit) = with["limit"].as_u64() {
            inner.book.limit = limit;
        }
        if let Some(oldest) = with["delete_oldest"].as_bool() {
            inner.book.when_full = match oldest {
                true => WhenFull::DeleteOldest,
                false => WhenFull::Stop,
            };
        }
        inner.looked = None;
        self.save(&inner.book);
        Ok(Value::Null)
    }
}

/// How a plan is called for people.
fn title(plan: &Plan) -> String {
    if !plan.name.is_empty() {
        return plan.name.clone();
    }
    let channels = plan.channels.iter();
    let names: Vec<String> = channels
        .take(3)
        .map(|c| format!("{} MHz {}", c.frequency / 1e6, c.mode.label()))
        .collect();
    let more = if plan.channels.len() > 3 { ", …" } else { "" };
    format!("{}{more}", names.join(", "))
}

/// Whether a radio that receives so much at once can record all of these at the same time.
fn fits(plans: &[&Plan], width: f64) -> bool {
    let channels = plans.iter().flat_map(|p| &p.channels);
    let all: Vec<_> = channels.map(|c| (c.frequency, c.mode)).collect();
    match width > 0.0 {
        true => center_for(&all, width).is_some(),
        // A transceiver has one frequency and nothing around it.
        false => all.iter().all(|c| *c == all[0]) && plans.iter().all(|p| !p.raw),
    }
}

/// Whether two plans want the same radio at the same time and do not fit into one band.
fn clash(a: &Plan, b: &Plan, width: f64, now: f64) -> bool {
    if a.radio != b.radio || fits(&[a, b], width) {
        return false;
    }
    let (first, second) = (a.between(now, now + AHEAD), b.between(now, now + AHEAD));
    let overlap = |x: &(f64, f64)| second.iter().any(|y| x.0 < y.1 && y.0 < x.1);
    first.iter().any(overlap)
}
