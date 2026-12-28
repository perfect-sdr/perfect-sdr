// SPDX-License-Identifier: MPL-2.0

//! A text that is made into a signal while more of it is typed. What is not in the signal yet can still be changed.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use perfect_sdr_dsp::digital::Sender;
use perfect_sdr_engine::SoundFeed;

use super::code::{Keying, first_sign};

/// Samples that are made ahead.
pub const AHEAD: usize = 19_200;
/// The signal is made in pieces of so many samples, and before each one the next letters are handed over.
const PIECE: usize = 480;

/// What makes the signal.
pub enum Maker {
    Data(Sender),
    Code(Keying),
}

impl Maker {
    /// Letters it has to know ahead: some modes put several into one block.
    fn needs(&self) -> usize {
        match self {
            Self::Code(_) => 1,
            Self::Data(sender) => match sender.mode().family() {
                "PSK" | "QPSK" | "RTTY" | "MFSK" | "DominoEX" | "THOR" | "MT63" | "Hell" => 2,
                _ => 8,
            },
        }
    }

    fn waiting(&self) -> usize {
        match self {
            Self::Data(sender) => sender.waiting(),
            Self::Code(keying) => keying.waiting(),
        }
    }

    fn finish(&mut self) {
        match self {
            Self::Data(sender) => sender.finish(),
            Self::Code(keying) => keying.finish(),
        }
    }

    fn take(&mut self, count: usize) -> Vec<f32> {
        match self {
            Self::Data(sender) => sender.take(count),
            Self::Code(keying) => keying.take(count),
        }
    }
}

pub struct Typed {
    maker: Maker,
    /// Sent before the text.
    lead: VecDeque<f32>,
    /// Letters that the maker does not have yet.
    rest: VecDeque<char>,
    /// The signal goes on without letters.
    pub holds: bool,
    pub is_paused: bool,
    /// Nothing more can be added.
    is_closed: bool,
    pub is_done: bool,
    /// The transmission is gone.
    is_over: bool,
}

impl Typed {
    fn new(maker: Maker, lead: Vec<f32>, text: &str) -> Self {
        Self {
            maker,
            lead: lead.into(),
            rest: text.chars().collect(),
            holds: false,
            is_paused: false,
            is_closed: false,
            is_done: false,
            is_over: false,
        }
    }

    /// Adds text. Gives back whether there is still a signal for it.
    pub fn push(&mut self, text: &str) -> bool {
        if self.is_closed {
            return false;
        }
        self.rest.extend(text.chars());
        true
    }

    /// Letters that are not in the signal yet.
    pub fn left(&self) -> usize {
        self.rest.len() + self.maker.waiting()
    }

    /// Takes back what can still be taken back.
    pub fn take_rest(&mut self) -> String {
        self.rest.drain(..).collect()
    }

    /// Takes the last letter back if it was not sent yet.
    pub fn take_last(&mut self) -> Option<char> {
        self.rest.pop_back()
    }

    fn hand_over(&mut self) {
        while !self.rest.is_empty() && self.maker.waiting() < self.maker.needs() {
            match &mut self.maker {
                Maker::Data(sender) => {
                    let letter = self.rest.pop_front().unwrap_or(' ');
                    sender.push(letter.encode_utf8(&mut [0; 4]));
                }
                Maker::Code(keying) => {
                    let count = first_sign(&self.rest).min(self.rest.len());
                    let sign: String = self.rest.drain(..count).collect();
                    keying.push(&sign);
                }
            }
        }
    }

    /// The next part of the sound.
    fn make(&mut self, room: usize) -> Vec<f32> {
        let count = room.min(self.lead.len());
        let mut sound: Vec<f32> = self.lead.drain(..count).collect();
        while sound.len() < room && !self.is_done {
            self.hand_over();
            let is_empty = self.left() == 0;
            if is_empty && !self.holds && !self.is_paused && !self.is_closed {
                self.maker.finish();
                self.is_closed = true;
            }
            let count = PIECE.min(room - sound.len());
            let piece = self.maker.take(count);
            self.is_done = piece.len() < count;
            sound.extend(piece);
        }
        sound
    }
}

/// The side of the app. Without it the signal ends.
pub struct Writer(Arc<Mutex<Typed>>);

