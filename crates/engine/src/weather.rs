// SPDX-License-Identifier: MPL-2.0

//! Receives the pictures of weather satellites beside what is heard. The part of the band around the satellite is cut out
//! here, and read in a thread of its own so that it does not disturb the sound.

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::mpsc::{Receiver as Inbox, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use perfect_sdr_dsp::lrpt::{Drawn, Picture, RATE, Receiver, State, View, WIDTH};
use perfect_sdr_dsp::{Complex32, DecimatingFir, lowpass_taps};

use crate::lock;

/// Blocks that may wait, a few seconds.
const WAITING: usize = 512;
/// Complete pictures kept for an interface that is slow to fetch them.
const KEPT: usize = 4;
/// After so many seconds without anything new the satellite is gone.
const GONE: f64 = 45.0;
/// Fewer lines are not worth a picture.
const LEAST: usize = 24;
/// Seconds between two drawings of a picture that grows.
const REDRAWN: f64 = 2.0;
/// Km for a pixel on the screen. The satellite itself sees one.
const COARSE: f32 = 2.0;
/// Tuning further than this, in Hz, is another satellite.
const FAR: f64 = 20_000.0;

/// What is received and how it is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// In Hz.
    pub frequency: f64,
    pub view: View,
    /// The satellite flies north, so its picture has to be turned.
    pub turned: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WeatherReading {
    pub state: State,
    /// The whole signal does not lie in the band that the radio receives.
    pub cut: bool,
    /// Counts the pictures of this radio.
    pub number: u64,
    /// The satellite of this picture is gone.
    pub finished: bool,
    /// What was received, cheap to copy.
    pub picture: Picture,
    /// The same for the screen.
    pub drawn: Option<Drawn>,
}

#[derive(Default)]
pub(crate) struct Shared {
    now: Mutex<WeatherReading>,
    finished: Mutex<VecDeque<(u64, Picture)>>,
}

impl Shared {
    pub fn now(&self) -> WeatherReading {
        lock(&self.now).clone()
    }

    pub fn take_finished(&self) -> Vec<(u64, Picture)> {
        lock(&self.finished).drain(..).collect()
    }
}

enum Order {
    Show(View, bool),
    Samples(Vec<Complex32>),
    /// What follows is something else.
    End,
}

/// Cuts the signal out of the band.
struct Cutter {
    rate: u32,
    now: Complex32,
    filter: Option<DecimatingFir<Complex32>>,
}

impl Cutter {
    fn new(rate: u32) -> Self {
        let decimation = rate / RATE;
        // What folds over from outside lies beside the signal.
        let taps = lowpass_taps(rate as f32, RATE as f32 / 2.0, 90_000.0);
        let filter = (decimation > 1).then(|| DecimatingFir::new(taps, decimation as usize));
        Self {
            rate,
            now: Complex32::new(1.0, 0.0),
            filter,
        }
    }

    fn process(&mut self, samples: &[Complex32], hz: f64) -> Vec<Complex32> {
        let angle = -TAU * hz / f64::from(self.rate);
        let step = Complex32::new(angle.cos() as f32, angle.sin() as f32);
        let mixed = samples.iter().map(|x| {
            let y = x * self.now;
            self.now *= step;
            y
        });
        let mixed: Vec<Complex32> = mixed.collect();
        self.now /= self.now.norm();
        let Some(filter) = &mut self.filter else {
            return mixed;
        };
        let mut part = Vec::with_capacity(mixed.len() / (self.rate / RATE) as usize + 1);
        filter.process(&mixed, &mut part);
        part
    }
}

/// Runs until dropped.
pub(crate) struct Watch {
    orders: SyncSender<Order>,
    plan: Weather,
    cutter: Option<Cutter>,
    shared: Arc<Shared>,
}

impl Watch {
    pub fn start(plan: Weather, shared: Arc<Shared>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        let own = shared.clone();
        std::thread::Builder::new()
            .name("sdr-weather".into())
            .spawn(move || run(plan, &inbox, &own))
            .expect("thread");
        Self {
            orders,
            plan,
            cutter: None,
            shared,
        }
    }

    pub fn set(&mut self, plan: Weather) {
        if (plan.view, plan.turned) != (self.plan.view, self.plan.turned) {
            _ = self.orders.send(Order::Show(plan.view, plan.turned));
        }
        if (plan.frequency - self.plan.frequency).abs() > FAR {
            self.end();
        }
        self.plan = plan;
    }

    pub fn end(&self) {
        _ = self.orders.send(Order::End);
    }

    /// Takes what the radio receives around `center`, of which `width` is good.
    pub fn give(&mut self, samples: &[Complex32], rate: u32, center: f64, width: f64) {
        let beside = self.plan.frequency - center;
        let cut = !rate.is_multiple_of(RATE) || beside.abs() + WIDTH / 2.0 > width / 2.0;
        lock(&self.shared.now).cut = cut;
        if cut {
            return;
        }
        let cutter = self.cutter.take().filter(|c| c.rate == rate);
        let mut cutter = cutter.unwrap_or_else(|| Cutter::new(rate));
        let part = cutter.process(samples, beside);
        self.cutter = Some(cutter);
        // A gap in the picture is better than one in the sound.
        _ = self.orders.try_send(Order::Samples(part));
    }
}

struct Desk<'a> {
    receiver: Receiver,
    view: View,
    turned: bool,
    number: u64,
    /// The picture was handed over. The next good frame begins another one.
    finished: bool,
    /// Good frames when it was drawn last, and when that was.
    drawn: (u64, f64),
    shared: &'a Shared,
}

