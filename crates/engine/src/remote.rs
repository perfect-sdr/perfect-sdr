// SPDX-License-Identifier: MPL-2.0

//! A radio at a station somewhere else. The station receives, and this side only shows and plays what it sends.
//!
//! What was chosen here goes to the station as a whole, with a number. The station tells how the radio really is, and
//! the last number it has done. Until it has done the newest one, its answer is about the past and does not count.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::Mode;
use perfect_sdr_remote::{
    About, Band, Decoder, Knock, Line, Link, Message, Mouth, Move, Quality, RadioName, Rights,
    Rotator, Sender, Share, State, View, Wanted, Way, dial_by, divide,
};
use perfect_sdr_rotor::{Connection as RotorConnection, Status as RotorStatus};

use crate::history::value;
use crate::pictures::Order;
use crate::transmit::Far;
use crate::{
    Aerial, Command, Connection, Engine, Event, SAMPLE_RATES, SPECTRUM_QUEUE, SpectrumFrame,
    Worker, lock,
};

/// Time until a lost connection is tried again.
const PAUSE: Duration = Duration::from_secs(2);

/// What is needed to use a remote station.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub password: String,
    pub quality: Quality,
    /// What the station calls this device.
    pub name: String,
    pub way: Option<OtherWay>,
    /// The station runs on this computer, so that all of the band can come over, not only sound and pictures.
    pub is_here: bool,
}

/// What a station has told about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StationInfo {
    pub name: String,
    pub version: String,
    /// Which of its radios this is, as it stands in addresses.
    pub radio: String,
    /// All it has. Older stations have one and do not say it.
    pub radios: Vec<RadioName>,
    pub share: Option<Share>,
    /// New devices that wait for the owner to let them in. Only the owner is told.
    pub knocks: Vec<Knock>,
    /// Whom the password belongs to, empty for the owner, and what they may do.
    pub user: String,
    pub rights: Rights,
    /// What the owner says to everybody.
    pub welcome: String,
    pub carries: Carries,
}

/// How well the line to a station carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Carries {
    /// Time to the station and back. Older ones do not say it.
    pub delay: Option<Duration>,
    /// Bytes in a second that come in and go out.
    pub heard: f64,
    pub said: f64,
    /// Sound and pictures that this side left out because the network was too slow.
    pub dropped: u64,
}

/// The way for the controls of a transceiver at a station, in the words of `crates/rig`. Whoever uses them takes what has
/// come and says what is wanted.
#[derive(Default)]
pub(crate) struct Controls {
    mouth: Option<Mouth>,
    /// Goes up with each end of a line.
    line: u64,
    news: Vec<String>,
}

impl Controls {
    pub fn take_news(&mut self) -> (u64, Vec<String>) {
        (self.line, std::mem::take(&mut self.news))
    }

    pub fn say(&self, wishes: String) {
        if let Some(mouth) = &self.mouth {
            mouth.say(Message::Handle(wishes));
        }
    }

    pub(crate) fn end(&mut self) {
        self.mouth = None;
        self.news.clear();
        self.line += 1;
    }
}

/// More would only be there if nobody takes them.
const MOST_NEWS: usize = 2_000;

/// Another way to a station than the usual one, see `dial_by` in `crates/remote`.
#[derive(Clone)]
pub struct OtherWay(pub Arc<Way>);

impl std::fmt::Debug for OtherWay {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("OtherWay")
    }
}

