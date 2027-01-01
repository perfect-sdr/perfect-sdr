// SPDX-License-Identifier: MPL-2.0

//! A transceiver: it is tuned over its control connection, and its sound comes in through a sound card.
//!
//! The picture of the band is made of the sound. That shows only what passes the filter of the radio, a few kHz beside
//! the frequency, and only in the modes in which a tone lies where the signal is.
//!
//! What it sends goes the other way: sound into the sound card of the radio, which is keyed meanwhile, and Morse code as text to its keyer.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use perfect_sdr_dsp::{AUDIO_RATE, CW_PITCH, Complex32, Mode, Spectrum, Window};
use perfect_sdr_engine::sound_card::{self, Way};
use perfect_sdr_engine::{
    ChannelRecording, Listening, Microphone, Over, ReceiverInfo, SendInfo, SoundTape, Voice,
};
use perfect_sdr_remote::{Order, Quality, State, Steer, View, Wanted, What};
use perfect_sdr_rig::{self as rig, Connection, Keying, Rig, Sweep, Teller};
use rtrb::{Producer, RingBuffer};

use crate::config::Transceiver as Config;
use crate::room::{Heard, Radio, Take, Taken, Who};
use crate::sending::Progress;

/// Of the sound, up to this many Hz are shown.
/// A satellite is followed in steps of this, in Hz. Each one is a command to the transceiver.
const FOLLOWS: f64 = 50.0;
const SHOWN: f64 = sound_card::WIDTH;
const BINS: usize = 8192;
/// Level at S9, relative to full scale like that of other receivers. A transceiver tells nothing else.
const S9: f32 = -50.0;
/// Time until a sound card that is not there is looked for again.
const PAUSE: Duration = Duration::from_secs(5);
/// What it may be tuned to and sends on, in Hz. The radio itself knows better.
const RANGE: (f64, f64) = (30e3, 1.3e9);
/// The radio needs a moment from the key to the full power.
const LEAD: Duration = Duration::from_millis(60);
/// Something is wrong if it does not transmit after this time.
const PATIENCE: Duration = Duration::from_secs(4);

/// The longest way of a wish that was sent before the app knew where the radio is.
const CROSSING: Duration = Duration::from_secs(3);
/// So long the radio may transmit because of one of its controls, such as its antenna tuner.
const TUNING: Duration = Duration::from_secs(20);

/// Gives the sound since the last time, or says that it is over.
type Ears = Box<dyn FnMut() -> Option<Vec<f32>>>;

pub struct Transceiver {
    address: rig::Address,
    keying: Keying,
    rig: Option<Rig>,
    open_ears: Box<dyn Fn() -> Result<Ears, String>>,
    ears: Option<Ears>,
    problem: Option<String>,
    tried: Option<Instant>,
    spectrum: Spectrum,
    wishes: HashMap<Who, Wish>,
    volume_db: f32,
    /// The sound of this turn, and how strong the signal is if the radio tells that.
    now: (Vec<f32>, Option<f32>),
    takes: Vec<Take>,
    /// How far it is tuned beside the frequency of the plan, for a satellite.
    shift: f64,
    /// The first of them is recorded, once the radio is tuned to it.
    tape: Option<SoundTape>,
    tape_problem: Option<String>,
    views: Vec<View>,
    /// The sound card that leads to the radio, empty if there is none, and how loud it plays.
    way_out: (String, f32),
    sending: Option<Sending>,
    tellers: HashMap<Who, Listener>,
    /// Who used the controls last. What the radio did not want to do is for them.
    asker: Option<Who>,
    /// Until then one of its controls may make it transmit.
    loose: Option<Instant>,
    /// Whether the radio was asked for its spectrum, and the newest line of it with its number.
    scope: bool,
    sweep: (u64, Option<Sweep>),
}

/// Who sees the controls.
struct Listener {
    teller: Teller,
    told: Instant,
    /// The last line of the spectrum.
    seen: u64,
    rejected: Option<String>,
}

/// What a guest wanted last.
struct Wish {
    number: u64,
    /// What was asked of the radio for it.
    frequency: f64,
    mode: Mode,
    squelch_db: Option<f32>,
    /// What was wanted before the radio itself was found elsewhere, and when that was seen.
    before: Option<(f64, Mode, Instant)>,
}

enum Phase {
    /// The sound card is being opened.
    Opening,
    /// The radio was asked to transmit.
    Keying,
    /// It transmits the sound.
    Sound,
    /// Its keyer has the text.
    Morse,
}

struct Sending {
    over: Option<Over>,
    /// Gone once there is no more sound.
    sound: Option<Producer<f32>>,
    phase: Phase,
    since: Instant,
    longest: Duration,
}

fn for_radio(mode: Mode) -> rig::Mode {
    match mode {
        Mode::Lsb => rig::Mode::Lsb,
        Mode::Usb => rig::Mode::Usb,
        Mode::Cw => rig::Mode::Cw,
        Mode::Am => rig::Mode::Am,
        Mode::Nfm => rig::Mode::Fm,
        Mode::Wfm => rig::Mode::Wfm,
    }
}

