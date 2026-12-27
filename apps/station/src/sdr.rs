// SPDX-License-Identifier: MPL-2.0

//! A receiver that the app would work with itself if it were there: a stick on USB or a server on the network.

use std::collections::HashMap;
use std::time::Duration;

use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_engine::{
    Channel, Connection, Engine, Listening, Message, SendInfo, SendPlan, Settings, SoundFeed,
    Transmission, Way, Window, is_received,
};
use perfect_sdr_remote::{Order, State, Steer, View, Wanted, What};

use crate::room::{Heard, Radio, Who};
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
        })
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
