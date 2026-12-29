// SPDX-License-Identifier: MPL-2.0

//! The visitors of one radio. They come from `server.rs` and are served in the thread of the radio, see `room.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::{Agc, Mode, Notch, Processing};
use perfect_sdr_engine::{Gain, is_received};
use perfect_sdr_remote::{Encoder, Quality, View, Wanted, Wave};
use serde_json::{Value, json};
use tokio::sync::mpsc::Sender;
use tokio_tungstenite::tungstenite::Message;

use super::decodes::Posts;
use super::morse::Telegraph;
use super::peek::Peek;
use super::picture::{Picture, Row, bins, piece};
use super::ranges::{Ranges, usual_width};
use super::settings::Band;
use super::signals::{Signal, Signals};
use crate::room::{Heard, Radio, Who};

/// Visitors are told apart from the apps by being above this.
const FIRST: Who = 1 << 40;
/// Puts the band back when nobody else moves it.
const HOME: Who = FIRST - 1;
/// The first of those that read digital modes for everybody.
pub const POSTS: Who = FIRST - 1000;
/// So long a frequency may be out of reach, because the band has only just moved.
const PATIENCE: Duration = Duration::from_secs(3);
/// So long there may be no picture until the radio counts as gone.
const DEAF: Duration = Duration::from_secs(4);
/// Messages that may wait for a visitor, sound of about 2.5 seconds.
pub const WAITING: usize = 64;
/// A picture is only sent if not more than so many wait. The sound is more important.
const AHEAD: usize = 6;
/// At the beginning of a message with sound.
const SOUND: u8 = 1;

/// Everything a visitor wants, always all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub frequency: f64,
    pub mode: Mode,
    pub width: Option<f64>,
    pub squelch_db: Option<f32>,
    pub processing: Processing,
    /// Without sound the visitor costs nearly nothing.
    pub sound: bool,
    /// More of the high tones, twice the data.
    pub fine: bool,
    pub look: Option<Look>,
    /// How many seconds ago that was received which they want to hear, 0 is the present. It counts each time the number in front
    /// changes.
    pub back: (u64, f64),
}

/// The part of the band that is on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub low: f64,
    pub high: f64,
    pub count: usize,
    /// Only one of so many rows.
    pub every: u64,
}

impl Wish {
    /// `None` if it makes no sense.
    pub fn read(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let name = v["mode"].as_str()?;
        let mode = Mode::ALL.into_iter().find(|m| m.label() == name)?;
        let is = |name: &str| v[name].as_bool().unwrap_or_default();
        let widest = usual_width(mode).max(mode.bandwidth());
        let width = v["width"].as_f64().map(|w| w.clamp(50.0, widest));
        let look = v["look"].as_object().and_then(|look| {
            let number = |name: &str| look.get(name).and_then(Value::as_f64);
            Some(Look {
                low: number("low")?,
                high: number("high")?,
                count: number("count")? as usize,
                every: (number("every").unwrap_or(1.0) as u64).clamp(1, 20),
            })
        });
        Some(Self {
            frequency: v["frequency"].as_f64()?.round(),
            mode,
            width,
            squelch_db: v["squelch"].as_f64().map(|db| db as f32),
            processing: Processing {
                width,
                agc: match v["agc"].as_str() {
                    Some("off") => Agc::Off,
                    Some("fast") => Agc::Fast,
                    Some("slow") => Agc::Slow,
                    _ => Agc::Medium,
                },
                reduction_db: is("reduction").then_some(12.0),
                blanker: is("blanker").then_some(5.0),
                notch: is("notch").then_some(Notch::Auto),
            },
            sound: is("sound"),
            fine: is("fine"),
            look,
            back: (
                v["back"][0].as_u64().unwrap_or_default(),
                v["back"][1].as_f64().unwrap_or_default(),
            ),
        })
    }

    fn quality(&self) -> Quality {
        match self.fine {
            true => Quality::Normal,
            false => Quality::Low,
        }
    }
}

/// The ends of a connection that the radio holds.
pub struct Visitor {
    pub wishes: Receiver<Wish>,
    pub out: Sender<Message>,
}