fn for_app(mode: rig::Mode) -> Mode {
    let all = Mode::ALL.into_iter();
    all.clone()
        .find(|m| for_radio(*m) == mode)
        .unwrap_or(Mode::Usb)
}

/// The part of the band that the sound shows: its middle in Hz, and whether low tones are at its upper end.
fn part(frequency: f64, mode: Mode) -> Option<(f64, bool)> {
    let dial = sound_card::dial(frequency, mode, CW_PITCH);
    match dial.way {
        Way::Upper | Way::Lower => Some((dial.center(), dial.way == Way::Lower)),
        // There a tone lies on both sides, or everywhere.
        Way::Am | Way::Fm => None,
    }
}

impl Transceiver {
    pub fn new(config: &Config) -> Self {
        let id = config.sound.clone();
        let open = move || {
            let id = Some(id.as_str()).filter(|id| !id.is_empty());
            let mut microphone = Microphone::open(id)?;
            Ok(Box::new(move || microphone.take()) as Ears)
        };
        let mut new = Self::with(config.address.clone(), Box::new(open), config.volume_db);
        let gain = 10f32.powf(config.send_volume_db / 20.0);
        new.keying = config.keying.clone();
        new.way_out = (config.send_sound.clone(), gain);
        new
    }

    fn with(
        address: rig::Address,
        open_ears: Box<dyn Fn() -> Result<Ears, String>>,
        volume_db: f32,
    ) -> Self {
        Self {
            address,
            keying: Keying::Command,
            rig: None,
            open_ears,
            ears: None,
            problem: None,
            tried: None,
            spectrum: Spectrum::new(AUDIO_RATE, BINS, 6.0, Window::Hann),
            wishes: HashMap::new(),
            volume_db,
            now: Default::default(),
            takes: Vec::new(),
            shift: 0.0,
            tape: None,
            tape_problem: None,
            views: Vec::new(),
            way_out: Default::default(),
            sending: None,
            tellers: HashMap::new(),
            asker: None,
            loose: None,
            scope: false,
            sweep: (0, None),
        }
    }

    /// Runs in each turn, for those who see the controls.
    fn follow_controls(&mut self) {
        let Some(rig) = &self.rig else { return };
        if self.loose.is_some_and(|end| Instant::now() > end) {
            self.loose = None;
            if self.sending.is_none() {
                rig.allow_sending(false);
            }
        }
        // What is being sent needs its own reason.
        if self.sending.is_none()
            && let Some(why) = rig.take_rejected()
            && let Some(listener) = self.asker.and_then(|who| self.tellers.get_mut(&who))
        {
            listener.rejected = Some(why);
        }
        let status = rig.status();
        if status.connection != Connection::Connected {
            // It has to be asked again after a break.
            self.scope = false;
            return;
        }
        let wanted = self.tellers.values().any(|l| l.teller.spectrum);
        if wanted != self.scope && status.portrait.spectrum {
            self.scope = wanted && rig.show_spectrum(true).is_ok();
            if !wanted {
                let _ = rig.show_spectrum(false);
            }
        }
        if let Some(sweep) = rig.take_sweep() {
            self.sweep = (self.sweep.0 + 1, Some(sweep));
        }
    }

    /// Goes on with what is being sent. True once it is finished.
    fn step(&self, now: &mut Sending) -> Result<bool, String> {
        let rig = self.rig.as_ref().ok_or("The transceiver is gone")?;
        let status = rig.status();
        if status.connection != Connection::Connected {
            return Err("The transceiver is gone, so sending has ended".into());
        }
        let sound = now.over.as_ref().map(Over::state).unwrap_or_default();
        if let Some(problem) = sound.problem {
            return Err(problem);
        }
        let waited = now.since.elapsed();
        let next = match now.phase {
            Phase::Opening if sound.ready => {
                rig.key(true, true)?;
                Phase::Keying
            }
            Phase::Opening if waited > PATIENCE => {
                return Err("The sound card of the transceiver does not answer".into());
            }
            Phase::Keying if status.keyed && waited >= LEAD => {
                if let Some(over) = &now.over {
                    over.begin();
                }
                Phase::Sound
            }
            Phase::Keying if waited > PATIENCE => {
                return Err(rig
                    .take_rejected()
                    .unwrap_or("The transceiver does not transmit".into()));
            }
            Phase::Sound if sound.done => return Ok(true),
            Phase::Sound if !status.keyed => {
                return Err(rig
                    .take_rejected()
                    .unwrap_or("The transceiver has stopped transmitting".into()));
            }
            Phase::Morse if status.morse_left == 0 => {
                return rig.take_rejected().map_or(Ok(true), Err);
            }
            Phase::Sound | Phase::Morse if waited > now.longest => {
                return Err("The longest time for a transmission is over".into());
            }
            _ => return Ok(false),
        };
        (now.phase, now.since) = (next, Instant::now());
        Ok(false)
    }