impl PartialEq for OtherWay {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(crate) enum Heard {
    /// The door has opened.
    Open(Mouth),
    /// Sound that was made large again, the level and whether the squelch is open.
    Sound(Vec<f32>, f32, bool),
    About(About),
    State(Box<State>),
    View(View),
    Band(Band),
    Rotator(Option<Box<Rotator>>),
    Rig(String),
}

/// What was said to the station, and what it was asked for by hand.
#[derive(Default)]
pub(crate) struct Talk {
    mouth: Option<Mouth>,
    said: Option<Wanted>,
    /// An interface repeats what it wants all the time. That must not undo what was turned at the station.
    frequency: Option<f64>,
    mode: Option<Mode>,
    /// What the line had carried at this moment.
    carried: Option<(Instant, Line)>,
    /// The station offers all of the band.
    band: bool,
}

/// The antenna at the station.
#[derive(Default)]
pub(crate) struct Mast {
    /// Gone while the line is broken. What is asked for then is never made up for.
    mouth: Option<Mouth>,
    /// Stays without a position while the line is broken, because it is most likely back soon.
    rotator: Option<Rotator>,
    /// Whether the station has said something about it since the line is open.
    heard: bool,
    number: u64,
    refusal: Option<String>,
}

impl Mast {
    fn open(&mut self, mouth: Mouth) {
        (self.mouth, self.heard) = (Some(mouth), false);
    }

    pub fn lose(&mut self, reason: &str) {
        self.mouth = None;
        if let Some(rotator) = &mut self.rotator {
            rotator.status = RotorStatus {
                connection: RotorConnection::Retrying(reason.into()),
                ..Default::default()
            };
            rotator.refused = None;
        }
    }

    fn is(&mut self, rotator: Option<Rotator>) {
        self.heard = true;
        let refused = |r: &Option<Rotator>| r.as_ref().and_then(|r| r.refused.clone());
        let news = refused(&rotator).filter(|r| refused(&self.rotator).as_ref() != Some(r));
        self.rotator = rotator;
        if let Some((_, why)) = news {
            self.refusal = Some(why);
        }
    }

    fn tell(&mut self, what: Move) -> Result<(), String> {
        let rotator = self
            .rotator
            .as_ref()
            .ok_or("The remote station has no rotator")?;
        let there = rotator.status.connection == RotorConnection::Connected;
        let mouth = self.mouth.as_ref().filter(|m| there && !m.is_dead());
        let mouth = mouth.ok_or("The rotator is not connected")?;
        if !rotator.may_turn {
            return Err("Turning the antenna has to be allowed at the remote station first".into());
        }
        if let Move::Turn { azimuth, elevation } = what {
            // The station looks at this too, but here it can be said at once.
            let from = rotator.status.position.or(rotator.status.target);
            rotator.limits.aim(azimuth, elevation, from)?;
        }
        self.number += 1;
        mouth.say(Message::Move(self.number, what));
        Ok(())
    }
}

impl Engine {
    /// The rotator at the remote station, if there is one. While the line is broken it is not connected.
    pub fn station_rotor(&self) -> Option<Rotator> {
        lock(&self.shared.mast).rotator.clone()
    }

    /// Moves the antenna at the remote station. Says at once why it cannot be, as far as that is known here; for the rest see
    /// [`Self::take_rotor_refusal`].
    pub fn tell_station_rotor(&self, what: Move) -> Result<(), String> {
        lock(&self.shared.mast).tell(what)
    }

    /// Why the station did not do what it was told since the last call.
    pub fn take_rotor_refusal(&self) -> Option<String> {
        lock(&self.shared.mast).refusal.take()
    }
}

/// Keeps the line open until `stop` is set, like `receive` does for a radio.
pub(crate) fn follow(
    address: &str,
    access: &Mutex<Access>,
    events: &SyncSender<Event>,
    stop: &AtomicBool,
    again: &AtomicBool,
) {
    // The station knows by it who comes back after the line was broken.
    let device = this_device();
    while !stop.load(Relaxed) {
        let known = lock(access).clone();
        let way = known.way.as_ref().map(|way| &*way.0);
        let about = About {
            name: known.name.clone(),
            radio: divide(address).1.into(),
            device,
            shares: true,
            ..Default::default()
        };
        let (error, useful) = match dial_by(address, &known.password, about, way) {
            Ok((link, about)) => {
                let _ = events.send(Event::Remote(Heard::About(about)));
                listen(link, events, stop)
            }
            Err(e) => (e.to_string(), e.kind() != io::ErrorKind::PermissionDenied),
        };
        let goes_on = useful && again.load(Relaxed);
        if stop.load(Relaxed) || events.send(Event::Lost(error, goes_on)).is_err() || !goes_on {
            return;
        }
        let end = Instant::now() + PAUSE;
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
            if stop.load(Relaxed) {
                return;
            }
        }
    }
}

