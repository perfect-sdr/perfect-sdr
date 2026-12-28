// SPDX-License-Identifier: MPL-2.0

//! Sends with the radio of a remote station. The sound goes there as it is, and the station makes the signal, because that
//! needs far less of the network and no even flow.
//!
//! The station takes the power off by itself when it hears nothing from here for a moment, so nothing stays on the air when
//! the line breaks.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_dsp::{AUDIO_RATE, Mode};
use perfect_sdr_remote::{
    Encoder, Message as Say, Mouth, Order, Quality, Sender, Sent, Steer, What,
};
use perfect_sdr_source::send::SendInfo;

use super::{CUT, GO, Message, Microphone, Origin, SendPlan, SendState, Way, Wishes, lock};

/// So often the station hears that all is well.
const BREATH: Duration = Duration::from_millis(200);
/// Sound that is ready goes out so far ahead.
const AHEAD: f64 = 0.1;
/// Time in which the station has to begin, and to end after the last word.
const PATIENCE: Duration = Duration::from_secs(5);
/// Without a word from the station for so long it is not known any more what it does.
const LOST: Duration = Duration::from_secs(3);

/// The way to the transmitter of a station, as it was told last.
#[derive(Clone)]
pub(crate) struct Far {
    mouth: Mouth,
    told: Arc<Mutex<(Sender, Instant)>>,
}

impl Far {
    pub fn new(mouth: Mouth, sender: Sender) -> Self {
        Self {
            mouth,
            told: Arc::new(Mutex::new((sender, Instant::now()))),
        }
    }

    pub fn tell(&self, sender: Sender) {
        *lock(&self.told) = (sender, Instant::now());
    }

    pub fn info(&self) -> SendInfo {
        lock(&self.told).0.info.clone()
    }

    pub fn problem(&self) -> Option<&'static str> {
        let allowed = lock(&self.told).0.allowed;
        (!allowed).then_some("Transmitting has to be allowed at the remote station first, by hand")
    }

    fn sent(&self, number: u64) -> Option<Sent> {
        let now = lock(&self.told).0.now.clone();
        now.filter(|n| n.number == number)
    }

    fn check(&self) -> Result<(), String> {
        let silent = lock(&self.told).1.elapsed() > LOST;
        match self.mouth.is_dead() || silent {
            true => Err("The line to the remote station broke, so sending has stopped".into()),
            false => Ok(()),
        }
    }
}

pub(super) fn run(
    far: &Far,
    plan: &SendPlan,
    mode: Mode,
    wishes: &Wishes,
    state: &Mutex<SendState>,
) -> Result<(), String> {
    let (what, mut origin) = match &plan.message {
        Message::Morse(text, style) => (What::Morse(text.clone(), *style), None),
        Message::Sound(sound) => (What::Tones, Some(Origin::Ready(sound.clone(), 0))),
        Message::Stream(feed) => {
            let what = if feed.is_voice {
                What::Voice
            } else {
                What::Tones
            };
            (what, Some(Origin::Feed(feed.clone())))
        }
        Message::Voice(id) => {
            let microphone = Microphone::open(id.as_deref())?;
            (What::Voice, Some(Origin::Microphone(microphone)))
        }
    };
    let steer = || Steer {
        frequency: f64::from_bits(wishes.frequency.load(Relaxed)),
        power_db: f32::from_bits(wishes.power.load(Relaxed)),
    };
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let number = since.map_or(1, |t| t.as_micros() as u64);
    let mut encoder = Encoder::new(Quality::Normal, Mode::Usb);
    let start = Instant::now();
    let (mut told, mut breath) = (steer(), Instant::now());
    far.mouth.say(Say::Send(Order {
        number,
        what,
        mode,
        width: plan.width,
        steer: told,
        longest: plan.longest.as_secs_f64(),
    }));
    let mut seconds = 0.0;
    // Since when nothing more is to be sent.
    let mut ended: Option<Instant> = None;
    let mut problem = None;
    let result = loop {
        if let Err(e) = far.check() {
            break Err(e);
        }
        let wish = wishes.stop.load(Relaxed);
        if wish == CUT {
            break Ok(());
        }
        let now = steer();
        if now != told || breath.elapsed() > BREATH {
            far.mouth.say(Say::Steer(now));
            (told, breath) = (now, Instant::now());
        }
        match far.sent(number) {
            Some(sent) if sent.over => break sent.problem.map_or(Ok(()), Err),
            Some(sent) => {
                let mut state = lock(state);
                state.on_air = sent.on_air;
                if origin.is_none() {
                    state.seconds = sent.seconds;
                }
            }
            None if start.elapsed() > PATIENCE => {
                break Err("The remote station does not begin to send".into());
            }
            None => {}
        }
        if let Some(since) = ended {
            if since.elapsed() > PATIENCE {
                break Err("The remote station does not say that it has stopped".into());
            }
            std::thread::sleep(super::TURN);
            continue;
        }
        let over = wish != GO || start.elapsed() > plan.longest;
        let sound = match &mut origin {
            _ if over => None,
            // The station has the text and says when it is over.
            None => {
                std::thread::sleep(super::TURN);
                continue;
            }
            Some(origin) => match origin.next() {
                Ok(sound) => sound,
                Err(e) => {
                    problem = Some(e);
                    None
                }
            },
        };
        let Some(mut sound) = sound else {
            // A last block that is not full would be missing.
            encoder.encode(&[0.0; perfect_sdr_remote::BLOCK], |wave| {
                far.mouth.say(Say::Speak(wave));
            });
            far.mouth.say(Say::End(origin.is_none()));
            ended = Some(Instant::now());
            continue;
        };
        if matches!(origin, Some(Origin::Microphone(_))) {
            let gain = f32::from_bits(wishes.gain.load(Relaxed));
            sound.iter_mut().for_each(|x| *x *= gain);
        }
        let loudest = sound.iter().fold(0.0f32, |most, x| most.max(x.abs()));
        encoder.encode(&sound, |wave| far.mouth.say(Say::Speak(wave)));
        seconds += sound.len() as f64 / f64::from(AUDIO_RATE);
        let is_ready = matches!(origin, Some(Origin::Ready(..)));
        let early = seconds - AHEAD - start.elapsed().as_secs_f64();
        if is_ready && early > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(early));
        }
        let mut state = lock(state);
        state.seconds = seconds;
        state.level = match is_ready {
            true => 0.0,
            false => loudest.max(state.level * 0.95),
        };
    };
    if result.is_err() || wishes.stop.load(Relaxed) == CUT {
        far.mouth.say(Say::End(true));
    }
    result.and(problem.map_or(Ok(()), Err))
}

/// The station that a plan goes to.
pub(super) fn of(way: &Way) -> Option<Far> {
    match way {
        Way::Air { aerial, .. } => aerial.far(),
        Way::Recording(_) => None,
    }
}
