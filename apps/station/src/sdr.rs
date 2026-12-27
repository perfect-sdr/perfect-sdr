// SPDX-License-Identifier: MPL-2.0

//! A receiver that the app would work with itself if it were there: a stick on USB or a server on the network.

use std::time::Duration;

use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_engine::{
    AudioReceiver, Connection, Engine, Message, SendInfo, SendPlan, Settings, SoundFeed,
    Transmission, Way,
};
use perfect_sdr_remote::{Order, State, Steer, View, Wanted, What};

use crate::Radio;
use crate::sending::Progress;

/// So many samples the radio stays ahead of the network.
const RESERVE: usize = AUDIO_RATE as usize / 5;

pub struct Sdr {
    address: String,
    engine: Engine,
    audio: AudioReceiver,
    on: bool,
    /// What is sent, and the way for its sound.
    sending: Option<(Transmission, SoundFeed)>,
    /// Whether somebody has said how it is to be.
    is_set: bool,
}

impl Sdr {
    pub fn new(address: &str) -> Self {
        let (engine, audio) = Engine::start(Settings {
            volume: 1.0,
            ..Default::default()
        });
        Self {
            address: address.into(),
            engine,
            audio,
            on: false,
            sending: None,
            is_set: false,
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

    fn want(&mut self, w: &Wanted) {
        let engine = &self.engine;
        engine.set_sample_rate(w.sample_rate, w.adapt);
        engine.set_correction(w.correction_ppm);
        engine.set_gain(w.gain);
        engine.set_mode(w.mode);
        engine.set_center(w.center);
        engine.set_frequency(w.frequency);
        engine.set_squelch(w.squelch_db);
        engine.set_processing(w.processing);
        engine.set_analysis(w.bins.min(w.quality.picture().0), w.window);
        engine.mark(w.number);
        self.is_set = true;
    }

    fn state(&mut self) -> Option<State> {
        let status = self.engine.status();
        let settings = status.settings;
        // Until it is connected, `receiver` is the one from before.
        let is_there = status.connection == Connection::Connected;
        self.is_set.then_some(State {
            number: status.mark,
            receiver: status.receiver.filter(|_| is_there),
            problem: match status.connection {
                Connection::Retrying(why) | Connection::Lost(why) => {
                    Some(format!("The remote station has no radio: {why}"))
                }
                _ => None,
            },
            frequency: settings.frequency,
            center: settings.center,
            mode: settings.mode,
            sample_rate: settings.sample_rate,
            width: settings.width,
            delivery: status.delivery,
            sender: None,
        })
    }

    fn hear(&mut self) -> (Vec<f32>, f32, bool) {
        // Never more than there is room for, but a block that is late must not make all later ones late.
        let most = AUDIO_RATE as usize / 2;
        let old = self.audio.slots().saturating_sub(most);
        let ready = self.audio.slots();
        let mut sound: Vec<f32> = match self.audio.read_chunk(ready) {
            Ok(chunk) => chunk.into_iter().collect(),
            Err(_) => Vec::new(),
        };
        sound.drain(..old.min(sound.len()));
        let status = self.engine.status();
        (sound, status.level_db, status.squelch_open)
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
                What::Morse(text, speed) => Message::Morse(text.clone(), *speed),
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