    /// Lets the radio go.
    fn quiet(&mut self) {
        (self.sending, self.loose) = (None, None);
        if let Some(rig) = &self.rig {
            rig.stop_sending();
            rig.allow_sending(false);
        }
    }

    /// Where the radio is tuned, once it has told that.
    fn there(&self) -> Option<(f64, Mode, rig::Status)> {
        let status = self.rig.as_ref()?.status();
        let mode = status.mode.as_ref().and_then(|m| m.like);
        // In a mode that the app does not have it sounds like that all the same.
        let mode = mode.map_or(Mode::Usb, for_app);
        Some((status.frequency?, mode, status))
    }

    /// Records what was heard in this turn, if that is wanted.
    fn tend(&mut self) {
        let Some(take) = self.takes.first() else {
            return;
        };
        let (Some(to), Some((frequency, mode, _)), Some(rig)) =
            (take.channels.first(), self.there(), &self.rig)
        else {
            self.tape_problem = Some("The transceiver does not answer".into());
            return;
        };
        let shift = take.flight.as_ref().map(|f| f.shift(to.frequency));
        if let Some(shift) = shift.filter(|s| (s - self.shift).abs() > FOLLOWS) {
            self.shift = shift;
            rig.set_frequency(to.frequency + shift);
        }
        if self.tape.is_none() {
            self.shift = shift.unwrap_or(0.0);
            rig.set_mode(for_radio(to.mode));
            rig.set_frequency(to.frequency + self.shift);
            self.tape = Some(SoundTape::new(ChannelRecording {
                folder: take.folder.clone(),
                label: take.name.clone(),
                format: take.format,
                only_signals: take.only_signals,
            }));
        }
        // Without a meter the radio has its own squelch, and only silence tells that it is closed.
        let level = self.now.1.unwrap_or_else(|| {
            let power: f32 = self.now.0.iter().map(|x| x * x).sum();
            10.0 * (power / self.now.0.len().max(1) as f32).max(1e-12).log10()
        });
        let to = Listening {
            // The files of a satellite have its own frequency in their names.
            frequency: shift.map_or(frequency, |_| to.frequency),
            shift: 0.0,
            mode,
            squelch_db: to.squelch_db.filter(|_| self.now.1.is_some()),
            processing: Default::default(),
        };
        let used = Some((level, to.squelch_db.is_none_or(|s| level >= s)));
        let gain = 10f32.powf(self.volume_db / 20.0);
        let sound: Vec<f32> = (self.now.0.iter())
            .map(|x| (x * gain).clamp(-1.0, 1.0))
            .collect();
        if let Some(tape) = &mut self.tape {
            self.tape_problem = self.problem.clone();
            if let Err(e) = tape.take(&sound, used, &to) {
                self.tape_problem = Some(e.to_string());
            }
        }
    }

    fn sound(&mut self) -> Vec<f32> {
        if self.rig.is_none() {
            return Vec::new();
        }
        if self.ears.is_none() && self.tried.is_none_or(|t| t.elapsed() > PAUSE) {
            self.tried = Some(Instant::now());
            match (self.open_ears)() {
                Ok(ears) => (self.ears, self.problem) = (Some(ears), None),
                Err(why) => self.problem = Some(format!("The sound of the transceiver: {why}")),
            }
        }
        let Some(ears) = &mut self.ears else {
            return Vec::new();
        };
        match ears() {
            Some(sound) => sound,
            None => {
                self.ears = None;
                Vec::new()
            }
        }
    }
}

impl Radio for Transceiver {
    fn switch(&mut self, on: bool) {
        if on && self.rig.is_none() {
            self.rig = Some(Rig::connect_keyed_by(
                self.address.clone(),
                self.keying.clone(),
            ));
        }
        if !on {
            self.quiet();
            if let Some(rig) = self.rig.take() {
                rig.close();
            }
            (self.ears, self.tried, self.problem) = (None, None, None);
        }
        // Whoever comes finds the radio as it is, and does not move it by coming.
        self.wishes.clear();
        self.tellers.clear();
        (self.asker, self.scope) = (None, false);
        self.now = Default::default();
    }

    fn want(&mut self, who: Who, wanted: &Wanted, holds: bool) -> bool {
        let mut done = true;
        let (mut mode, mut frequency) = (wanted.mode, wanted.frequency);
        let mut before = None;
        if let (Some(last), Some(rig)) = (self.wishes.get(&who), &self.rig) {
            // It was on its way when the app was told where the radio is, and is about something else.
            let crossed = |b: &(f64, Mode, Instant)| {
                (b.0, b.1) == (frequency, mode) && b.2.elapsed() < CROSSING
            };
            if last.before.as_ref().is_some_and(crossed) {
                (frequency, mode) = (last.frequency, last.mode);
                before = last.before;
            }
            if last.mode != mode && holds {
                rig.set_mode(for_radio(mode));
            }
            if last.frequency != frequency && holds {
                rig.set_frequency(frequency);
            }
            // It receives only one frequency, for all.
            done = holds || (last.frequency, last.mode) == (frequency, mode);
        }
        let wish = Wish {
            number: wanted.number,
            frequency,
            mode,
            squelch_db: wanted.squelch_db,
            before,
        };
        self.wishes.insert(who, wish);
        done
    }

