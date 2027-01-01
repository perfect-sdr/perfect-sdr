// SPDX-License-Identifier: MPL-2.0

//! One radio of the station, and everybody who uses it.
//!
//! Each guest has a frequency of their own inside of the band that the radio receives. One of them holds the band: only
//! what this one wants moves it. Another one can take that over, and only one at a time transmits.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use perfect_sdr_dsp::digital::Station;
use perfect_sdr_engine::{Format, SAMPLE_RATES, SendInfo};
use perfect_sdr_remote::{
    About, Band, Encoder, Link, Message, Mouth, Move, Order, PlanChannel, Quality, RadioName,
    Report, Rights, Share, State, Steer, View, Wanted,
};

use crate::lock;
use crate::rotator::{Mast, Watch};
use crate::sending::{Desk, Progress};
use crate::sky::Flight;
use crate::users::Users;
use crate::web::shifts::Shifts;

/// Time between two looks at everything.
const TURN: Duration = Duration::from_millis(20);
/// The state is told at least so often.
const NEWS: Duration = Duration::from_secs(1);
/// The radio stays on for so long after the last app has gone, in case it comes back.
const GRACE: Duration = Duration::from_secs(30);
/// More would only be a mistake.
const MOST_GUESTS: usize = 16;

/// Moves the band while no app does, if the radio has a page for everybody.
const PAGE: &str = "The public page";

/// Tells the guests of a room apart.
pub type Who = u64;

/// Sound, how strong the signal is, and whether the squelch is open.
#[derive(Default)]
pub struct Heard {
    pub sound: Vec<f32>,
    pub level_db: f32,
    pub open: bool,
    /// How long ago this was received, if it is not the present.
    pub ago: Option<Duration>,
}

/// Something that is to be recorded now.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    /// Of the plan.
    pub id: u64,
    pub name: String,
    pub channels: Vec<PlanChannel>,
    pub folder: PathBuf,
    pub format: Format,
    /// Leaves out silence.
    pub only_signals: bool,
    pub sound: bool,
    /// The whole band.
    pub raw: bool,
    /// The satellite that sends it.
    pub flight: Option<Flight>,
}

/// How a [`Take`] goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    pub id: u64,
    pub title: String,
    /// Files that are complete.
    pub files: u64,
    /// The names of those that grow.
    pub growing: Vec<String>,
    /// Whether there is a signal on one of the channels.
    pub hears: bool,
    pub problem: Option<String>,
}

/// What the station listens with.
pub trait Radio {
    /// Somebody is there, or nobody any more.
    fn switch(&mut self, on: bool);
    /// Does what a guest wants. The one who holds the band moves it. False if a frequency was wanted that is not in the band.
    fn want(&mut self, who: Who, wanted: &Wanted, holds: bool) -> bool;
    /// This guest is gone.
    fn forget(&mut self, who: Who);
    /// The most detailed picture that somebody wants.
    fn show(&mut self, bins: usize);
    /// How it is for this guest. `None` until they wanted something.
    fn state(&mut self, who: Who) -> Option<State>;
    /// Is called in each turn, before anybody hears.
    fn listen(&mut self) {}
    /// The sound for this guest since the last time.
    fn hear(&mut self, who: Who) -> Heard;
    /// Reads all stations with Morse code around this frequency, or none any more. Gives those of the last minute.
    fn morse(&mut self, _middle: Option<f64>) -> Vec<Station> {
        Vec::new()
    }
    /// Keeps so much of what is received, so that guests can go back. Zero keeps nothing.
    fn keep(&mut self, _length: Duration) {}
    /// This guest hears what was received so long ago and goes on from there. `None` is the present.
    fn rewind(&mut self, _who: Who, _ago: Option<Duration>) {}
    /// The raw signal since the last time, if somebody wants it.
    fn band(&mut self, _on: bool) -> Vec<Band> {
        Vec::new()
    }
    /// The pictures of the band since the last time.
    fn views(&mut self) -> Vec<View>;
    /// What it can send with, if it can now.
    fn sender(&mut self) -> Option<SendInfo>;
    /// Begins to send. Whether that is allowed was looked at before.
    fn send(&mut self, order: &Order) -> Result<(), String>;
    /// Sound for that, at 48 kHz.
    fn speak(&mut self, sound: &[f32]);
    fn steer(&mut self, steer: &Steer);
    /// Lets it end after the last sound, or takes the power off at once.
    fn end(&mut self, at_once: bool);
    /// From now on this is recorded and nothing else. Who comes first is more important.
    fn record(&mut self, takes: Vec<Take>);
    fn taken(&self) -> Vec<Taken>;
    /// How much it can receive at once, in Hz.
    fn width(&self) -> f64 {
        f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1])
    }
    /// `None` if nothing was sent.
    fn sent(&mut self) -> Option<Progress>;
    /// What this guest wants of the controls of a transceiver, or why they may not have it. `may_send` is the
    /// permission of the person at the station.
    fn handle(&mut self, _who: Who, _wishes: &str, _may: Result<(), String>, _may_send: bool) {}
    /// What is new about those controls for this guest.
    fn news(&mut self, _who: Who, _quality: Quality) -> Option<String> {
        None
    }
}