struct Seat {
    who: Who,
    visitor: Visitor,
    /// What is done, and what waits since when.
    now: Option<Wish>,
    next: Option<(Wish, Instant)>,
    /// How often a wish was not possible, and why the last time.
    refused: (u64, &'static str),
    encoder: Encoder,
    waves: Vec<Wave>,
    /// The last way back that was done, and where they are now.
    back: u64,
    ago: Option<Duration>,
    rows: u64,
    told: String,
}

/// Why a wish cannot be done, in the words of the page.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Obstacle {
    /// The owner has not opened that.
    Closed,
    /// The radio does not receive it now, or it is not known yet.
    Outside,
}

pub struct Crowd {
    band: Band,
    /// Which band of the page this is.
    place: usize,
    open: Ranges,
    door: Receiver<Visitor>,
    seats: Vec<Seat>,
    next: Who,
    count: Arc<AtomicUsize>,
    peek: Arc<Peek>,
    peeks: bool,
    posts: Posts,
    telegraph: Telegraph,
    /// How far visitors may go back, and whether the radio keeps it now.
    rewind: Duration,
    keeps: bool,
    picture: Picture,
    /// The last one, and when it came.
    row: Option<(Row, Instant)>,
    signals: Signals,
    news: Option<String>,
    /// Whether the band is where it belongs.
    home: Home,
}

#[derive(PartialEq)]
enum Home {
    /// Somebody else moves it.
    Away,
    /// Only the radio knows which gains it has.
    Settling,
    There,
}

impl Crowd {
    /// `count` is how many there are, for others, and `peek` is for those who only show the band. the last ones
    /// read for everybody.
    pub fn new(
        band: Band,
        open: Ranges,
        door: Receiver<Visitor>,
        count: Arc<AtomicUsize>,
        peek: Arc<Peek>,
        (posts, telegraph): (Posts, Telegraph),
    ) -> Self {
        Self {
            picture: Picture::new(open.clone()),
            band,
            place: 0,
            open,
            door,
            seats: Vec::new(),
            next: FIRST,
            count,
            peek,
            peeks: false,
            posts,
            telegraph,
            rewind: Duration::ZERO,
            keeps: false,
            row: None,
            signals: Signals::default(),
            news: None,
            home: Home::Away,
        }
    }

    /// Lets visitors go back so far.
    pub fn with_rewind(mut self, rewind: Duration) -> Self {
        self.rewind = rewind;
        self
    }

    /// Says which band of the page this is.
    pub fn at(mut self, place: usize) -> Self {
        self.place = place;
        self
    }

    pub fn place(&self) -> usize {
        self.place
    }

    /// How many listen in this band.
    pub fn listeners(&self) -> usize {
        self.seats.len()
    }

    /// The radio goes to another band of the page, and all go there too.
    pub fn leave(&mut self, radio: &mut dyn Radio, to: usize) {
        for seat in self.seats.drain(..) {
            seat.say(&moved(to));
            radio.forget(seat.who);
        }
        self.refuse(to);
        if let Some(stations) = self.telegraph.read(radio, false, &self.open) {
            self.posts.decodes.keep_morse(stations);
        }
        let usual = self.home_wanted(Gain::Auto);
        self.posts.follow(radio, false, &usual);
        if std::mem::take(&mut self.keeps) {
            radio.keep(Duration::ZERO);
        }
        radio.forget(HOME);
        self.count.store(0, Ordering::Relaxed);
        self.home = Home::Away;
        self.row = None;
        self.peeks = false;
    }

    /// Sends those to the other band who come while the radio is there.
    pub fn refuse(&mut self, to: usize) {
        while let Ok(visitor) = self.door.try_recv() {
            let _ = visitor.out.try_send(Message::text(moved(to)));
        }
    }

    /// Whether nobody needs the radio.
    pub fn is_empty(&self) -> bool {
        self.seats.is_empty() && !self.peeks
    }

    /// The detail of the picture that is needed.
    pub fn bins(&self) -> usize {
        match self.is_empty() {
            true => 0,
            false => bins(self.band.sample_rate),
        }
    }