/// A number that no other line has.
fn this_device() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // Each of these begins with other random numbers.
    let random = std::hash::RandomState::new().build_hasher().finish();
    // It has to survive in programs that know numbers only as floating point.
    random >> 12 | 1
}

/// Passes on what the station says until the line ends. Returns why, and whether it is worth to come again.
fn listen(mut link: Link, events: &SyncSender<Event>, stop: &AtomicBool) -> (String, bool) {
    let mut decoder = Decoder::default();
    if events
        .send(Event::Remote(Heard::Open(link.mouth())))
        .is_err()
    {
        return (String::new(), false);
    }
    loop {
        let heard = match link.hear() {
            Ok(Message::Sound(report)) => {
                let mut sound = Vec::new();
                decoder.decode(&report.wave, &mut sound);
                Heard::Sound(sound, report.level_db, report.open)
            }
            Ok(Message::View(view)) => Heard::View(view),
            Ok(Message::Band(band)) => Heard::Band(band),
            Ok(Message::Rig(news)) => Heard::Rig(news),
            Ok(Message::About(about)) => Heard::About(about),
            Ok(Message::State(state)) => Heard::State(state),
            Ok(Message::Rotator(rotator)) => Heard::Rotator(rotator.map(Box::new)),
            Ok(Message::Goodbye(why)) => return (why, false),
            Ok(_) => continue,
            Err(e) => return (e.to_string(), true),
        };
        if stop.load(Relaxed) || events.send(Event::Remote(heard)).is_err() {
            return (String::new(), false);
        }
    }
}

impl Talk {
    /// Whether this is only repeated by the interface.
    pub fn is_repeated(&mut self, command: &Command) -> bool {
        if self.mouth.is_none() {
            return false;
        }
        match command {
            Command::Frequency(hz) => self.frequency.replace(*hz) == Some(*hz),
            Command::Mode(mode) => self.mode.replace(*mode) == Some(*mode),
            _ => false,
        }
    }

    pub fn close(&self) {
        if let Some(mouth) = &self.mouth {
            mouth.close();
        }
    }
}

impl Worker {
    /// Whether all of the band comes from the station. Then it is used like that of a radio on this device.
    pub(crate) fn has_the_band(&self) -> bool {
        let said = self
            .session
            .as_ref()
            .and_then(|s| s.talk.as_ref()?.said.as_ref());
        said.is_some_and(|said| said.band)
    }

    /// Tells the station what is wanted if that is new.
    pub(crate) fn ask_station(&mut self) {
        let (quality, is_here) = {
            let access = lock(&self.access);
            (access.quality, access.is_here)
        };
        let Some(talk) = self.session.as_mut().and_then(|s| s.talk.as_mut()) else {
            return;
        };
        let Some(mouth) = &talk.mouth else {
            return;
        };
        let s = &self.settings;
        // Before anything was chosen the station may take what it can.
        let (sample_rate, adapt) = match self.wanted {
            (0, _) => (SAMPLE_RATES[SAMPLE_RATES.len() - 1], true),
            wanted => wanted,
        };
        let mut wanted = Wanted {
            number: talk.said.as_ref().map_or(0, |w| w.number),
            frequency: s.frequency,
            center: s.center,
            mode: s.mode,
            gain: s.gain,
            squelch_db: s.squelch_db,
            processing: s.processing,
            correction_ppm: s.correction_ppm,
            sample_rate,
            adapt,
            bins: s.bins,
            window: s.window,
            quality,
            band: is_here && talk.band,
        };
        if talk.said.as_ref() != Some(&wanted) {
            wanted.number += 1;
            mouth.say(Message::Wanted(wanted.clone()));
            talk.said = Some(wanted);
        }
    }