    fn forget(&mut self, who: Who) {
        self.wishes.remove(&who);
        self.tellers.remove(&who);
        if self.asker == Some(who) {
            self.asker = None;
            if self.loose.is_some() {
                self.quiet();
            }
        }
    }

    fn handle(&mut self, who: Who, wishes: &str, may: Result<(), String>, may_send: bool) {
        let (Some(rig), Some(listener)) = (&self.rig, self.tellers.get_mut(&who)) else {
            return;
        };
        if may.is_ok() {
            self.asker = Some(who);
            // The antenna tuner needs power, and other controls too.
            if may_send && self.sending.is_none() {
                rig.set_longest(TUNING);
                rig.allow_sending(true);
                self.loose = Some(Instant::now() + TUNING);
            }
        }
        listener.teller.obey(rig, wishes, may);
    }

    fn news(&mut self, who: Who, quality: Quality) -> Option<String> {
        let pause = Duration::from_millis(match quality {
            Quality::Low => 500,
            Quality::Normal => 200,
            Quality::High => 80,
        });
        let status = self.rig.as_ref()?.status();
        let now = Instant::now();
        let listener = self.tellers.entry(who).or_insert_with(|| Listener {
            teller: Teller::default(),
            told: now - pause,
            seen: 0,
            rejected: None,
        });
        if now - listener.told < pause {
            return None;
        }
        listener.told = now;
        let is_new = listener.seen != self.sweep.0;
        listener.seen = self.sweep.0;
        let sweep = self.sweep.1.as_ref().filter(|_| is_new);
        let rejected = listener.rejected.take();
        listener.teller.news(&status, rejected.as_deref(), sweep)
    }

    /// The sound does not have more in it.
    fn show(&mut self, _: usize) {}

    fn state(&mut self, who: Who) -> Option<State> {
        let wish = self.wishes.get(&who)?;
        let (number, frequency, mode) = (wish.number, wish.frequency, wish.mode);
        let status = self.rig.as_ref().map(Rig::status).unwrap_or_default();
        let problem = match status.connection.clone() {
            Connection::Retrying(why) | Connection::Refused(why) => {
                Some(format!("The remote station has no transceiver: {why}"))
            }
            _ => self.problem.clone(),
        };
        let there = self.there().filter(|t| t.2.settled);
        // What the radio says while it is still being tuned is not the answer yet.
        let number = if there.is_some() { number } else { 0 };
        let (frequency, mode) = there.map_or((frequency, mode), |t| (t.0, t.1));
        if number > 0 {
            // Turned at the radio. The next wish is compared with this.
            if let Some(wish) = self.wishes.get_mut(&who) {
                if (wish.frequency, wish.mode) != (frequency, mode) {
                    wish.before = Some((wish.frequency, wish.mode, Instant::now()));
                }
                (wish.frequency, wish.mode) = (frequency, mode);
            }
        }
        let is_there = status.connection == Connection::Connected;
        Some(State {
            number,
            receiver: is_there.then(|| ReceiverInfo {
                name: status.name.unwrap_or("Transceiver".into()),
                gains: Vec::new(),
                gain_count: 0,
                range: RANGE,
                fixed: None,
                bypass: false,
                gain_is_fixed: true,
                rates: Vec::new(),
                is_shared: false,
            }),
            problem,
            frequency,
            center: part(frequency, mode).map_or(frequency, |p| p.0),
            mode,
            sample_rate: SHOWN as u32,
            width: None,
            delivery: 1.0,
            sender: None,
            share: None,
            band: false,
            knocks: Vec::new(),
        })
    }

    fn listen(&mut self) {
        self.follow_controls();
        let sound = self.sound();
        let there = self.there();
        let level = there.as_ref().and_then(|t| t.2.level);
        if let Some((frequency, mode, _)) = there
            && let Some((center, turned)) = part(frequency, mode)
        {
            let signal: Vec<Complex32> = sound.iter().map(|x| Complex32::new(*x, 0.0)).collect();
            let views = &mut self.views;
            self.spectrum.process(&signal, |levels| {
                let count = (SHOWN / f64::from(AUDIO_RATE) * BINS as f64).round() as usize;
                let mut levels = levels[BINS / 2..BINS / 2 + count].to_vec();
                if turned {
                    levels.reverse();
                }
                views.push(View {
                    center,
                    sample_rate: SHOWN as u32,
                    levels,
                });
            });
        }
        self.now = (sound, level.map(|l| S9 + l));
        self.tend();
    }