    /// Lets in who waits, and does what they want. `may_move` says that no app and no recording needs the band, `is_used`
    /// that apps listen too.
    pub fn follow(&mut self, radio: &mut dyn Radio, may_move: bool, is_used: bool) {
        while let Ok(visitor) = self.door.try_recv() {
            self.seats.push(Seat {
                who: self.next,
                visitor,
                now: None,
                next: None,
                refused: (0, ""),
                encoder: Encoder::new(Quality::Low, self.band.mode),
                waves: Vec::new(),
                back: 0,
                ago: None,
                rows: 0,
                told: String::new(),
            });
            self.next += 1;
        }
        let mut seats = std::mem::take(&mut self.seats);
        seats.retain_mut(|seat| {
            loop {
                match seat.visitor.wishes.try_recv() {
                    // Of several only the last one counts.
                    Ok(wish) => seat.next = Some((wish, Instant::now())),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        radio.forget(seat.who);
                        return false;
                    }
                }
            }
            if let Some((wish, since)) = seat.next.take() {
                self.fulfil(seat, wish, since, radio);
            }
            true
        });
        self.seats = seats;
        let is_asked = self.posts.is_asked();
        self.peeks = self.peek.wants() || is_asked;
        self.count.store(self.seats.len(), Ordering::Relaxed);
        self.come_home(radio, may_move, is_used || !self.is_empty());
        // It needs much memory, so only while somebody could want it.
        let keeps = !self.seats.is_empty() && !self.rewind.is_zero();
        if keeps != self.keeps {
            self.keeps = keeps;
            radio.keep(if keeps { self.rewind } else { Duration::ZERO });
        }
        let reads = !self.seats.is_empty() || is_asked;
        let usual = self.home_wanted(Gain::Auto);
        self.posts.follow(radio, reads, &usual);
    }

    /// Nobody else moves the band, so it stands where the owner has put it for the visitors.
    fn come_home(&mut self, radio: &mut dyn Radio, may_move: bool, is_used: bool) {
        if !may_move {
            self.home = Home::Away;
            return;
        }
        if !is_used {
            return;
        }
        if self.home == Home::Away {
            radio.want(HOME, &self.home_wanted(Gain::Auto), true);
            self.home = Home::Settling;
        }
        if self.home == Home::Settling
            && let Some(receiver) = radio.state(HOME).and_then(|s| s.receiver)
        {
            if let Some(db) = self.band.gain_db {
                let gain = step(&receiver.gains, receiver.gain_count, db);
                radio.want(HOME, &self.home_wanted(gain), true);
            }
            radio.forget(HOME);
            self.home = Home::There;
        }
    }

    fn home_wanted(&self, gain: Gain) -> Wanted {
        let band = &self.band;
        Wanted {
            number: 0,
            frequency: band.frequency,
            center: band.center,
            mode: band.mode,
            gain,
            squelch_db: None,
            processing: Processing::default(),
            correction_ppm: band.correction_ppm,
            sample_rate: band.sample_rate,
            adapt: false,
            bins: 0,
            window: Default::default(),
            quality: Quality::Low,
            band: false,
        }
    }

    fn meter(&self) -> f32 {
        self.band.meter_db.unwrap_or_default() as f32
    }

    fn obstacle(&self, hz: f64, mode: Mode, width: Option<f64>) -> Option<Obstacle> {
        if !self.open.allow(hz, mode, width) {
            return Some(Obstacle::Closed);
        }
        let is_received = self.row.as_ref().is_some_and(|(row, _)| {
            let width = row.high() - row.low;
            is_received(hz, row.low + width / 2.0, width, mode)
        });
        (!is_received).then_some(Obstacle::Outside)
    }

    fn fulfil(&self, seat: &mut Seat, wish: Wish, since: Instant, radio: &mut dyn Radio) {
        let mut problem = self.obstacle(wish.frequency, wish.mode, wish.width);
        if problem.is_none() && wish.sound {
            let wanted = Wanted {
                gain: Gain::Auto,
                frequency: wish.frequency,
                mode: wish.mode,
                // The radio does not know what the owner has measured.
                squelch_db: wish.squelch_db.map(|db| db - self.meter()),
                processing: wish.processing,
                ..self.home_wanted(Gain::Auto)
            };
            if !radio.want(seat.who, &wanted, false) {
                problem = Some(Obstacle::Outside);
            }
        }
        match problem {
            None => {
                if !wish.sound {
                    radio.forget(seat.who);
                    seat.waves.clear();
                } else if wish.back.0 != seat.back {
                    let ago = wish.back.1.clamp(0.0, self.rewind.as_secs_f64());
                    let ago = Duration::try_from_secs_f64(ago).unwrap_or_default();
                    radio.rewind(seat.who, Some(ago).filter(|ago| !ago.is_zero()));
                    seat.waves.clear();
                }
                seat.back = wish.back.0;
                if !seat.encoder.fits(wish.quality(), wish.mode) {
                    seat.encoder = Encoder::new(wish.quality(), wish.mode);
                    seat.waves.clear();
                }
                seat.now = Some(wish);
            }
            // The rest of the wish has nothing to do with the frequency.
            Some(problem) => {
                if let Some(now) = &mut seat.now {
                    now.look = wish.look.clone();
                }
                // Without a picture nobody knows yet what the radio receives.
                let may_come = self.row.is_none() || since.elapsed() < PATIENCE;
                if problem == Obstacle::Outside && may_come {
                    seat.next = Some((wish, since));
                    return;
                }
                let why = match problem {
                    Obstacle::Closed => "closed",
                    Obstacle::Outside => "outside",
                };
                seat.refused = (seat.refused.0 + 1, why);
            }
        }
    }

    /// Makes it as narrow as the owner wants it, and its levels right.
    fn finish(&self, row: &mut Row) {
        if self.band.width < f64::from(self.band.sample_rate) {
            row.narrow(self.band.width);
        }
        if let Some(db) = self.band.meter_db {
            row.levels.iter_mut().for_each(|l| *l += db as f32);
        }
    }

    /// Gives everybody their sound and their piece of the picture.
    pub fn serve(&mut self, radio: &mut dyn Radio, views: &[View]) {
        if self.is_empty() {
            if let Some(stations) = self.telegraph.read(radio, false, &self.open) {
                self.posts.decodes.keep_morse(stations);
            }
            self.row = None;
            return;
        }
        let mut fresh = false;
        for view in views {
            if let Some(mut row) = self.picture.add(view) {
                self.finish(&mut row);
                if let Some(signals) = self.signals.add(&row) {
                    self.peek
                        .keep(self.signals.mean().unwrap_or(&row), &signals);
                    let all: Vec<Value> = signals.iter().map(Signal::json).collect();
                    self.news = Some(json!({"type": "signals", "signals": all}).to_string());
                    let news = self
                        .news
                        .iter()
                        .flat_map(|n| self.seats.iter().map(move |s| (s, n)));
                    news.for_each(|(seat, news)| seat.say(news));
                }
                self.row = Some((row, Instant::now()));
                fresh = true;
            }
        }
        let reads = !self.seats.is_empty() || self.posts.is_asked();
        if let Some(stations) = self.telegraph.read(radio, reads, &self.open) {
            self.posts.decodes.keep_morse(stations);
            let news = json!({"type": "morse", "stations": stations}).to_string();
            self.seats.iter().for_each(|seat| seat.say(&news));
        }
        let decodes = self.posts.read(radio);
        if !decodes.is_empty() {
            let news = json!({"type": "decodes", "decodes": decodes}).to_string();
            self.seats.iter().for_each(|seat| seat.say(&news));
        }
        let row = self.row.as_ref();
        let state = row.map(|(row, since)| {
            json!({
                "type": "state",
                "ready": since.elapsed() < DEAF,
                "low": row.low,
                "high": row.high(),
                "open": self.open.within(row.low, row.high()),
                "home": self.home != Home::Away,
                "listeners": self.seats.len(),
            })
        });
        let state = state.unwrap_or_else(
            || json!({"type": "state", "ready": false, "listeners": self.seats.len()}),
        );
        let meter = self.meter();
        for seat in &mut self.seats {
            let mut heard = radio.hear(seat.who);
            heard.level_db += meter;
            seat.ago = heard.ago;
            seat.hear(heard, &self.open);
            if fresh && let Some((row, _)) = row {
                seat.see(row);
            }
            let is_new = seat.told.is_empty();
            seat.tell(state.clone());
            if is_new && let Some(news) = &self.news {
                seat.say(news);
            }
        }
    }
}