    pub(crate) fn take_band(&self) {
        let talk = self.session.as_ref().and_then(|s| s.talk.as_ref());
        if let Some(mouth) = talk.and_then(|t| t.mouth.as_ref()) {
            mouth.say(Message::Take);
        }
    }

    pub(crate) fn admit(&self, id: u64, allowed: bool) {
        let talk = self.session.as_ref().and_then(|s| s.talk.as_ref());
        if let Some(mouth) = talk.and_then(|t| t.mouth.as_ref()) {
            mouth.say(Message::Admit(id, allowed));
        }
    }

    pub(crate) fn heard_from_station(&mut self, heard: Heard) {
        match heard {
            Heard::Open(mouth) => {
                lock(&self.shared.mast).open(mouth.clone());
                let mut controls = lock(&self.shared.controls);
                controls.end();
                controls.mouth = Some(mouth.clone());
                drop(controls);
                if let Some(session) = &mut self.session {
                    session.talk = Some(Talk {
                        mouth: Some(mouth),
                        ..Default::default()
                    });
                }
                self.ask_station();
            }
            Heard::About(about) => {
                let mut status = lock(&self.shared.status);
                let old = status.station.take().unwrap_or_default();
                status.station = Some(StationInfo {
                    name: about.name,
                    version: about.version,
                    radio: about.radio,
                    radios: about.radios,
                    share: old.share,
                    knocks: old.knocks,
                    carries: old.carries,
                    user: about.user,
                    rights: about.rights,
                    welcome: about.welcome,
                });
            }
            Heard::Rig(news) => {
                let mut controls = lock(&self.shared.controls);
                if controls.news.len() < MOST_NEWS {
                    controls.news.push(news);
                }
            }
            Heard::State(state) => {
                let mut mast = lock(&self.shared.mast);
                if !mast.heard {
                    // An older station than the one that was there before.
                    mast.is(None);
                }
                drop(mast);
                self.station_is(*state);
            }
            Heard::Rotator(rotator) => lock(&self.shared.mast).is(rotator.map(|r| *r)),
            // The last ones before the band.
            Heard::Sound(..) | Heard::View(_) if self.has_the_band() => {}
            Heard::Band(band) => self.band_from_station(band),
            Heard::Sound(sound, level_db, open) => self.play_from_station(sound, level_db, open),
            Heard::View(view) => {
                let mut queue = lock(&self.shared.spectra);
                if queue.len() == SPECTRUM_QUEUE {
                    queue.pop_front();
                }
                queue.push_back(SpectrumFrame {
                    center: view.center,
                    sample_rate: view.sample_rate,
                    levels: view.levels,
                });
            }
        }
    }

    fn band_from_station(&mut self, mut band: Band) {
        let is_new = |settings: &crate::Settings| {
            settings.sample_rate == band.sample_rate && (settings.center - band.center).abs() < 1.0
        };
        // What comes from before a move of the band is about other frequencies.
        if self.has_the_band() && is_new(&self.settings) {
            self.samples(&mut band.samples);
        }
    }

    fn station_is(&mut self, state: State) {
        let before = self.settings.clone();
        if let Some(talk) = self.session.as_mut().and_then(|s| s.talk.as_mut()) {
            talk.band = state.band;
        }
        self.measure_line();
        let Some(said) = self
            .session
            .as_mut()
            .and_then(|s| s.talk.as_mut()?.said.as_mut())
        else {
            return;
        };
        let settings = &mut self.settings;
        let mut turned = false;
        if said.number == state.number {
            turned = settings.frequency != state.frequency || settings.mode != state.mode;
            settings.frequency = state.frequency;
            settings.center = state.center;
            settings.mode = state.mode;
            settings.sample_rate = state.sample_rate;
            settings.width = state.width;
            // This is no wish of this side.
            (said.frequency, said.center, said.mode) = (state.frequency, state.center, state.mode);
        }
        let mut status = lock(&self.shared.status);
        status.settings = settings.clone();
        status.turned += u64::from(turned);
        status.delivery = state.delivery;
        if let Some(station) = &mut status.station {
            station.share = state.share;
            station.knocks = state.knocks;
        }
        let has_radio = state.receiver.is_some();
        if has_radio {
            // Everywhere it can be told from a radio of this device.
            status.receiver = state.receiver.map(|mut r| {
                r.name += ", remote";
                r
            });
        }
        drop(status);
        if self.settings != before {
            self.apply(&before);
            self.look_out();
        }
        // It may have offered the band just now.
        self.ask_station();
        let sender = state
            .sender
            .filter(|_| has_radio && state.problem.is_none());
        self.set_connection(match state.problem {
            Some(problem) => Connection::Retrying(problem),
            None if has_radio => Connection::Connected,
            None => Connection::Connecting,
        });
        self.station_sends_with(sender);
    }