/// What the threads of the station tell each other about a room.
struct Board {
    name: Mutex<RadioName>,
    /// The names of the guests.
    guests: Mutex<Vec<String>>,
    takes: Mutex<Vec<Take>>,
    taken: Mutex<Vec<Taken>>,
    width: Mutex<f64>,
}

/// Runs in a thread of its own until it is dropped.
pub struct Room {
    board: Arc<Board>,
    door: Option<Sender<(Link, About)>>,
    thread: Option<JoinHandle<()>>,
}

impl Room {
    pub fn open(
        name: RadioName,
        may_send: Arc<AtomicBool>,
        users: Arc<Users>,
        crowd: Option<Shifts>,
        mast: Arc<Mast>,
        radio: impl FnOnce() -> Box<dyn Radio> + Send + 'static,
    ) -> Self {
        let board = Arc::new(Board {
            name: Mutex::new(name),
            guests: Mutex::default(),
            takes: Mutex::default(),
            taken: Mutex::default(),
            width: Mutex::new(f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1])),
        });
        let (door, inbox) = channel();
        let inside = board.clone();
        let thread = std::thread::Builder::new()
            .name("station-radio".into())
            .spawn(move || {
                // Some sound cards have to stay in the thread that has opened them.
                let party = Party {
                    radio: radio(),
                    board: inside,
                    takes: Vec::new(),
                    crowd,
                    may_send,
                    changes: users.changes(),
                    users,
                    mast,
                    guests: Vec::new(),
                    next: 1,
                    holder: None,
                    left: None,
                    bins: 0,
                };
                party.run(&inbox);
            })
            .expect("thread");
        Self {
            board,
            door: Some(door),
            thread: Some(thread),
        }
    }

    pub fn name(&self) -> RadioName {
        lock(&self.board.name).clone()
    }

    pub fn guests(&self) -> Vec<String> {
        lock(&self.board.guests).clone()
    }

    /// What is to be recorded from now on.
    pub fn record(&self, takes: Vec<Take>) {
        *lock(&self.board.takes) = takes;
    }

    pub fn taken(&self) -> Vec<Taken> {
        lock(&self.board.taken).clone()
    }

    pub fn width(&self) -> f64 {
        *lock(&self.board.width)
    }

    pub fn let_in(&self, link: Link, about: About) {
        if let Some(door) = &self.door {
            let _ = door.send((link, about));
        }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.door = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// An app that uses the radio.
struct Guest {
    who: Who,
    device: u64,
    name: String,
    /// Empty is the owner.
    user: String,
    rights: Rights,
    mouth: Mouth,
    messages: Receiver<Message>,
    encoder: Encoder,
    quality: Quality,
    /// How detailed the picture is to be.
    bins: usize,
    /// What was wanted last, in case the band may be moved later.
    wanted: Option<Wanted>,
    refused: u64,
    /// What it was told last, and when.
    told: Option<(State, Instant)>,
    /// When the last picture was sent.
    seen: Instant,
    /// Whether the app runs on this computer.
    is_here: bool,
    /// It gets the raw signal instead of sound and pictures.
    band: bool,
    desk: Desk,
    watch: Watch,
}

/// What a guest has said since the last time.
struct Said {
    wanted: Option<Wanted>,
    takes: bool,
    /// Where the antenna is to go, with the number of the order.
    moves: Option<(u64, Move)>,
    about_sending: Vec<Message>,
    handles: Vec<String>,
    /// New devices that this one lets in or sends away, by their numbers.
    admits: Vec<(u64, bool)>,
    gone: bool,
}

impl Guest {
    fn new(who: Who, mut link: Link, about: About) -> Self {
        let (mouth, is_here) = (link.mouth(), link.is_here());
        let (sender, messages) = sync_channel(64);
        std::thread::spawn(move || {
            while let Ok(message) = link.hear() {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let quality = Quality::default();
        Self {
            who,
            device: about.device,
            name: match (about.user.as_str(), about.name.trim()) {
                ("", "") => "A device without a name".into(),
                ("", name) => name.into(),
                (user, _) => user.into(),
            },
            user: about.user,
            rights: about.rights,
            mouth,
            messages,
            encoder: Encoder::new(quality, perfect_sdr_dsp::Mode::Nfm),
            quality,
            bins: 0,
            wanted: None,
            refused: 0,
            told: None,
            seen: Instant::now(),
            is_here,
            band: false,
            desk: Desk::default(),
            watch: Watch::default(),
        }
    }

    fn said(&self) -> Said {
        let mut said = Said {
            wanted: None,
            takes: false,
            moves: None,
            about_sending: Vec::new(),
            handles: Vec::new(),
            admits: Vec::new(),
            gone: false,
        };
        loop {
            match self.messages.try_recv() {
                // Of several wishes that have piled up only the last one counts.
                Ok(Message::Wanted(w)) => said.wanted = Some(w),
                Ok(Message::Take) => said.takes = true,
                Ok(Message::Move(number, what)) => said.moves = Some((number, what)),
                Ok(Message::Handle(wishes)) => said.handles.push(wishes),
                Ok(Message::Admit(id, allowed)) => said.admits.push((id, allowed)),
                Ok(message) => said.about_sending.push(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    said.gone = true;
                    break;
                }
            }
        }
        said
    }

    fn hear(&mut self, heard: Heard) {
        let mouth = &self.mouth;
        self.encoder.encode(&heard.sound, |wave| {
            mouth.say(Message::Sound(Report {
                level_db: heard.level_db,
                open: heard.open,
                wave,
            }));
        });
    }

    fn see(&mut self, view: &View) {
        let pause = Duration::from_secs_f64(1.0 / self.quality.picture().1);
        // The radio does not keep exactly to the time either.
        if self.bins > 0 && self.seen.elapsed() + TURN >= pause {
            self.seen = Instant::now();
            self.mouth.say(Message::View(coarser(view, self.bins)));
        }
    }

    fn tell(&mut self, state: State) {
        let is_old = |told: &(State, Instant)| told.0 != state || told.1.elapsed() > NEWS;
        if self.told.as_ref().is_none_or(is_old) {
            self.mouth.say(Message::State(Box::new(state.clone())));
            self.told = Some((state, Instant::now()));
        }
    }
}

/// The same picture with at most so many levels.
fn coarser(view: &View, most: usize) -> View {
    let count = view.levels.len();
    // It may show less than all of the band, so the count need not be a power of two.
    let every = count.div_ceil(most.max(16)).next_power_of_two();
    let kept = count / every;
    if every == 1 || kept < 16 {
        return view.clone();
    }
    // The same number on both sides, so that the center stays in the middle.
    let start = (count - kept * every) / 2;
    let parts = view.levels[start..start + kept * every].chunks_exact(every);
    let mean = |part: &[f32]| {
        let power: f32 = part.iter().map(|db| 10f32.powf(db / 10.0)).sum();
        10.0 * (power / every as f32).max(1e-20).log10()
    };
    let part = (kept * every) as f64 / count as f64;
    View {
        center: view.center,
        sample_rate: (f64::from(view.sample_rate) * part).round() as u32,
        levels: parts.map(mean).collect(),
    }
}

struct Party {
    radio: Box<dyn Radio>,
    board: Arc<Board>,
    /// What is recorded.
    takes: Vec<Take>,
    /// Those who listen in a browser, if the owner lets them. Then the band stays where it was put for them, until an app takes
    /// it over.
    crowd: Option<Shifts>,
    may_send: Arc<AtomicBool>,
    users: Arc<Users>,
    mast: Arc<Mast>,
    /// How often they had changed when the rights of the guests were looked up.
    changes: u64,
    /// In the order in which they have come.
    guests: Vec<Guest>,
    next: Who,
    /// Who moves the band.
    holder: Option<Who>,
    /// Since when nobody is there, while the radio is still on.
    left: Option<Instant>,
    /// Detail of the picture that the radio makes.
    bins: usize,
}

impl Party {
    fn run(mut self, door: &Receiver<(Link, About)>) {
        loop {
            // The pace of everything.
            match door.recv_timeout(TURN) {
                Ok((link, about)) => self.welcome(link, about),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.turn();
        }
        for mut guest in self.guests {
            guest.desk.leave(self.radio.as_mut());
            guest.mouth.close_gently();
        }
    }

    fn welcome(&mut self, link: Link, about: About) {
        // The same device comes again before the station has noticed that it was gone.
        let same = |g: &Guest| about.device != 0 && g.device == about.device;
        let held = match self.guests.iter().position(same) {
            Some(place) => {
                let who = self.guests[place].who;
                let held = self.holder == Some(who);
                self.dismiss(place, None);
                held
            }
            None => false,
        };
        if self.guests.len() >= MOST_GUESTS {
            link.leave("Too many devices use the remote station now");
            return;
        }
        let who = self.next;
        self.next += 1;
        let guest = Guest::new(who, link, about.clone());
        log::info!("{} is connected", guest.name);
        self.guests.push(guest);
        // Older apps do not know that somebody else may hold the band.
        let is_free = self.holder.is_none() && self.crowd.is_none();
        if about.rights.tunes && (held || !about.shares || is_free) {
            self.holder = Some(who);
        }
        if self.guests.len() == 1 {
            self.radio.switch(true);
        }
        self.left = None;
        self.show_names();
    }

    fn dismiss(&mut self, place: usize, why: Option<&str>) {
        let mut guest = self.guests.remove(place);
        guest.desk.leave(self.radio.as_mut());
        self.radio.forget(guest.who);
        self.mast.leave(&guest.watch);
        if self.holder == Some(guest.who) {
            self.holder = self.next_holder();
        }
        match why {
            Some(why) => {
                guest.mouth.say(Message::Goodbye(why.into()));
                std::thread::spawn(move || guest.mouth.close_gently());
            }
            None => guest.mouth.close(),
        }
        self.show_names();
    }

    /// Who is there the longest and may move the band. Nobody if it belongs to the public page, until an app takes it.
    fn next_holder(&self) -> Option<Who> {
        if self.crowd.is_some() {
            return None;
        }
        self.guests.iter().find(|g| g.rights.tunes).map(|g| g.who)
    }

    /// The owner has changed who may what.
    fn follow_users(&mut self) {
        let changes = self.users.changes();
        if changes == self.changes {
            return;
        }
        self.changes = changes;
        for place in (0..self.guests.len()).rev() {
            match self.users.rights(&self.guests[place].user) {
                Some(rights) => self.guests[place].rights = rights,
                None => {
                    self.dismiss(place, Some("Your access to this station has ended"));
                    if self.is_empty() {
                        self.left = Some(Instant::now());
                    }
                }
            }
        }
        let holds = |g: &Guest| Some(g.who) == self.holder && g.rights.tunes;
        if !self.guests.iter().any(holds) {
            self.holder = self.next_holder();
        }
    }

    fn show_names(&self) {
        *lock(&self.board.guests) = self.guests.iter().map(|g| g.name.clone()).collect();
    }

    fn turn(&mut self) {
        self.follow_users();
        let allowed = self.may_send.load(Ordering::Relaxed);
        for place in (0..self.guests.len()).rev() {
            let said = self.guests[place].said();
            // Nothing begins to turn for somebody who is gone.
            if let Some((number, what)) = said.moves.filter(|m| !said.gone || m.1 == Move::Stop) {
                let guest = &mut self.guests[place];
                let right = guest.rights.tunes;
                self.mast.take(&mut guest.watch, number, what, right);
            }
            // Only the owner lets new devices in, with the password itself and not with a code that somebody was given.
            for (id, allowed) in said.admits.iter().copied() {
                let guest = &self.guests[place];
                if guest.user.is_empty() && self.users.admit(id, allowed) {
                    let word = if allowed { "lets in" } else { "sends away" };
                    log::info!("{} {word} a new device", guest.name);
                }
            }
            if said.gone {
                log::info!("{} is gone", self.guests[place].name);
                self.dismiss(place, None);
                if self.is_empty() {
                    self.left = Some(Instant::now());
                }
                continue;
            }
            self.follow(place, said, allowed);
        }
        self.follow_takes();
        self.follow_crowd();
        self.radio.listen();
        *lock(&self.board.taken) = self.radio.taken();
        *lock(&self.board.width) = self.radio.width();
        let views = self.radio.views();
        let bands = self.radio.band(self.guests.iter().any(|g| g.band));
        let crowd = self.crowd.as_ref().map_or(0, Shifts::bins);
        let bins = self.guests.iter().map(|g| g.bins).fold(crowd, usize::max);
        if bins != self.bins && bins > 0 {
            self.bins = bins;
            self.radio.show(bins);
        }
        let holder = self.guests.iter().find(|g| Some(g.who) == self.holder);
        let holder = holder.map(|g| g.name.clone());
        let holder = holder.or(self.crowd.as_ref().map(|_| PAGE.into()));
        let count = self.guests.len() as u32;
        let fixed = self.takes.first().map(|t| match t.name.is_empty() {
            true => "A recording".to_string(),
            false => t.name.clone(),
        });
        for guest in &mut self.guests {
            let heard = self.radio.hear(guest.who);
            if guest.band {
                for band in &bands {
                    guest.mouth.say(Message::Band(band.clone()));
                }
            } else {
                guest.hear(heard);
                if let Some(view) = views.last() {
                    guest.see(view);
                }
            }
            self.mast
                .tell(&mut guest.watch, &guest.mouth, guest.rights.tunes);
            if let Some(news) = self.radio.news(guest.who, guest.quality) {
                guest.mouth.say(Message::Rig(news));
            }
            let sender = guest
                .desk
                .follow(self.radio.as_mut(), allowed && guest.rights.transmits);
            let Some(mut state) = self.radio.state(guest.who) else {
                continue;
            };
            if let Some(receiver) = &state.receiver {
                let mut name = lock(&self.board.name);
                if name.name != receiver.name {
                    name.name = receiver.name.clone();
                }
            }
            state.sender = sender;
            state.band &= guest.is_here;
            if guest.user.is_empty() {
                state.knocks = self.users.waiting.list();
            }
            state.share = Some(Share {
                holds: Some(guest.who) == self.holder,
                holder: holder.clone(),
                guests: count,
                fixed: fixed.clone(),
                refused: guest.refused,
            });
            guest.tell(state);
        }
        if let Some(crowd) = &mut self.crowd {
            crowd.serve(self.radio.as_mut(), &views);
        }
        if self.left.is_some_and(|t| t.elapsed() > GRACE) {
            self.radio.switch(false);
            self.left = None;
        }
    }

    /// Nobody needs the radio.
    fn is_empty(&self) -> bool {
        let crowd = self.crowd.as_ref().is_none_or(Shifts::is_empty);
        self.guests.is_empty() && self.takes.is_empty() && crowd
    }

    fn follow_crowd(&mut self) {
        let is_used = !self.guests.is_empty();
        let may_move = self.holder.is_none() && self.takes.is_empty();
        let Some(crowd) = &mut self.crowd else { return };
        let was_empty = crowd.is_empty();
        crowd.follow(self.radio.as_mut(), may_move, is_used);
        let is_empty = crowd.is_empty();
        if was_empty && !is_empty {
            self.radio.switch(true);
            self.left = None;
        }
        if !was_empty && self.is_empty() {
            self.left = Some(Instant::now());
        }
    }

    /// Records what is to be recorded now. That goes before moving the band.
    fn follow_takes(&mut self) {
        let takes = lock(&self.board.takes).clone();
        if takes == self.takes {
            return;
        }
        let is_over = takes.is_empty();
        self.takes = takes.clone();
        self.radio.record(takes);
        if !is_over {
            self.radio.switch(true);
            self.left = None;
            return;
        }
        if self.is_empty() {
            self.left = Some(Instant::now());
        }
        // The band goes back to where it was wanted.
        let holder = self.guests.iter().find(|g| Some(g.who) == self.holder);
        if let Some((who, wanted)) = holder.and_then(|g| Some((g.who, g.wanted.clone()?))) {
            self.radio.want(who, &wanted, true);
        }
    }

    /// Does what this guest has said.
    fn follow(&mut self, place: usize, said: Said, allowed: bool) {
        let busy = (self.guests.iter().enumerate())
            .any(|(other, guest)| other != place && guest.desk.is_sending());
        let guest = &mut self.guests[place];
        let allowed = allowed && guest.rights.transmits;
        for message in said.about_sending {
            guest.desk.take(message, self.radio.as_mut(), allowed, busy);
        }
        let who = guest.who;
        let mut wanted = said.wanted;
        if said.takes && guest.rights.tunes && self.holder != Some(guest.who) {
            log::info!("{} moves the band now", guest.name);
            self.holder = Some(guest.who);
            // What was refused before is possible now.
            wanted = wanted.or(guest.wanted.clone());
        }
        if !said.handles.is_empty() {
            let holder = self.guests.iter().find(|g| Some(g.who) == self.holder);
            let rights = self.guests[place].rights;
            let may = match holder {
                _ if !rights.tunes => {
                    Err("Only listening is allowed to you at this station".to_string())
                }
                Some(holder) if holder.who != who => {
                    Err(format!("{} moves the band of this radio", holder.name))
                }
                _ => Ok(()),
            };
            for wishes in said.handles {
                self.radio.handle(
                    who,
                    &wishes,
                    may.clone(),
                    allowed && rights.transmits && !busy,
                );
            }
        }
        let guest = &mut self.guests[place];
        let Some(wanted) = wanted else { return };
        guest.quality = wanted.quality;
        guest.band = wanted.band && guest.is_here;
        guest.bins = match guest.band {
            true => 0,
            false => wanted.bins.min(wanted.quality.picture().0),
        };
        if !guest.encoder.fits(wanted.quality, wanted.mode) {
            guest.encoder = Encoder::new(wanted.quality, wanted.mode);
        }
        let holds = self.holder == Some(guest.who) && self.takes.is_empty();
        let is_first = guest.wanted.is_none();
        // Who has just come begins where the radio is. That is no refusal.
        if !self.radio.want(guest.who, &wanted, holds) && !is_first {
            guest.refused += 1;
        }
        guest.wanted = Some(wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coarser_picture_has_the_same_place_and_strength() {
        let mut view = View {
            center: 145e6,
            sample_rate: 960_000,
            levels: vec![-100.0; 6554],
        };
        view.levels[3277] = -40.0;
        let small = coarser(&view, 1024);
        assert_eq!(small.levels.len(), 819);
        let share = f64::from(small.sample_rate) / 960_000.0;
        assert!((share - 819.0 * 8.0 / 6554.0).abs() < 1e-4);
        let (place, level) = (small.levels.iter().enumerate())
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert!(place == 409, "{place}");
        // An eighth of the power density.
        assert!((level + 49.0).abs() < 0.1, "{level}");
        assert!((small.levels[0] + 100.0).abs() < 0.1);
        assert_eq!(coarser(&view, 8192), view);
    }
}
