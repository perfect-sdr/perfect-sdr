// SPDX-License-Identifier: MPL-2.0

//! A receiver that the app would work with itself if it were there: a stick on USB or a server on the network.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_dsp::digital::Station;
use perfect_sdr_engine::{
    Channel, ChannelRecording, Connection, Engine, Listening, Message, MorseReader, SAMPLE_RATES,
    SendInfo, SendPlan, Settings, SoundFeed, Tap, Transmission, Way, Window, center_for,
    is_received,
};
use perfect_sdr_remote::{Band, MOST_SAMPLES, Order, State, Steer, View, Wanted, What};

use crate::room::{Heard, Radio, Take, Taken, Who};
use crate::sending::Progress;

/// So many samples the radio stays ahead of the network.
const RESERVE: usize = AUDIO_RATE as usize / 5;

/// What one guest listens to.
struct Ear {
    channel: Channel,
    to: Listening,
    /// Of the last wish.
    number: u64,
    /// The number of the wish about the band that came with it, if this guest may move that.
    asked: Option<u64>,
}

/// After a problem, such as a disk that was away for a moment, a recording is tried again.
const AGAIN: Duration = Duration::from_secs(20);

/// A channel that is recorded, or why it is not for a while.
enum Track {
    Runs(Channel),
    Failed(String, Instant),
}

/// A satellite is followed in steps of this, in Hz.
const FOLLOWS: f64 = 5.0;

/// What is recorded, and how it goes.
#[derive(Default)]
struct Tracks {
    takes: Vec<Take>,
    /// By the plan and the place in it.
    all: HashMap<(u64, usize), Track>,
    /// The plans that do not fit into the band beside others, and why.
    left_out: HashMap<u64, String>,
    /// The plan whose folder and name the recording of the whole band has.
    raw: Option<u64>,
    /// How far each channel is shifted, for satellites.
    shifts: HashMap<(u64, usize), f64>,
    /// Files that were complete before a problem.
    files: HashMap<u64, u64>,
    /// The rate that was asked for.
    rate: Option<u32>,
}

pub struct Sdr {
    address: String,
    engine: Engine,
    on: bool,
    ears: HashMap<Who, Ear>,
    bins: usize,
    window: Window,
    /// Counts the wishes about the band, whoever had them. The engine says which one it has done.
    asked: u64,
    /// What is sent, and the way for its sound.
    sending: Option<(Transmission, SoundFeed)>,
    tracks: Tracks,
    /// While somebody wants all of the band.
    tap: Option<Tap>,
    /// What reads Morse code for the visitors of the public page, and around which frequency.
    morse: Option<(f64, MorseReader)>,
}

impl Sdr {
    pub fn new(address: &str) -> Self {
        let (engine, _) = Engine::start(Settings::default());
        engine.only_channels(true);
        Self {
            address: address.into(),
            engine,
            on: false,
            ears: HashMap::new(),
            bins: 0,
            window: Window::default(),
            asked: 0,
            sending: None,
            tracks: Tracks::default(),
            tap: None,
            morse: None,
        }
    }

    fn move_band(&mut self, w: &Wanted) {
        let engine = &self.engine;
        engine.set_sample_rate(w.sample_rate, w.adapt);
        engine.set_correction(w.correction_ppm);
        engine.set_gain(w.gain);
        engine.set_mode(w.mode);
        engine.set_center(w.center);
        engine.set_frequency(w.frequency);
        if self.window != w.window {
            self.window = w.window;
            if self.bins > 0 {
                engine.set_analysis(self.bins, self.window);
            }
        }
        self.asked += 1;
        engine.mark(self.asked);
    }
}