    /// How much the line has carried since the last second.
    fn measure_line(&mut self) {
        let Some(talk) = self.session.as_mut().and_then(|s| s.talk.as_mut()) else {
            return;
        };
        let Some(line) = talk.mouth.as_ref().map(Mouth::line) else {
            return;
        };
        let (since, before) = *talk.carried.get_or_insert((Instant::now(), line));
        let seconds = since.elapsed().as_secs_f64();
        let mut status = lock(&self.shared.status);
        let Some(station) = &mut status.station else {
            return;
        };
        (station.carries.delay, station.carries.dropped) = (line.delay, line.dropped);
        if seconds >= 1.0 {
            station.carries.heard = (line.heard - before.heard) as f64 / seconds;
            station.carries.said = (line.said - before.said) as f64 / seconds;
            talk.carried = Some((Instant::now(), line));
        }
    }

    /// Keeps the same aerial while the station is there, because something may be sent with it.
    fn station_sends_with(&mut self, sender: Option<Sender>) {
        let mouth = self
            .session
            .as_ref()
            .and_then(|s| s.talk.as_ref()?.mouth.clone());
        let mut aerial = lock(&self.shared.aerial);
        *aerial = match (sender, mouth, aerial.take()) {
            (Some(sender), _, Some(aerial)) => {
                if let Some(far) = aerial.far() {
                    far.tell(sender);
                }
                Some(aerial)
            }
            (Some(sender), Some(mouth), None) => Some(Aerial::of_station(Far::new(mouth, sender))),
            _ => None,
        };
    }

    fn play_from_station(&mut self, sound: Vec<f32>, level_db: f32, open: bool) {
        let volume = self.settings.volume * self.settings.volume;
        for sample in &sound {
            let _ = self.audio.push((sample * volume).clamp(-1.0, 1.0));
        }
        crate::show_heard(&mut self.heard, &self.shared, &sound);
        if let Some(file) = self.sound_file.as_mut().filter(|_| self.only_open) {
            file.follow(open);
        }
        if let Some(file) = &mut self.sound_file
            && let Err(e) = file.push(sound.iter().map(|x| value(*x)).collect())
        {
            self.sound_file = None;
            self.record_failed(&e);
        }
        let mut status = lock(&self.shared.status);
        (status.level_db, status.squelch_open) = (level_db, open);
        drop(status);
        self.show_files();
        let (frequency, mode) = (self.settings.frequency, self.settings.mode);
        match mode {
            Mode::Cw => {
                let order = crate::telegraph::Order::Sound(sound, frequency);
                self.telegraph.give(order);
            }
            // Another channel than the one that is heard does not arrive here.
            _ if self.picture_channel.is_none() => {
                self.television.give(Order::Sound(sound, frequency));
            }
            _ => {}
        }
    }

    /// What needs the raw signal, which stays at the station.
    pub(crate) fn leave_out_the_signal(&mut self) {
        if self.signal_folder.take().is_some() {
            let why = "The raw signal stays at the remote station. Record the sound instead";
            self.record_failed(&io::Error::other(why));
        }
        self.examiner = None;
        self.lookout = None;
    }
}