/// The one of these gains in tenths of a dB that comes closest.
fn step(gains: &[i32], count: usize, db: f64) -> Gain {
    let away = |i: &usize| (f64::from(gains[*i]) / 10.0 - db).abs();
    let closest = (0..gains.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
    match closest {
        Some(i) => Gain::Step(i),
        // It only says how many there are.
        None if count == 0 => Gain::Auto,
        None => Gain::Step((db.max(0.0) as usize).min(count - 1)),
    }
}

/// Which band the page has to ask for now.
fn moved(to: usize) -> String {
    json!({"type": "moved", "band": to}).to_string()
}

impl Seat {
    /// If the network is too slow it is left out.
    fn say(&self, text: &str) {
        let _ = self.visitor.out.try_send(Message::text(text));
    }

    fn tell(&mut self, mut state: Value) {
        if let Some(now) = &self.now {
            state["frequency"] = json!(now.frequency);
            state["mode"] = json!(now.mode.label());
        }
        state["refused"] = json!(self.refused);
        state["ago"] = json!(self.ago.map(|ago| ago.as_secs_f32().round()));
        let state = state.to_string();
        if state != self.told
            && self
                .visitor
                .out
                .try_send(Message::text(state.clone()))
                .is_ok()
        {
            self.told = state;
        }
    }

    fn see(&mut self, row: &Row) {
        let Some(look) = self.now.as_ref().and_then(|now| now.look.as_ref()) else {
            return;
        };
        self.rows += 1;
        let out = &self.visitor.out;
        if self.rows.is_multiple_of(look.every) && WAITING - out.capacity() <= AHEAD {
            let piece = piece(row, look.low, look.high, look.count);
            let _ = out.try_send(Message::binary(piece));
        }
    }

    fn hear(&mut self, mut heard: Heard, open: &Ranges) {
        let Some(now) = self.now.as_ref().filter(|now| now.sound) else {
            return;
        };
        // It was looked at before. This is only for the case that it was forgotten somewhere.
        if !open.allow(now.frequency, now.mode, now.width) {
            heard.sound.clear();
        }
        let waves = &mut self.waves;
        self.encoder.encode(&heard.sound, |wave| waves.push(wave));
        // Two together, because each message costs as much as half of a wave.
        while self.waves.len() >= 2 {
            let mut message = vec![SOUND, heard.open.into()];
            message.extend(((heard.level_db * 10.0) as i16).to_le_bytes());
            self.waves.drain(..2).for_each(|w| write(&w, &mut message));
            let _ = self.visitor.out.try_send(Message::binary(message));
        }
    }
}

/// One of so many samples, where the code begins, how many bytes follow, and these. Zero in front is silence.
fn write(wave: &Wave, out: &mut Vec<u8>) {
    match wave {
        Wave::Silence(count) => {
            out.extend([0, 0, 0, 0]);
            out.extend(count.to_le_bytes());
        }
        Wave::Small {
            every,
            start,
            step,
            codes,
        } => {
            out.extend([*every, *step]);
            out.extend(start.to_le_bytes());
            out.extend((codes.len() as u16).to_le_bytes());
            out.extend(codes);
        }
        // Only for the best quality, which visitors do not get.
        Wave::Plain(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wishes_and_ignores_nonsense() {
        let wish = Wish::read(
            r#"{"frequency": 7090000.4, "mode": "LSB", "width": 1e9, "sound": true, "agc": "fast",
            "notch": true, "look": {"low": 7e6, "high": 7.1e6, "count": 800, "every": 0}}"#,
        )
        .unwrap();
        assert_eq!((wish.frequency, wish.mode), (7.09e6, Mode::Lsb));
        assert_eq!(wish.width, Some(6000.0));
        assert_eq!(wish.processing.agc, Agc::Fast);
        assert!(wish.processing.notch.is_some() && wish.squelch_db.is_none());
        assert_eq!(wish.look.unwrap().every, 1);
        for text in [
            "",
            "[]",
            "{}",
            r#"{"mode": "LSB"}"#,
            r#"{"frequency": 1, "mode": "X"}"#,
        ] {
            assert_eq!(Wish::read(text), None);
        }
    }

    #[test]
    fn takes_the_closest_gain() {
        let gains = [0, 90, 140, 496];
        assert_eq!(step(&gains, 4, 12.0), Gain::Step(2));
        assert_eq!(step(&gains, 4, 99.0), Gain::Step(3));
        assert_eq!(step(&[], 4, 99.0), Gain::Step(3));
        assert_eq!(step(&[], 0, 10.0), Gain::Auto);
    }
}