impl Sdr {
    /// Has everything recorded that can be received now, and moves the band for it if needed.
    fn tend(&mut self) {
        let tracks = &mut self.tracks;
        let status = self.engine.status();
        let is_moving = status.mark != self.asked;
        if tracks.takes.is_empty() || is_moving || status.connection != Connection::Connected {
            return;
        }
        let settings = status.settings;
        let width = settings.received();
        let spots = |take: &Take| -> Vec<_> {
            (take.channels.iter().map(|c| (c.frequency, c.mode))).collect()
        };
        let runs = !tracks.all.is_empty() || tracks.raw.is_some();
        if !runs {
            // Before anything runs the band may become wider. How much the radio really sends is seen after that.
            let all: Vec<_> = tracks.takes.iter().flat_map(spots).collect();
            let mut rates = SAMPLE_RATES.into_iter();
            let rate = rates.find(|r| center_for(&all, f64::from(*r)).is_some());
            let rate = rate.unwrap_or(SAMPLE_RATES[SAMPLE_RATES.len() - 1]);
            if center_for(&all, width).is_none() && tracks.rate != Some(rate) {
                tracks.rate = Some(rate);
                self.engine.set_sample_rate(rate, true);
                self.asked += 1;
                self.engine.mark(self.asked);
                return;
            }
        }
        let mut together = Vec::new();
        tracks.left_out.clear();
        for take in &tracks.takes {
            let more = [together.clone(), spots(take)].concat();
            if center_for(&more, width).is_some() {
                together = more;
            } else {
                let why = "Its frequencies do not fit into one band with what is recorded already";
                tracks.left_out.insert(take.id, why.into());
            }
        }
        let is_here = |c: &(f64, _)| is_received(c.0, settings.center, width, c.1);
        if !together.iter().all(is_here) {
            if let Some(center) = center_for(&together, width) {
                self.engine.set_center(center);
                self.asked += 1;
                self.engine.mark(self.asked);
            }
            return;
        }
        for take in &tracks.takes {
            if tracks.left_out.contains_key(&take.id) {
                continue;
            }
            if take.raw && tracks.raw.is_none() {
                self.engine.label_recordings(&take.name);
                self.engine.record_signal(Some(take.folder.clone()));
                tracks.raw = Some(take.id);
            }
            for (place, to) in take.channels.iter().enumerate().filter(|_| take.sound) {
                let key = (take.id, place);
                let shift = take.flight.as_ref().map_or(0.0, |f| f.shift(to.frequency));
                let to = Listening {
                    frequency: to.frequency,
                    shift,
                    mode: to.mode,
                    squelch_db: to.squelch_db,
                    processing: Default::default(),
                };
                match tracks.all.get(&key) {
                    Some(Track::Runs(channel)) => {
                        let state = channel.state();
                        let Some(why) = state.problem else {
                            let last = tracks.shifts.entry(key).or_default();
                            if (*last - shift).abs() > FOLLOWS {
                                *last = shift;
                                channel.listen(to);
                            }
                            continue;
                        };
                        *tracks.files.entry(take.id).or_default() += state.files;
                        tracks.all.insert(key, Track::Failed(why, Instant::now()));
                        continue;
                    }
                    Some(Track::Failed(_, since)) if since.elapsed() < AGAIN => continue,
                    _ => {}
                }
                let channel = self.engine.open_channel(to);
                tracks.shifts.insert(key, shift);
                channel.record(Some(ChannelRecording {
                    folder: take.folder.clone(),
                    label: take.name.clone(),
                    format: take.format,
                    only_signals: take.only_signals,
                }));
                tracks.all.insert(key, Track::Runs(channel));
            }
        }
    }
}

impl Radio for Sdr {
    fn switch(&mut self, on: bool) {
        if self.on == on {
            return;
        }
        self.on = on;
        if on {
            self.engine.connect(&self.address);
        } else {
            self.engine.disconnect();
        }
    }

    fn want(&mut self, who: Who, w: &Wanted, holds: bool) -> bool {
        let mut to = Listening {
            frequency: w.frequency,
            shift: 0.0,
            mode: w.mode,
            squelch_db: w.squelch_db,
            processing: w.processing,
        };
        let mut done = true;
        if holds {
            self.move_band(w);
        } else {
            let settings = self.engine.status().settings;
            if !is_received(to.frequency, settings.center, settings.received(), to.mode) {
                done = false;
                let (frequency, mode) = match self.ears.get(&who) {
                    Some(ear) => (ear.to.frequency, ear.to.mode),
                    None => (settings.frequency, settings.mode),
                };
                // A wider mode at the edge is refused too.
                (to.frequency, to.mode) = (frequency, mode);
            }
        }
        let asked = holds.then_some(self.asked);
        match self.ears.get_mut(&who) {
            Some(ear) => {
                if ear.to != to {
                    ear.channel.listen(to.clone());
                }
                (ear.to, ear.number, ear.asked) = (to, w.number, asked);
            }
            None => {
                let ear = Ear {
                    channel: self.engine.open_channel(to.clone()),
                    to,
                    number: w.number,
                    asked,
                };
                self.ears.insert(who, ear);
            }
        }
        done
    }