impl Writer {
    pub fn lock(&self) -> MutexGuard<'_, Typed> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.lock().is_over = true;
    }
}

pub enum Sink {
    Feed(SoundFeed),
    Live(rtrb::Producer<f32>),
}

impl Sink {
    /// So many samples may come now. `None` if nobody listens any more.
    fn room(&self) -> Option<usize> {
        match self {
            Self::Feed(feed) => Some(AHEAD.saturating_sub(feed.waiting())),
            Self::Live(live) => (!live.is_abandoned()).then(|| live.slots()),
        }
    }

    fn push(&mut self, sound: Vec<f32>) {
        match self {
            Self::Feed(feed) => feed.push(&sound),
            Self::Live(live) => {
                for sample in sound {
                    let _ = live.push(sample);
                }
            }
        }
    }
}

/// Makes the signal as fast as it is sent, until its end.
fn write(typed: Arc<Mutex<Typed>>, mut sink: Sink) {
    while let Some(room) = sink.room() {
        {
            let mut typed = typed.lock().unwrap_or_else(PoisonError::into_inner);
            if typed.is_over {
                break;
            }
            let sound = typed.make(room);
            sink.push(sound);
            if typed.is_done {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Sink::Feed(feed) = &sink {
        feed.end();
    }
}

/// Begins to make the signal of a text. `lead` is sent before it.
pub fn writing(maker: Maker, lead: Vec<f32>, text: &str, sink: Sink) -> Writer {
    let typed = Arc::new(Mutex::new(Typed::new(maker, lead, text)));
    let shared = typed.clone();
    std::thread::spawn(move || write(shared, sink));
    Writer(typed)
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::Complex32;
    use perfect_sdr_dsp::digital::Receiver;
    use perfect_sdr_dsp::morse::{Decoder, Style};

    use perfect_sdr_engine::DigitalMode;

    use super::*;

    fn data(name: &str, is_mirrored: bool) -> Maker {
        let mode = DigitalMode::from_label(name).unwrap();
        Maker::Data(Sender::new(mode, 1_500.0, is_mirrored))
    }

    fn code(hz: Option<f64>) -> Maker {
        Maker::Code(Keying::new(Style::new(25.0), hz))
    }

    /// What a receiver reads in this sound.
    fn read(name: &str, is_mirrored: bool, sound: &[f32]) -> String {
        let mode = DigitalMode::from_label(name).unwrap();
        let hz = if is_mirrored { -1_500.0 } else { 1_500.0 };
        let mut receiver = Receiver::new(mode, hz, false);
        let sound: Vec<_> = sound.iter().map(|x| Complex32::new(*x, 0.0)).collect();
        let end = vec![Complex32::default(); 24_000];
        let parts = sound.chunks(960).chain(end.chunks(960));
        parts.for_each(|part| receiver.process(part));
        receiver.reading().text.clone()
    }

    fn read_code(sound: &[f32]) -> String {
        let mut decoder = Decoder::new();
        let end = vec![0.0; 96_000];
        let parts = sound.chunks(960).chain(end.chunks(960));
        parts.for_each(|part| decoder.process(part));
        decoder.reading().text.clone()
    }

    /// Takes sound out until there are so many seconds or it ends, however long that takes.
    fn take(output: &mut rtrb::Consumer<f32>, seconds: f64) -> Vec<f32> {
        let (mut sound, count) = (Vec::new(), (seconds * 48_000.0) as usize);
        while sound.len() < count {
            // Asked first, because the last sound may come just before the end.
            let is_over = output.is_abandoned();
            match output.pop() {
                Ok(x) => sound.push(x),
                Err(_) if is_over => break,
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        sound
    }

    #[test]
    fn a_text_goes_on_while_somebody_types() {
        // The lower sideband turns the signal around once more.
        for (name, is_mirrored) in [("PSK125", false), ("RTTY 75", false), ("RTTY 75", true)] {
            let (input, mut output) = rtrb::RingBuffer::new(AHEAD);
            let maker = data(name, is_mirrored);
            let writer = writing(maker, Vec::new(), "CQ DE Q1ABC", Sink::Live(input));
            writer.lock().holds = true;
            // Longer than the text alone.
            let mut sound = take(&mut output, 6.0);
            assert_eq!(sound.len(), 6 * 48_000, "{name}");
            assert!(writer.lock().push("\nAND MORE TEXT"));
            writer.lock().holds = false;
            let rest = take(&mut output, 60.0);
            assert!(rest.len() < 60 * 48_000, "{name} does not end");
            assert!(writer.lock().is_done && !writer.lock().push("LATE"));
            sound.extend(rest);
            let text = read(name, is_mirrored, &sound);
            assert!(text.contains("CQ DE Q1ABC"), "{name}: {text}");
            assert!(text.contains("AND MORE TEXT"), "{name}: {text}");
        }
    }

    #[test]
    fn a_pause_gives_back_what_was_not_sent() {
        for (name, maker) in [("PSK125", data("PSK125", false)), ("", code(Some(700.0)))] {
            let text = "FIRST PART AND A SECOND ONE THAT IS WRONG";
            let mut typed = Typed::new(maker, Vec::new(), text);
            let mut sound = typed.make(96_000);
            let left = typed.left();
            assert!((1..text.len()).contains(&left), "{name}: {left}");
            typed.is_paused = true;
            let rest = typed.take_rest();
            assert!(
                text.ends_with(&rest) && rest.len() + 3 > left,
                "{name}: {rest}"
            );
            // The signal stays, and nothing more of the text is in it.
            let pause = typed.make(96_000);
            assert_eq!((pause.len(), typed.left()), (96_000, 0));
            sound.extend(pause);
            typed.is_paused = false;
            assert!(typed.push(&rest.replace("WRONG", "RIGHT")));
            sound.extend(typed.make(60 * 48_000));
            assert!(typed.is_done && typed.left() == 0);
            let heard = match name {
                "" => read_code(&sound),
                name => read(name, false, &sound),
            };
            assert!(
                heard.contains("RIGHT") && !heard.contains("WRONG"),
                "{heard}"
            );
            let start = heard.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(start.contains("FIRST"), "{heard}");
        }
    }

    #[test]
    fn letters_are_counted_until_they_are_sent() {
        for (name, needs) in [("PSK31", 2), ("Olivia 8/500", 8), ("RTTY 45", 2)] {
            let mut typed = Typed::new(data(name, false), vec![0.0; 1_000], "ABCDEFGHIJKLMNOP");
            assert_eq!(typed.left(), 16);
            // What comes before the text is no letter.
            assert_eq!(typed.make(1_000), vec![0.0; 1_000]);
            assert_eq!(typed.left(), 16);
            let mut before = 16;
            let mut held = 0;
            while !typed.is_done {
                typed.make(4_800);
                let left = typed.left();
                assert!(left <= before, "{name}");
                before = left;
                held = held.max(left - typed.rest.len());
            }
            assert_eq!(before, 0);
            assert!(held <= needs, "{name}: {held}");
        }
    }

    #[test]
    fn the_last_letter_can_be_taken_back() {
        let mut typed = Typed::new(code(None), Vec::new(), "CQ TESTX");
        assert_eq!(typed.take_last(), Some('X'));
        assert_eq!(typed.left(), 7);
        let key = typed.make(usize::MAX);
        let tone = |(i, k): (usize, &f32)| k * (i as f32 * 0.091_63).sin();
        let sound: Vec<f32> = key.iter().enumerate().map(tone).collect();
        assert_eq!(read_code(&sound).trim(), "CQ TEST");
        assert_eq!(typed.take_last(), None);
    }

    #[test]
    fn fast_modes_get_their_letters_in_time() {
        let text = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG ".repeat(4);
        for name in ["PSK500", "MT63-2000 short", "Contestia 4/500"] {
            let mode = DigitalMode::from_label(name).unwrap();
            let alone = perfect_sdr_dsp::digital::sound(mode, &text, 1_500.0).len();
            let mut typed = Typed::new(data(name, false), Vec::new(), &text);
            let mut count = 0;
            while !typed.is_done {
                count += typed.make(AHEAD).len();
            }
            // One symbol without a letter may be at the end.
            assert!(
                count < alone + alone / 20 + 24_000,
                "{name}: {count} {alone}"
            );
        }
    }
}