fn run(plan: Weather, inbox: &Inbox<Order>, shared: &Shared) {
    let number = lock(&shared.now).number;
    let mut desk = Desk {
        receiver: Receiver::new(),
        view: plan.view,
        turned: plan.turned,
        number,
        finished: true,
        drawn: (0, 0.0),
        shared,
    };
    for order in inbox {
        match order {
            Order::Show(view, turned) => {
                (desk.view, desk.turned) = (view, turned);
                desk.draw();
            }
            Order::Samples(samples) => desk.samples(&samples),
            Order::End => {
                desk.finish();
                desk.receiver = Receiver::new();
                desk.drawn = (0, 0.0);
                desk.show();
            }
        }
    }
    desk.finish();
    lock(&shared.now).state.locked = false;
}

impl Desk<'_> {
    fn samples(&mut self, samples: &[Complex32]) {
        let before = self.receiver.state().last_good;
        self.receiver.process(samples);
        let state = self.receiver.state();
        if state.last_good != before && self.finished {
            (self.finished, self.number) = (false, self.number + 1);
            self.drawn = (0, state.seconds);
        }
        if !self.finished && state.last_good.is_some_and(|t| state.seconds - t > GONE) {
            self.finish();
        }
        let (good, at) = self.drawn;
        if !self.finished && good != state.good && state.seconds - at > REDRAWN {
            self.drawn = (state.good, state.seconds);
            self.draw();
        }
        self.show();
    }

    fn show(&self) {
        let mut now = lock(&self.shared.now);
        (now.state, now.number) = (self.receiver.state(), self.number);
        now.finished = self.finished;
    }

    /// Draws without holding up those who look.
    fn draw(&self) {
        let picture = self.receiver.picture().clone();
        if picture.is_empty() {
            return;
        }
        let drawn = picture.draw(self.view, COARSE, self.turned);
        let mut now = lock(&self.shared.now);
        (now.picture, now.drawn) = (picture, drawn);
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.draw();
        self.receiver.end_picture();
        let picture = self.receiver.picture().clone();
        if picture.lines() >= LEAST {
            let mut all = lock(&self.shared.finished);
            if all.len() == KEPT {
                all.pop_front();
            }
            all.push_back((self.number, picture));
        }
        self.show();
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::lrpt::make::{Plan, bits, earth, signal};

    use super::*;

    const PLACE: f64 = 137_900_000.0;

    fn pass(strips: usize, rate: u32, beside: f64) -> Vec<Complex32> {
        let plan = Plan {
            strips,
            channels: [1, 2, 4],
            interleaved: false,
            quality: 60,
        };
        let sent = bits(plan, earth);
        signal(&sent, false, rate, beside)
            .map(|x| x * 0.1)
            .collect()
    }

    /// Everything after these samples, as an interface sees it.
    fn watch(parts: &[(&[Complex32], f64)], rate: u32) -> (WeatherReading, Vec<(u64, Picture)>) {
        let plan = Weather {
            frequency: PLACE,
            view: View::Auto,
            turned: false,
        };
        let shared = Arc::<Shared>::default();
        let (orders, inbox) = std::sync::mpsc::channel();
        let mut cutter = Cutter::new(rate);
        for (samples, beside) in parts {
            for block in samples.chunks(8_192) {
                let part = cutter.process(block, *beside);
                orders.send(Order::Samples(part)).unwrap();
            }
        }
        drop(orders);
        run(plan, &inbox, &shared);
        (shared.now(), shared.take_finished())
    }

    #[test]
    fn a_satellite_beside_the_middle_is_received() {
        let rate = 960_000;
        let sent = pass(6, rate, 202_000.0);
        let (now, finished) = watch(&[(&sent, 200_000.0)], rate);
        assert_eq!((now.number, now.finished, finished.len()), (1, true, 1));
        assert!((now.state.offset - 2_000.0).abs() < 20.0, "{:?}", now.state);
        assert!(finished[0].1.lines() >= 32);
        let drawn = now.drawn.unwrap();
        assert_eq!(drawn.pixels.len(), drawn.width * drawn.height * 3);
    }

    #[test]
    fn the_next_satellite_begins_a_new_picture() {
        let sent = pass(6, RATE, 0.0);
        let pause = vec![Complex32::default(); 50 * RATE as usize];
        let (now, finished) = watch(&[(&sent, 0.0), (&pause, 0.0), (&sent, 0.0)], RATE);
        let numbers: Vec<u64> = finished.iter().map(|f| f.0).collect();
        assert_eq!((now.number, numbers), (2, vec![1, 2]));
        assert!(finished.iter().all(|f| f.1.lines() <= 56));
    }
}