    fn forget(&mut self, who: Who) {
        self.ears.remove(&who);
    }

    fn show(&mut self, bins: usize) {
        self.bins = bins;
        self.engine.set_analysis(bins, self.window);
    }

    fn state(&mut self, who: Who) -> Option<State> {
        let ear = self.ears.get_mut(&who)?;
        let status = self.engine.status();
        // If somebody else has moved the band since, there is nothing to wait for.
        let is_last = ear.asked == Some(self.asked);
        let has_moved = status.mark == self.asked;
        let settings = status.settings;
        if is_last && has_moved && ear.to.frequency != settings.frequency {
            // The radio does not reach as far as was wanted.
            ear.to.frequency = settings.frequency;
            ear.channel.listen(ear.to.clone());
        }
        // Until it is connected, `receiver` is the one from before.
        let is_there = status.connection == Connection::Connected;
        Some(State {
            // Before the band has moved this is still the old one.
            number: match is_last && !has_moved {
                true => 0,
                false => ear.number,
            },
            receiver: status.receiver.filter(|_| is_there),
            problem: match status.connection {
                Connection::Retrying(why) | Connection::Lost(why) => {
                    Some(format!("The remote station has no radio: {why}"))
                }
                _ => None,
            },
            frequency: ear.to.frequency,
            center: settings.center,
            mode: ear.to.mode,
            sample_rate: settings.sample_rate,
            width: settings.width,
            delivery: status.delivery,
            sender: None,
            share: None,
            band: true,
        })
    }

    fn listen(&mut self) {
        self.tend();
    }

    fn band(&mut self, on: bool) -> Vec<Band> {
        if !on {
            self.tap = None;
            return Vec::new();
        }
        let tap = self.tap.get_or_insert_with(|| self.engine.tap());
        let mut all = Vec::new();
        tap.take(|center, sample_rate, samples| {
            all.extend(samples.chunks(MOST_SAMPLES).map(|part| Band {
                center,
                sample_rate,
                samples: part.to_vec(),
            }));
        });
        all
    }

    fn record(&mut self, takes: Vec<Take>) {
        let tracks = &mut self.tracks;
        // What has changed begins again, into another folder for example.
        let stays = |id: u64| {
            let old = tracks.takes.iter().find(|t| t.id == id);
            old.is_some() && old == takes.iter().find(|t| t.id == id)
        };
        tracks.all.retain(|(id, _), _| stays(*id));
        tracks.files.retain(|id, _| stays(*id));
        if tracks.raw.is_some_and(|id| !stays(id)) {
            self.engine.record_signal(None);
            tracks.raw = None;
        }
        if takes.is_empty() {
            tracks.rate = None;
        }
        tracks.takes = takes;
    }

    fn taken(&self) -> Vec<Taken> {
        let status = self.engine.status();
        let tracks = &self.tracks;
        let away = match &status.connection {
            Connection::Connected => None,
            Connection::Retrying(why) | Connection::Lost(why) => {
                Some(format!("The remote station has no radio: {why}"))
            }
            _ => Some("The radio is not there yet".into()),
        };
        let name = |file: &perfect_sdr_engine::Recorded| {
            let name = file.path.file_name()?;
            Some(name.to_string_lossy().to_string())
        };
        let how = |take: &Take| {
            let mut taken = Taken {
                id: take.id,
                files: tracks.files.get(&take.id).copied().unwrap_or(0),
                problem: tracks.left_out.get(&take.id).cloned().or(away.clone()),
                ..Default::default()
            };
            for place in 0..take.channels.len() {
                match tracks.all.get(&(take.id, place)) {
                    Some(Track::Runs(channel)) => {
                        let state = channel.state();
                        taken.files += state.files;
                        taken.hears |= state.received && state.open;
                        taken.growing.extend(state.file.as_ref().and_then(name));
                    }
                    Some(Track::Failed(why, _)) => taken.problem = Some(why.clone()),
                    None => {}
                }
            }
            if tracks.raw == Some(take.id) {
                taken
                    .growing
                    .extend(status.signal_file.as_ref().and_then(name));
            }
            taken
        };
        tracks.takes.iter().map(how).collect()
    }

