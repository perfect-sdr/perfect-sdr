// SPDX-License-Identifier: MPL-2.0

//! A receiver that the app would work with itself if it were there: a stick on USB or a server on the network.

use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_engine::{AudioReceiver, Connection, Engine, Settings};
use perfect_sdr_remote::{State, View, Wanted};

use crate::Radio;

pub struct Sdr {
    address: String,
    engine: Engine,
    audio: AudioReceiver,
    on: bool,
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
}