    fn hear(&mut self, who: Who) -> Heard {
        let (sound, level) = &self.now;
        let squelch = self.wishes.get(&who).and_then(|w| w.squelch_db);
        // A radio without a meter has its own squelch.
        let open = level.is_none_or(|level| squelch.is_none_or(|s| level >= s));
        let gain = match open {
            true => 10f32.powf(self.volume_db / 20.0),
            false => 0.0,
        };
        Heard {
            ago: None,
            sound: sound.iter().map(|x| (x * gain).clamp(-1.0, 1.0)).collect(),
            level_db: level.unwrap_or(-100.0),
            open,
        }
    }

    fn record(&mut self, takes: Vec<Take>) {
        if takes.first() != self.takes.first() {
            (self.tape, self.tape_problem) = (None, None);
        }
        self.takes = takes;
    }

    fn taken(&self) -> Vec<Taken> {
        let how = |(place, take): (usize, &Take)| {
            let (file, files) = self.tape.as_ref().map(SoundTape::made).unwrap_or_default();
            let name = file.as_ref().and_then(|f| f.path.file_name());
            match place {
                0 => Taken {
                    id: take.id,
                    files,
                    growing: name
                        .map(|n| n.to_string_lossy().into())
                        .into_iter()
                        .collect(),
                    hears: file.is_some(),
                    problem: self.tape_problem.clone(),
                    ..Default::default()
                },
                _ => Taken {
                    id: take.id,
                    problem: Some("A transceiver records one thing at a time".into()),
                    ..Default::default()
                },
            }
        };
        self.takes.iter().enumerate().map(how).collect()
    }

    fn width(&self) -> f64 {
        // One frequency at a time.
        0.0
    }

    fn views(&mut self) -> Vec<View> {
        std::mem::take(&mut self.views)
    }

    fn sender(&mut self) -> Option<SendInfo> {
        let status = self.rig.as_ref()?.status();
        let portrait = &status.portrait;
        let speaks = portrait.keys && !self.way_out.0.is_empty();
        let can = status.connection == Connection::Connected && (speaks || portrait.morse);
        can.then(|| SendInfo {
            name: status.name.clone().unwrap_or("Transceiver".into()),
            range: RANGE,
            // Its power is set at the radio.
            power: (0.0, 0.0),
            duplex: false,
        })
    }

    fn send(&mut self, order: &Order) -> Result<(), String> {
        let (frequency, mode, status) = self.there().ok_or("The transceiver is gone")?;
        let rig = self.rig.as_ref().ok_or("The transceiver is gone")?;
        if (frequency - order.steer.frequency).abs() > 1.0 {
            return Err("A transceiver sends only where it receives".into());
        }
        let is_morse = matches!(order.what, What::Morse(..));
        if is_morse != (mode == Mode::Cw) {
            return Err(match is_morse {
                true => "Switch the transceiver to CW for Morse code",
                false => "Choose another mode than CW for that",
            }
            .into());
        }
        let longest = Duration::from_secs_f64(order.longest);
        let mut now = Sending {
            over: None,
            sound: None,
            phase: Phase::Morse,
            since: Instant::now(),
            longest,
        };
        // What it did not want to do before is no reason for this.
        let _ = rig.take_rejected();
        rig.set_longest(longest);
        self.loose = None;
        match &order.what {
            What::Morse(text, style) => {
                if status.portrait.controls.iter().any(|c| c.name == "speed") {
                    rig.set("speed", f64::from(style.speed))?;
                }
                rig.allow_sending(true);
                rig.send_morse(text)?;
            }
            What::Voice | What::Tones => {
                let (card, gain) = &self.way_out;
                if card.is_empty() {
                    return Err("The station has no sound card to the transceiver: send_sound in its settings".into());
                }
                let (sound, input) = RingBuffer::new(AUDIO_RATE as usize);
                rig.allow_sending(true);
                now.over = Some(Over::open(card, Voice::Live(input), *gain));
                (now.sound, now.phase) = (Some(sound), Phase::Opening);
            }
        }
        self.sending = Some(now);
        Ok(())
    }

    fn speak(&mut self, sound: &[f32]) {
        if let Some(way) = self.sending.as_mut().and_then(|s| s.sound.as_mut()) {
            sound.iter().for_each(|x| _ = way.push(*x));
        }
    }

    /// It is tuned like for receiving, and its power is set at the radio.
    fn steer(&mut self, _: &Steer) {}

    fn end(&mut self, at_once: bool) {
        match &mut self.sending {
            Some(now) if !at_once && now.over.is_some() => now.sound = None,
            _ => self.quiet(),
        }
    }

