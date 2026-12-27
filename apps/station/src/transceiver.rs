// SPDX-License-Identifier: MPL-2.0

//! A transceiver: it is tuned over its control connection, and its sound comes in through a sound card.
//!
//! The picture of the band is made of the sound. That shows only what passes the filter of the radio, a few kHz beside
//! the frequency, and only in the modes in which a tone lies where the signal is.

use std::time::{Duration, Instant};

use perfect_sdr_dsp::{AUDIO_RATE, CW_PITCH, Complex32, Mode, Spectrum, Window};
use perfect_sdr_engine::{Microphone, ReceiverInfo};
use perfect_sdr_remote::{State, View, Wanted};
use perfect_sdr_rig::{self as rig, Connection, Rig};

use crate::Radio;
use crate::config::Transceiver as Config;

/// Of the sound, up to this many Hz are shown.
const SHOWN: f64 = 4_000.0;
const BINS: usize = 8192;
/// Level at S9, relative to full scale like that of other receivers. A transceiver tells nothing else.
const S9: f32 = -50.0;
/// Time until a sound card that is not there is looked for again.
const PAUSE: Duration = Duration::from_secs(5);

/// Gives the sound since the last time, or says that it is over.
type Ears = Box<dyn FnMut() -> Option<Vec<f32>>>;

pub struct Transceiver {
    address: rig::Address,
    rig: Option<Rig>,
    open_ears: Box<dyn Fn() -> Result<Ears, String>>,
    ears: Option<Ears>,
    problem: Option<String>,
    tried: Option<Instant>,
    spectrum: Spectrum,
    /// Number of the last wish, and what was asked of the radio for it.
    wish: Option<(u64, f64, Mode)>,
    volume_db: f32,
    squelch_db: Option<f32>,
    views: Vec<View>,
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
    let pitch = CW_PITCH;
    match mode {
        Mode::Usb => Some((frequency + SHOWN / 2.0, false)),
        Mode::Lsb => Some((frequency - SHOWN / 2.0, true)),
        Mode::Cw => Some((frequency - pitch + SHOWN / 2.0, false)),
        Mode::Am | Mode::Nfm | Mode::Wfm => None,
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
        Self::with(config.address.clone(), Box::new(open), config.volume_db)
    }