    fn width(&self) -> f64 {
        let known = self.engine.status().receiver;
        let rates = known.map(|r| r.rates).unwrap_or_default();
        let widest = rates.iter().map(|r| f64::from(r.width)).fold(0.0, f64::max);
        match widest > 0.0 {
            true => widest,
            false => f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1]),
        }
    }

    fn hear(&mut self, who: Who) -> Heard {
        let Some(ear) = self.ears.get_mut(&who) else {
            return Heard::default();
        };
        let state = ear.channel.state();
        let mut sound = ear.channel.hear();
        if !state.received {
            // Outside of the band there is silence, but the line is not dead.
            sound.clear();
        }
        Heard {
            sound,
            level_db: state.level_db,
            open: state.open,
            ago: state.ago,
        }
    }

    fn morse(&mut self, middle: Option<f64>) -> Vec<Station> {
        let is_same = |m: &(f64, MorseReader)| Some(m.0) == middle;
        self.morse = self.morse.take().filter(is_same);
        let Some(middle) = middle else {
            return Vec::new();
        };
        let reader = self
            .morse
            .get_or_insert_with(|| (middle, self.engine.read_morse(middle)));
        reader.1.stations()
    }

    fn keep(&mut self, length: Duration) {
        self.engine.set_history(length, Duration::ZERO);
    }

    fn rewind(&mut self, who: Who, ago: Option<Duration>) {
        if let Some(ear) = self.ears.get(&who) {
            ear.channel.rewind(ago);
        }
    }

    fn views(&mut self) -> Vec<View> {
        let frames = self.engine.take_spectra().into_iter();
        frames
            .map(|f| View {
                center: f.center,
                sample_rate: f.sample_rate,
                levels: f.levels,
            })
            .collect()
    }

    fn sender(&mut self) -> Option<SendInfo> {
        Some(self.engine.aerial()?.info())
    }

    fn send(&mut self, order: &Order) -> Result<(), String> {
        let aerial = self.engine.aerial();
        let aerial = aerial.ok_or("The radio of the remote station cannot send now")?;
        self.sending = None;
        let feed = match order.what {
            What::Tones => SoundFeed::tones(),
            _ => SoundFeed::voice(),
        };
        // The network does not deliver evenly.
        feed.push(&[0.0; RESERVE]);
        let plan = SendPlan {
            way: Way::Air {
                aerial,
                power_db: order.steer.power_db,
                correction_ppm: self.engine.status().settings.correction_ppm,
            },
            frequency: order.steer.frequency,
            mode: order.mode,
            width: order.width,
            message: match &order.what {
                What::Morse(text, style) => Message::Morse(text.clone(), *style),
                _ => Message::Stream(feed.clone()),
            },
            longest: Duration::from_secs_f64(order.longest),
        };
        self.sending = Some((Transmission::start(plan, 1.0)?, feed));
        Ok(())
    }

    fn speak(&mut self, sound: &[f32]) {
        if let Some((_, feed)) = &self.sending {
            feed.push(sound);
        }
    }

    fn steer(&mut self, steer: &Steer) {
        if let Some((sending, _)) = &self.sending {
            sending.set_frequency(steer.frequency);
            sending.set_power(steer.power_db);
        }
    }

    fn end(&mut self, at_once: bool) {
        if let Some((sending, feed)) = &self.sending {
            match at_once {
                true => sending.cut(),
                false => feed.end(),
            }
        }
    }

    fn sent(&mut self) -> Option<Progress> {
        let state = self.sending.as_ref()?.0.state();
        Some(Progress {
            seconds: state.seconds,
            on_air: state.on_air,
            over: state.done.map(|done| done.map(|_| ())),
        })
    }
}