    fn sent(&mut self) -> Option<Progress> {
        let mut now = self.sending.take()?;
        let step = self.step(&mut now);
        let on_air = matches!(now.phase, Phase::Sound | Phase::Morse);
        let seconds = match on_air {
            true => now.since.elapsed().as_secs_f64(),
            false => 0.0,
        };
        let is_morse = matches!(now.phase, Phase::Morse);
        let over = match step {
            Ok(false) => {
                self.sending = Some(now);
                None
            }
            // The keyer may still be at the last letter.
            Ok(true) if is_morse => Some(Ok(())),
            Ok(true) => {
                self.quiet();
                Some(Ok(()))
            }
            Err(e) => {
                self.quiet();
                Some(Err(e))
            }
        };
        Some(Progress {
            seconds,
            on_air,
            over,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use perfect_sdr_dsp::Processing;
    use perfect_sdr_engine::{Gain, Quality};

    use super::*;

    /// A rigctld whose radio can be turned by hand too: frequency and mode.
    fn radio() -> (rig::Address, Arc<Mutex<(f64, String)>>) {
        let (address, radio, _) = sending_radio();
        (address, radio)
    }

    type Said = Arc<Mutex<Vec<String>>>;

    /// The same one, and what it was told about sending.
    fn sending_radio() -> (rig::Address, Arc<Mutex<(f64, String)>>, Said) {
        let said = Said::default();
        let (told, mut keyed) = (said.clone(), "0".to_string());
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = rig::Address::Rigctld(server.local_addr().unwrap().to_string());
        let radio = Arc::new(Mutex::new((7_100_000.0, "LSB".to_string())));
        let shared = radio.clone();
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let Ok(line) = line else { break };
                let mut radio = shared.lock().unwrap();
                let words: Vec<&str> = line.split(' ').collect();
                let answer = match words.as_slice() {
                    ["f"] => format!("{}\n", radio.0),
                    ["m"] => format!("{}\n2400\n", radio.1),
                    ["l", "STRENGTH"] => "-12\n".into(),
                    ["F", hz] => {
                        radio.0 = hz.parse().unwrap();
                        "RPRT 0\n".into()
                    }
                    ["M", mode, _] => {
                        radio.1 = mode.to_string();
                        "RPRT 0\n".into()
                    }
                    ["L", "?"] => "KEYSPD\nRPRT 0\n".into(),
                    ["l", "KEYSPD"] => "20\n".into(),
                    ["t"] => format!("{keyed}\n"),
                    ["T", on] => {
                        keyed = if *on == "0" { "0" } else { "1" }.into();
                        told.lock().unwrap().push(format!("T {keyed}"));
                        "RPRT 0\n".into()
                    }
                    ["b", ..] | ["L", "KEYSPD", _] => {
                        told.lock().unwrap().push(line.clone());
                        "RPRT 0\n".into()
                    }
                    _ => "RPRT -1\n".into(),
                };
                if stream.write_all(answer.as_bytes()).is_err() {
                    break;
                }
            }
        });
        (address, radio, said)
    }

    /// Whistles at this many Hz, one block for each time it is asked.
    fn whistle(hz: f32) -> Box<dyn Fn() -> Result<Ears, String>> {
        Box::new(move || {
            let mut at = 0.0f32;
            Ok(Box::new(move || {
                let next = |_| {
                    at = (at + hz / AUDIO_RATE as f32).fract();
                    (at * std::f32::consts::TAU).sin() * 0.1
                };
                Some((0..960).map(next).collect())
            }))
        })
    }

    fn wanted(number: u64, frequency: f64, mode: Mode) -> Wanted {
        Wanted {
            number,
            frequency,
            center: frequency,
            mode,
            gain: Gain::Auto,
            squelch_db: None,
            processing: Processing::default(),
            correction_ppm: 0.0,
            sample_rate: 2_400_000,
            adapt: true,
            bins: 8192,
            window: Window::Hann,
            quality: Quality::Normal,
            band: false,
        }
    }