    fn with(
        address: rig::Address,
        open_ears: Box<dyn Fn() -> Result<Ears, String>>,
        volume_db: f32,
    ) -> Self {
        Self {
            address,
            rig: None,
            open_ears,
            ears: None,
            problem: None,
            tried: None,
            spectrum: Spectrum::new(AUDIO_RATE, BINS, 6.0, Window::Hann),
            wish: None,
            volume_db,
            squelch_db: None,
            views: Vec::new(),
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

    fn listen(&mut self) -> Vec<f32> {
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
            self.rig = Some(Rig::connect(self.address.clone()));
        }
        if !on {
            if let Some(rig) = self.rig.take() {
                rig.close();
            }
            (self.ears, self.tried, self.problem) = (None, None, None);
        }
        // Whoever comes finds the radio as it is, and does not move it by coming.
        self.wish = None;
    }

    fn want(&mut self, wanted: &Wanted) {
        self.squelch_db = wanted.squelch_db;
        if let (Some((_, frequency, mode)), Some(rig)) = (self.wish, &self.rig) {
            if mode != wanted.mode {
                rig.set_mode(for_radio(wanted.mode));
            }
            if frequency != wanted.frequency {
                rig.set_frequency(wanted.frequency);
            }
        }
        self.wish = Some((wanted.number, wanted.frequency, wanted.mode));
    }

    fn state(&mut self) -> Option<State> {
        let (number, frequency, mode) = self.wish?;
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
            self.wish = Some((number, frequency, mode));
        }
        let is_there = status.connection == Connection::Connected;
        Some(State {
            number,
            receiver: is_there.then(|| ReceiverInfo {
                name: status.name.unwrap_or("Transceiver".into()),
                gains: Vec::new(),
                gain_count: 0,
                range: (30e3, 1.3e9),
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
        })
    }

    fn hear(&mut self) -> (Vec<f32>, f32, bool) {
        let mut sound = self.listen();
        let there = self.there();
        let level = there.as_ref().and_then(|t| t.2.level);
        let level_db = level.map_or(-100.0, |l| S9 + l);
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
        // A radio without a meter has its own squelch.
        let open = level.is_none() || self.squelch_db.is_none_or(|s| level_db >= s);
        let gain = 10f32.powf(self.volume_db / 20.0);
        for x in &mut sound {
            *x = if open {
                (*x * gain).clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        (sound, level_db, open)
    }

    fn views(&mut self) -> Vec<View> {
        std::mem::take(&mut self.views)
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
                    _ => "RPRT -1\n".into(),
                };
                if stream.write_all(answer.as_bytes()).is_err() {
                    break;
                }
            }
        });
        (address, radio)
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
        }
    }

    fn wait(radio: &mut Transceiver, what: &str, done: impl Fn(&State) -> bool) -> State {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let state = radio.state().unwrap();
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
        assert_eq!(radio.state(), None);
        radio.want(&wanted(1, 145.5e6, Mode::Nfm));
        let state = wait(&mut radio, "the start", |s| s.number == 1);
        assert_eq!((state.frequency, state.mode), (7.1e6, Mode::Lsb));
        assert_eq!(state.receiver.unwrap().name, "Transceiver");
        assert_eq!(there.lock().unwrap().0, 7.1e6);

        radio.want(&wanted(2, 14.2e6, Mode::Usb));
        let state = wait(&mut radio, "tuned by the app", |s| s.number == 2);
        assert_eq!((state.frequency, state.mode), (14.2e6, Mode::Usb));
        assert_eq!(*there.lock().unwrap(), (14.2e6, "USB".into()));

        there.lock().unwrap().0 = 14.21e6;
        let state = wait(&mut radio, "tuned by hand", |s| s.frequency == 14.21e6);
        assert_eq!(state.number, 2, "the app learns that it was not its wish");
        // The app has taken it over and wants something else. That does not tune.
        let mut other = wanted(3, 14.21e6, Mode::Usb);
        other.squelch_db = Some(-70.0);
        radio.want(&other);
        wait(&mut radio, "the squelch", |s| s.number == 3);
        assert_eq!(there.lock().unwrap().0, 14.21e6);

        // The next app finds it as it is.
        radio.switch(true);
        radio.want(&wanted(1, 145.5e6, Mode::Nfm));
        let state = wait(&mut radio, "the next app", |s| s.number == 1);
        assert_eq!(state.frequency, 14.21e6);
        radio.switch(false);
        assert!(radio.hear().0.is_empty());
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
            radio.want(&wanted(1, 7.1e6, mode));
            let state = wait(&mut radio, "the start", |s| s.number == 1);
            let mut views = Vec::new();
            for _ in 0..60 {
                let (sound, level, open) = radio.hear();
                assert_eq!((level, open), (S9 - 12.0, true));
                let most = sound.iter().fold(0.0f32, |m, x| m.max(*x));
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
        quiet.want(&wish);
        wait(&mut quiet, "the start", |s| s.number == 1);
        let (sound, _, open) = quiet.hear();
        assert!(!open && sound.iter().all(|x| *x == 0.0));

        let (address, _) = radio();
        let nothing = Box::new(|| Err("There is no microphone".to_string()));
        let mut deaf = Transceiver::with(address, nothing, 0.0);
        deaf.switch(true);
        deaf.want(&wanted(1, 7.1e6, Mode::Lsb));
        deaf.hear();
        let state = wait(&mut deaf, "the start", |s| s.number == 1);
        assert!(state.problem.unwrap().contains("no microphone"));
    }
}