    fn wait(radio: &mut Transceiver, what: &str, done: impl Fn(&State) -> bool) -> State {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let state = radio.state(1).unwrap();
            if done(&state) {
                return state;
            }
            assert!(Instant::now() < end, "{what}: {state:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn coming_moves_nothing_and_both_can_tune() {
        let (address, there) = radio();
        let mut radio = Transceiver::with(address, whistle(1000.0), 0.0);
        radio.switch(true);
        assert_eq!(radio.state(1), None);
        radio.want(1, &wanted(1, 145.5e6, Mode::Nfm), true);
        let state = wait(&mut radio, "the start", |s| s.number == 1);
        assert_eq!((state.frequency, state.mode), (7.1e6, Mode::Lsb));
        assert_eq!(state.receiver.unwrap().name, "Transceiver");
        assert_eq!(there.lock().unwrap().0, 7.1e6);
        // Another wish for the squelch or so was on its way before the app knew.
        radio.want(1, &wanted(2, 145.5e6, Mode::Nfm), true);
        let state = wait(&mut radio, "the second wish", |s| s.number == 2);
        assert_eq!((state.frequency, state.mode), (7.1e6, Mode::Lsb));

        radio.want(1, &wanted(3, 14.2e6, Mode::Usb), true);
        let state = wait(&mut radio, "tuned by the app", |s| s.number == 3);
        assert_eq!((state.frequency, state.mode), (14.2e6, Mode::Usb));
        assert_eq!(*there.lock().unwrap(), (14.2e6, "USB".into()));

        there.lock().unwrap().0 = 14.21e6;
        let state = wait(&mut radio, "tuned by hand", |s| s.frequency == 14.21e6);
        assert_eq!(state.number, 3, "the app learns that it was not its wish");
        // The app has taken it over and wants something else. That does not tune.
        let mut other = wanted(4, 14.21e6, Mode::Usb);
        other.squelch_db = Some(-70.0);
        radio.want(1, &other, true);
        wait(&mut radio, "the squelch", |s| s.number == 4);
        assert_eq!(there.lock().unwrap().0, 14.21e6);

        // Another device hears the same and does not turn it.
        assert!(radio.want(2, &wanted(1, 145.5e6, Mode::Nfm), false));
        assert!(!radio.want(2, &wanted(2, 145.6e6, Mode::Nfm), false));
        let state = radio.state(2).unwrap();
        assert_eq!((state.number, state.frequency), (2, 14.21e6));
        radio.listen();
        assert_eq!(radio.hear(1).sound.len(), radio.hear(2).sound.len());

        // The next app finds it as it is.
        radio.switch(true);
        radio.want(1, &wanted(1, 145.5e6, Mode::Nfm), true);
        let state = wait(&mut radio, "the next app", |s| s.number == 1);
        assert_eq!(state.frequency, 14.21e6);
        radio.switch(false);
        radio.listen();
        assert!(radio.hear(1).sound.is_empty());
    }

    fn order(what: What, mode: Mode) -> Order {
        Order {
            number: 1,
            what,
            mode,
            width: 2700.0,
            steer: Steer {
                frequency: 7.1e6,
                power_db: 0.0,
            },
            longest: 60.0,
        }
    }

    fn until(radio: &mut Transceiver, what: &str, done: impl Fn(&Progress) -> bool) -> Progress {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let progress = radio.sent().expect(what);
            if done(&progress) {
                return progress;
            }
            assert!(Instant::now() < end, "{what}: {progress:?}");
            radio.speak(&[0.1; 240]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn ready(mode: &str) -> (Transceiver, Said) {
        perfect_sdr_engine::use_no_devices();
        let (address, there, said) = sending_radio();
        there.lock().unwrap().1 = mode.into();
        let mut radio = Transceiver::with(address, whistle(1000.0), 0.0);
        radio.way_out = ("to the radio".into(), 1.0);
        radio.switch(true);
        radio.want(1, &wanted(1, 7.1e6, Mode::Lsb), true);
        wait(&mut radio, "the start", |s| s.number == 1);
        let end = Instant::now() + Duration::from_secs(8);
        while radio.sender().is_none() {
            assert!(Instant::now() < end, "it cannot send");
            std::thread::sleep(Duration::from_millis(5));
        }
        (radio, said)
    }

    #[test]
    fn its_controls_are_used_from_afar() {
        let (mut radio, said) = ready("LSB");
        let (rig, mut far) = Rig::far();
        let (other, mut watcher) = Rig::far();
        let mut wait =
            |radio: &mut Transceiver, what: &str, done: &dyn Fn(&rig::Status) -> bool| {
                let end = Instant::now() + Duration::from_secs(8);
                while !done(&rig.status()) {
                    assert!(Instant::now() < end, "{what}: {:?}", rig.status());
                    radio.listen();
                    if let Some(wishes) = far.wishes() {
                        radio.handle(1, &wishes, Ok(()), false);
                    }
                    if let Some(news) = radio.news(1, Quality::High) {
                        far.hear(&news);
                    }
                    if let Some(news) = radio.news(2, Quality::Low) {
                        watcher.hear(&news);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
        // The controls are read one after the other.
        wait(&mut radio, "the start", &|s| {
            s.settled && s.values.contains_key("speed")
        });
        assert_eq!(rig.status().frequency, Some(7.1e6));
        assert_eq!(rig.status().values["speed"], 20.0);
        rig.set("speed", 25.0).unwrap();
        rig.set_frequency(7.05e6);
        wait(&mut radio, "tuned", &|s| {
            s.settled && s.frequency == Some(7.05e6)
        });
        assert!(said.lock().unwrap().contains(&"L KEYSPD 25".to_string()));

        // Whoever does not hold the radio sees it and changes nothing.
        other.set_frequency(7.2e6);
        let wishes = watcher.wishes().unwrap();
        radio.handle(2, &wishes, Err("Somebody moves it".into()), true);
        std::thread::sleep(Duration::from_millis(600));
        watcher.hear(&radio.news(2, Quality::Low).unwrap());
        assert_eq!(other.take_rejected().unwrap(), "Somebody moves it");
        assert_eq!(other.status().frequency, Some(7.05e6));
        assert!(!said.lock().unwrap().iter().any(|s| s.starts_with('T')));
    }

    #[test]
    fn the_radio_is_keyed_while_somebody_speaks() {
        let (mut radio, said) = ready("LSB");
        assert!(said.lock().unwrap().is_empty());
        for wrong in [
            Order {
                steer: Steer {
                    frequency: 7.2e6,
                    power_db: 0.0,
                },
                ..order(What::Voice, Mode::Lsb)
            },
            order(What::Morse("E".into(), 20.0.into()), Mode::Cw),
        ] {
            assert!(radio.send(&wrong).is_err());
        }
        radio.send(&order(What::Voice, Mode::Lsb)).unwrap();
        until(&mut radio, "keyed", |p| p.on_air && p.seconds > 0.2);
        assert_eq!(*said.lock().unwrap(), ["T 1"]);
        radio.end(false);
        let end = until(&mut radio, "the end", |p| p.over.is_some());
        assert_eq!(end.over, Some(Ok(())));
        let let_go = |said: &Said| {
            let end = Instant::now() + Duration::from_secs(4);
            while said.lock().unwrap().last().is_none_or(|s| s != "T 0") {
                assert!(Instant::now() < end, "{said:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let_go(&said);

        // At once, while it is on.
        said.lock().unwrap().clear();
        radio.send(&order(What::Tones, Mode::Lsb)).unwrap();
        until(&mut radio, "keyed again", |p| p.on_air);
        radio.end(true);
        assert_eq!(radio.sent(), None);
        let_go(&said);

        radio.way_out.0.clear();
        let refused = radio.send(&order(What::Voice, Mode::Lsb)).unwrap_err();
        assert!(refused.contains("send_sound"), "{refused}");
    }

    #[test]
    fn its_keyer_sends_the_text() {
        let (mut radio, said) = ready("CW");
        assert!(radio.send(&order(What::Voice, Mode::Cw)).is_err());
        let text = What::Morse("CQ".into(), 25.0.into());
        radio.send(&order(text, Mode::Cw)).unwrap();
        let end = until(&mut radio, "the end", |p| p.over.is_some());
        assert_eq!(end.over, Some(Ok(())));
        let said = said.lock().unwrap().join("|");
        assert!(said.contains("KEYSPD 25") && said.contains("CQ"), "{said}");
    }

    #[test]
    fn a_tone_is_shown_where_the_signal_is() {
        for (name, mode, expected) in [
            ("USB", Mode::Usb, 7_101_000.0),
            ("LSB", Mode::Lsb, 7_099_000.0),
            ("CW", Mode::Cw, 7_100_300.0),
        ] {
            let (address, there) = radio();
            there.lock().unwrap().1 = name.into();
            let mut radio = Transceiver::with(address, whistle(1000.0), 20.0);
            radio.switch(true);
            radio.want(1, &wanted(1, 7.1e6, mode), true);
            let state = wait(&mut radio, "the start", |s| s.number == 1);
            let mut views = Vec::new();
            for _ in 0..60 {
                radio.listen();
                let heard = radio.hear(1);
                assert_eq!((heard.level_db, heard.open), (S9 - 12.0, true));
                let most = heard.sound.iter().fold(0.0f32, |m, x| m.max(*x));
                assert!((0.95..=1.0).contains(&most), "20 dB louder: {most}");
                views.extend(radio.views());
            }
            assert!(views.len() > 3, "{}", views.len());
            let view = &views[2];
            assert_eq!(view.center, state.center);
            let all = view.levels.iter().enumerate();
            let (place, _) = all.max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
            let step = SHOWN / view.levels.len() as f64;
            let hz = view.center - SHOWN / 2.0 + place as f64 * step;
            assert!((hz - expected).abs() < 12.0, "{name}: {hz}");
        }
    }

    #[test]
    fn a_closed_squelch_is_silent_and_a_missing_sound_card_is_told() {
        let (address, _) = radio();
        let mut quiet = Transceiver::with(address, whistle(1000.0), 0.0);
        quiet.switch(true);
        let mut wish = wanted(1, 7.1e6, Mode::Lsb);
        wish.squelch_db = Some(-40.0);
        quiet.want(1, &wish, true);
        wait(&mut quiet, "the start", |s| s.number == 1);
        quiet.listen();
        let heard = quiet.hear(1);
        assert!(!heard.open && heard.sound.iter().all(|x| *x == 0.0));

        let (address, _) = radio();
        let nothing = Box::new(|| Err("There is no microphone".to_string()));
        let mut deaf = Transceiver::with(address, nothing, 0.0);
        deaf.switch(true);
        deaf.want(1, &wanted(1, 7.1e6, Mode::Lsb), true);
        deaf.listen();
        let state = wait(&mut deaf, "the start", |s| s.number == 1);
        assert!(state.problem.unwrap().contains("no microphone"));
    }
}
