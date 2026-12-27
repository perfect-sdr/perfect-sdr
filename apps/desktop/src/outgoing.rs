// SPDX-License-Identifier: MPL-2.0

//! What is sent from the strips below the waterfall and from the screen for pictures: Morse code, text in the digital
//! modes, packets and pictures.
//!
//! It leaves through [`Station::send_message`] or, with a transceiver, [`Station::send_over`] and the keyers beside it. So
//! it stays in a recording until a person allows one of them to transmit.
//!
//! The text that is being sent is in two places: [`Outgoing::said`] has all that was handed over, and the field [`TEXT`]
//! what is still typed. `stream.rs` makes the signal and knows how much of it is out, `pane.rs` draws both.

mod aprs;
mod code;
mod lead;
pub mod options;
mod pane;
mod repeat;
mod stream;
mod tone;

use std::path::Path;
use std::time::Instant;

use perfect_sdr_dsp::digital::{Sender, can_send};
use perfect_sdr_engine::{DigitalMode, DigitalWork, Message, PacketWay, SoundFeed, Voice};
use serde_json::{Value, json};

use crate::choice::At;
use crate::digital;
use crate::ft8::send::DATA;
use crate::records::FileWish;
use crate::station::*;
use crate::transceiver::send::{ALLOWED, DATA_KEY, SOUND};
use crate::transmit::is_ham;

use code::{Keying, has_code};
use options::{BEEP, LETTERS, MORSE_BY, REPEAT, TONES};
use stream::{AHEAD, Maker, Sink, Writer, writing};

pub use options::HELP;
pub use pane::KEYS;

/// The fields for what is typed.
pub const TEXT: &str = "Text to send";
pub const TO: &str = "APRS message to";
pub const STOP: &str = "Stop sending";
pub const PLACE: &str = "Send APRS position";
pub const PAUSE: &str = "Pause sending";
pub const AGAIN: &str = "Send again";
pub const FILE: &str = "Send a text file";

/// The tones that every transmitter lets through.
const SENT: (f64, f64) = (300.0, 2_700.0);
/// The names that radios have for FM with sound from a computer.
const DATA_FM: [&str; 6] = ["FM-D", "DATA-FM", "PKTFM", "FM-DATA", "DATA-FM-N", "FMN-D"];
/// The names of the mode in which a wire keys the two tones of RTTY.
const FSK: [&str; 7] = [
    "RTTY", "FSK", "RTTY-L", "RTTY-LSB", "FSK-L", "RTTY-U", "RTTYR",
];
/// Such a radio shows the upper of the two tones, which is so far above the middle.
const ABOVE: f64 = 85.0;
/// The transceiver may stand so many Hz beside what was asked for.
const NEAR: f64 = 20.0;
/// Ticks until the transceiver has to stand there, and until it may be asked for it.
const PATIENCE: u64 = 120;
const EARLY: u64 = 4;
/// While something stands in the field the signal goes on, for so many ticks after the last letter.
const TYPING: u64 = 600;
/// The same where every letter leaves at once.
const LISTENING: u64 = 120;
/// A keyer needs so many ticks to tell that it has begun.
const BEGINNING: u64 = 40;
/// A text file is not longer, in bytes.
const LARGEST: u64 = 50_000;

/// Where it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Into a recording.
    Test,
    /// To the antenna of an SDR.
    Air,
    /// To the transceiver.
    Radio,
}

/// What takes a text on this way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    /// The app makes the signal.
    Sound,
    /// The keyer in the transceiver.
    Own,
    /// A keyer or a line beside it.
    Keyer,
    /// The line for true FSK.
    Fsk,
}

/// How a macro is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keep {
    /// The signal goes on after the text until somebody ends it.
    pub stays_keyed: bool,
    pub starts_new_line: bool,
    /// What stands in the field is thrown away before.
    pub erases: bool,
}

/// The kind of signal a text becomes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Data {
        mode: DigitalMode,
        /// The tone in the middle of the signal.
        hz: f64,
        is_mirrored: bool,
    },
    /// Morse code with the carrier itself.
    Code,
    /// Morse code as a tone in a sideband.
    Tones { hz: f64 },
}

/// What is to be sent.
pub enum Load {
    Text { signal: Signal, text: String },
    Sound(Vec<f32>),
}

/// How a text joins what is being sent.
#[derive(Clone, Copy, Default)]
struct Manner {
    /// The signal goes on without text until somebody ends it.
    stays: bool,
    /// It goes on right behind the last letter.
    joins: bool,
}

struct Run {
    /// In a few words.
    what: String,
    way: Way,
    channel: Channel,
    from: Screen,
    /// The kind of text, `None` for sound.
    signal: Option<Signal>,
    /// What waits until the transceiver is at its frequency.
    waits: Option<(Load, f64, u64)>,
    writer: Option<Writer>,
    /// The signal goes on without text until somebody ends it.
    stays: bool,
    is_paused: bool,
    /// Where the transceiver has to go back to, because it stands elsewhere only for this.
    back: Option<(f64, Mode)>,
    /// The tick and the time at which it began.
    since: u64,
    began: Instant,
}

#[derive(Default)]
pub struct Outgoing {
    run: Option<Run>,
    /// Text for afterwards.
    queue: Vec<String>,
    /// What was sent last or is being sent, and what stood there before the words in braces were filled in.
    said: String,
    asked: String,
    /// The fields and the buttons are shown.
    pub is_open: bool,
    /// The length of what is typed, and the tick at which it changed.
    typing: (usize, u64),
    /// Somebody put a text into the field that must not leave by itself.
    is_put: bool,
    /// The last packet, as programs for APRS write it.
    packet: Option<String>,
    /// Of the last APRS message.
    number: u32,
    /// The own place in the band, and the station that is answered in it: a receiver and a frequency.
    tone: Option<tone::Own>,
    aim: Option<(u64, f64)>,
    timer: repeat::Timer,
    /// Until this tick the transceiver goes back to where it was.
    returns: Option<u64>,
}

impl Station {
    /// The way of the next thing that is sent. An SDR that may send goes first.
    pub fn outgoing_way(&self) -> Way {
        let has_radio = || self.has_own_transceiver() || self.sends_with_keyer();
        match self.sends_on_air() {
            true => Way::Air,
            false if self.is_on(ALLOWED) && has_radio() => Way::Radio,
            false => Way::Test,
        }
    }

    /// Whether Morse code goes to a keyer that needs nothing of the transceiver.
    fn sends_with_keyer(&self) -> bool {
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        rx.is_some_and(|r| r.mode == Mode::Cw) && self.keyer_way().is_some()
    }

    pub fn is_outgoing(&self) -> bool {
        self.outgoing.run.is_some()
    }

    /// Whether something is sent now or will be by itself, so that Escape ends it.
    pub fn has_outgoing(&self) -> bool {
        self.is_outgoing() || self.is_on(REPEAT)
    }

    /// Whether the transceiver stands elsewhere than the receiver only to send, so that neither may follow the other.
    pub fn holds_transceiver(&self) -> bool {
        self.outgoing.returns.is_some()
            || self.outgoing.run.as_ref().is_some_and(|r| r.back.is_some())
    }

    /// Begins to send this from the receiver of a screen.
    pub fn send_load(&mut self, what: String, load: Load, from: Screen) -> Result<(), String> {
        if self.is_outgoing() || self.is_testing() || self.is_over() {
            return Err("Something is being sent already".into());
        }
        let way = self.outgoing_way();
        let mut run = Run {
            what,
            way,
            channel: Channel::Sound,
            from,
            signal: match &load {
                Load::Text { signal, .. } => Some(*signal),
                Load::Sound(_) => None,
            },
            waits: None,
            writer: None,
            stays: false,
            is_paused: false,
            back: None,
            since: self.ticks,
            began: Instant::now(),
        };
        if way == Way::Radio {
            run.channel = self.channel_of(run.signal)?;
            match run.channel {
                // It may be all there is, without a connection to the radio itself.
                Channel::Keyer if !self.has_transceiver() => {
                    self.check_place(from)?;
                    self.start_over(&mut run, load)?;
                }
                _ => {
                    let (hz, load) = self.tune_to_send(&mut run, load)?;
                    run.waits = Some((load, hz, self.ticks));
                }
            }
        } else {
            run.writer = self.at(At::On(from), |s| s.start_load(load))?;
        }
        self.outgoing.run = Some(run);
        Ok(())
    }

    /// What makes the signal of a text.
    fn maker(&mut self, signal: Signal) -> (Maker, Vec<f32>) {
        let opening = self.take_opening();
        let keying = |hz| Maker::Code(Keying::new(self.morse_style(), hz));
        match signal {
            Signal::Code => (keying(None), Vec::new()),
            Signal::Tones { hz } => (keying(Some(hz)), Vec::new()),
            Signal::Data {
                mode,
                hz,
                is_mirrored,
            } => {
                let sender = Sender::new(mode, hz, is_mirrored);
                (
                    Maker::Data(sender),
                    self.lead(opening, mode, hz, is_mirrored),
                )
            }
        }
    }

    /// Into a recording or on the air, as the transmitter is set.
    fn start_load(&mut self, load: Load) -> Result<Option<Writer>, String> {
        let mut writer = None;
        let message = match load {
            Load::Sound(sound) => Message::Sound(sound.into()),
            Load::Text {
                signal: Signal::Code,
                text,
            } if !self.takes_key() => Message::Morse(text, self.morse_style()),
            Load::Text { signal, text } => {
                let feed = match signal {
                    Signal::Code => SoundFeed::key(),
                    _ => SoundFeed::tones(),
                };
                let (maker, lead) = self.maker(signal);
                writer = Some(writing(maker, lead, &text, Sink::Feed(feed.clone())));
                Message::Stream(feed)
            }
        };
        self.send_message(message)?;
        Ok(writer)
    }

    /// What sends this with the transceiver.
    fn channel_of(&self, signal: Option<Signal>) -> Result<Channel, String> {
        let has_keyer = self.transceiver.status.portrait.morse;
        match signal {
            Some(Signal::Code) if self.wants_own_keyer() => match has_keyer {
                true => Ok(Channel::Own),
                false => Err("This transceiver cannot be given text to send in Morse code".into()),
            },
            Some(Signal::Code) if self.option(MORSE_BY) == TONES => Ok(Channel::Sound),
            Some(Signal::Code) if self.keyer_way().is_some() => Ok(Channel::Keyer),
            Some(Signal::Code) if has_keyer => Ok(Channel::Own),
            Some(Signal::Code) if self.text(SOUND).is_empty() => Err(
                "This transceiver cannot be given text to send in Morse code. Choose its sound card, then it is sent as tones".into(),
            ),
            // The line knows only the usual shift.
            Some(Signal::Data { mode, .. })
                if mode.family() == "RTTY" && !mode.label().contains('/') && self.fsk_way() =>
            {
                Ok(Channel::Fsk)
            }
            _ => Ok(Channel::Sound),
        }
    }

    /// The frequency and the mode of the receiver that belongs to what is sent.
    fn check_place(&self, from: Screen) -> Result<(f64, Mode), String> {
        let rx = self.receivers.get(self.selected_on(from));
        let rx = rx.ok_or("Connect a radio first")?;
        let hz = self.on_air(rx);
        match is_ham(hz) {
            // Behind a transverter the radio stands where the receiver does.
            true => Ok((hz - self.lift(), rx.mode)),
            false => Err("Outside the ham bands, so nothing is sent".into()),
        }
    }

    /// Brings the transceiver to the frequency of the receiver. Gives back the frequency and what is to be sent there.
    fn tune_to_send(&mut self, run: &mut Run, load: Load) -> Result<(f64, Load), String> {
        self.can_send_over()?;
        let (hz, mode) = self.check_place(run.from)?;
        let load = match (run.channel, load) {
            (Channel::Own | Channel::Keyer, load) => {
                self.set_transceiver(Some(hz), Some(Mode::Cw))?;
                return Ok((hz, load));
            }
            (Channel::Fsk, load) => {
                let Some(Signal::Data { hz: tone, .. }) = run.signal else {
                    return Ok((hz, load));
                };
                let middle = if mode == Mode::Lsb {
                    hz - tone
                } else {
                    hz + tone
                };
                self.set_transceiver(Some(middle + ABOVE), None)?;
                self.choose_data_mode(&FSK)?;
                run.back = Some((hz, mode));
                return Ok((middle + ABOVE, load));
            }
            // The carrier becomes a tone above a dial that is lower.
            (Channel::Sound, Load::Text { signal, text }) if signal == Signal::Code => {
                let tone = self.morse_pitch();
                let signal = Signal::Tones { hz: tone };
                self.set_transceiver(Some(hz - tone), Some(Mode::Usb))?;
                self.choose_data_mode(&DATA)?;
                run.back = Some((hz, mode));
                return Ok((hz - tone, Load::Text { signal, text }));
            }
            (Channel::Sound, load) => load,
        };
        self.set_transceiver(Some(hz), Some(mode))?;
        match mode {
            Mode::Usb => self.choose_data_mode(&DATA)?,
            Mode::Nfm => self.choose_data_mode(&DATA_FM)?,
            _ => {}
        }
        Ok((hz, load))
    }

    /// Puts the transceiver into the first of these modes that it has.
    fn choose_data_mode(&mut self, names: &[&'static str]) -> Result<(), String> {
        let modes = &self.transceiver.status.portrait.modes;
        let has = |name: &&&str| modes.iter().any(|m| m.eq_ignore_ascii_case(name));
        match names.iter().find(has).copied() {
            Some(name) => self.set_transceiver_mode(name),
            None => Ok(()),
        }
    }

    fn start_over(&mut self, run: &mut Run, load: Load) -> Result<(), String> {
        let (signal, text) = match load {
            Load::Sound(sound) => {
                return self.send_over(run.what.clone(), Voice::Samples(sound), None);
            }
            Load::Text { signal, text } => (signal, text),
        };
        if run.channel != Channel::Sound {
            return match text.is_empty() {
                true => Ok(()),
                false => self.hand_over(run.channel, &text),
            };
        }
        let (input, output) = rtrb::RingBuffer::new(AHEAD);
        self.send_over(run.what.clone(), Voice::Live(output), None)?;
        let (maker, lead) = self.maker(signal);
        run.writer = Some(writing(maker, lead, &text, Sink::Live(input)));
        Ok(())
    }

    /// Gives text to something that makes the signal by itself.
    fn hand_over(&mut self, channel: Channel, text: &str) -> Result<(), String> {
        match channel {
            Channel::Own => self.send_morse_over(text),
            Channel::Keyer => self.send_keyer(text),
            Channel::Fsk => self.send_fsk(text),
            Channel::Sound => Err("There is no keyer for this text".into()),
        }
    }

    /// Goes on with what is being sent. Runs with every tick.
    pub fn follow_outgoing(&mut self) {
        let length = self.text(TEXT).len();
        if length != self.outgoing.typing.0 {
            self.outgoing.typing = (length, self.ticks);
        }
        if length == 0 {
            self.outgoing.is_put = false;
        }
        self.follow_tone();
        self.send_letters();
        self.follow_run();
        self.follow_return();
        self.follow_repeating();
    }

    /// Whether the signal has to go on because somebody is typing.
    fn is_typing(&self) -> bool {
        let quiet = self.ticks.saturating_sub(self.outgoing.typing.1);
        let is_here = self.editing == Some(TEXT);
        let has_text = !self.text(TEXT).is_empty();
        is_here && (has_text && quiet < TYPING || self.is_on(LETTERS) && quiet < LISTENING)
    }

    fn follow_run(&mut self) {
        let Some(mut run) = self.outgoing.run.take() else {
            return;
        };
        if let Some((load, hz, since)) = run.waits.take() {
            return match self.begin_when_there(&mut run, load, hz, since) {
                Ok(()) => self.outgoing.run = Some(run),
                Err(why) => {
                    self.outgoing.queue.clear();
                    self.halt_macro();
                    self.end_run(&run);
                    self.say(why);
                }
            };
        }
        let is_young = self.ticks < run.since + BEGINNING;
        let runs = match (run.way, run.channel) {
            (Way::Radio, Channel::Keyer | Channel::Fsk) => {
                let state = self.keyer_state();
                run.stays || run.is_paused || is_young || state.sending || state.left > 0
            }
            (Way::Radio, Channel::Own) => run.stays || run.is_paused || self.is_over(),
            (Way::Radio, Channel::Sound) => self.is_over(),
            _ => self.is_testing(),
        };
        if runs {
            if let Some(writer) = &run.writer {
                writer.lock().holds = run.stays || self.is_typing();
            } else if matches!(run.channel, Channel::Keyer | Channel::Fsk) {
                self.hold_keyer(!run.is_paused && (run.stays || self.is_typing()));
            }
            self.outgoing.run = Some(run);
            return;
        }
        let is_whole = run.writer.as_ref().is_none_or(|w| w.lock().is_done);
        if !is_whole && run.began.elapsed().as_secs_f64() > self.longest_test() {
            self.say("The longest time for a transmission is over");
        }
        self.end_run(&run);
        drop(run);
        // Whoever ended it does not want the rest either.
        let rest = std::mem::take(&mut self.outgoing.queue).join(" ");
        if !is_whole {
            self.end_repeating();
            self.halt_macro();
        } else if !rest.is_empty() {
            let result = self.send_words(rest);
            self.or_say(result);
        }
    }

    /// Waits until the transceiver stands where it has to, and begins then.
    fn begin_when_there(
        &mut self,
        run: &mut Run,
        load: Load,
        hz: f64,
        since: u64,
    ) -> Result<(), String> {
        let waited = self.ticks.saturating_sub(since);
        let status = &self.transceiver.status;
        let is_there = status.frequency.is_some_and(|f| (f - hz).abs() <= NEAR);
        if waited > PATIENCE {
            return Err("The transceiver does not go to this frequency".into());
        }
        if waited < EARLY || !status.settled || !is_there {
            run.waits = Some((load, hz, since));
            return Ok(());
        }
        (run.since, run.began) = (self.ticks, Instant::now());
        self.start_over(run, load)
    }

    /// Brings the transceiver back to where the receiver is.
    fn end_run(&mut self, run: &Run) {
        if let Some((hz, mode)) = run.back
            && self.set_transceiver(Some(hz), Some(mode)).is_ok()
        {
            self.outgoing.returns = Some(self.ticks + PATIENCE);
        }
    }

    fn follow_return(&mut self) {
        if let Some(until) = self.outgoing.returns {
            let waited = (self.ticks + PATIENCE).saturating_sub(until);
            let is_there = waited >= EARLY && self.transceiver.status.settled;
            if is_there || self.ticks > until {
                self.outgoing.returns = None;
            }
        }
    }

    /// Ends it, and forgets what was still to be sent.
    pub fn stop_outgoing(&mut self) {
        self.halt_macro();
        self.outgoing.queue.clear();
        self.end_repeating();
        let Some(run) = self.outgoing.run.take() else {
            return;
        };
        if run.waits.is_none() {
            match (run.way, run.channel) {
                (Way::Radio, Channel::Keyer | Channel::Fsk) => self.stop_keyer(),
                (Way::Radio, _) => self.stop_over(),
                _ => self.stop_sending(),
            }
        }
        self.end_run(&run);
    }

    /// Somebody ended what is being sent, so nothing follows.
    pub fn forget_queue(&mut self) {
        self.halt_macro();
        self.outgoing.queue.clear();
    }

    /// The mode in which text is sent now, as the logbook calls it.
    pub fn mode_to_send(&self) -> &'static str {
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let is_code = matches!(
            self.digital_work(),
            DigitalWork::Morse | DigitalWork::MorseBand
        );
        match is_code || rx.is_some_and(|r| r.mode == Mode::Cw) {
            true => "CW",
            false => self.option(digital::MODE),
        }
    }

    /// The signal a text becomes with the receiver as it is.
    fn signal_to_send(&self) -> Result<Signal, String> {
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let rx = rx.ok_or("Connect a radio first")?;
        if rx.mode == Mode::Cw {
            return Ok(Signal::Code);
        }
        if !self.reads_digital() {
            return Err(format!(
                "Text is sent in CW, or in a digital mode while \"{}\" is on",
                digital::SWITCH
            ));
        }
        let mode = match self.digital_work() {
            DigitalWork::Text(mode) | DigitalWork::Band(mode) => Some(mode),
            DigitalWork::Morse | DigitalWork::MorseBand => None,
            DigitalWork::Packets(_) => return Err("Packets are sent on another way".into()),
        };
        let offset = self.send_offset(rx).ok_or(
            "Click the station you want to answer in the list first, or lock your own tone",
        )?;
        let is_beside = match rx.mode {
            Mode::Usb => offset > 0.0,
            Mode::Lsb => offset < 0.0,
            _ => return Err("Choose USB or LSB to send text".into()),
        };
        let (hz, half) = (offset.abs(), mode.map_or(50.0, |m| m.width() / 2.0));
        if !is_beside || hz - half < SENT.0 || hz + half > SENT.1 {
            return Err(format!(
                "The signal has to lie {:.0} to {:.0} Hz beside the frequency. Click there in the waterfall, or tune a little",
                SENT.0, SENT.1
            ));
        }
        Ok(match mode {
            // The lower sideband turns the signal around, and stations expect it the right way up.
            Some(mode) => Signal::Data {
                mode,
                hz,
                is_mirrored: (rx.mode == Mode::Lsb) != self.is_on(digital::REVERSED),
            },
            None => Signal::Tones { hz },
        })
    }

    /// Where the signal of a text lies beside the frequency, and whether it has to be turned around.
    pub fn tone_of_text(&self) -> Result<(f64, bool), String> {
        match self.signal_to_send()? {
            Signal::Data {
                hz, is_mirrored, ..
            } => Ok((hz, is_mirrored)),
            _ => Err("Choose a digital mode first".into()),
        }
    }

    /// Sends a text from the receiver of the Listen screen: in Morse code, or as the digital mode is set. It is added to
    /// one that is being sent.
    pub fn send_words(&mut self, text: String) -> Result<(), String> {
        self.send_text(text, Manner::default())
    }

    fn send_text(&mut self, asked: String, manner: Manner) -> Result<(), String> {
        let text = match manner.joins {
            true => asked.clone(),
            false => self.fill_in(asked.trim(), self.mode_to_send())?,
        };
        if text.is_empty() && !manner.stays {
            return Err("Type a text first".into());
        }
        if let DigitalWork::Packets(way) = self.digital_work()
            && self.mode_to_send() != "CW"
            && self.reads_digital()
        {
            let to = self.text(TO).trim().to_uppercase();
            return self.send_packet(way, &to, &text);
        }
        let signal = self.signal_to_send()?;
        let mode = match signal {
            Signal::Data { mode, .. } => Some(mode),
            _ => None,
        };
        let has_sign = |c: char| match mode {
            Some(mode) => can_send(mode, c),
            // Such as <SK>, two letters without a pause.
            None => has_code(c) || c == '<' || c == '>',
        };
        let (text, is_changed) = self.possible_text(&text, has_sign);
        if is_changed && self.is_on(BEEP) {
            self.play_tones("Beep");
        }
        let is_seen = |text: &str| text.chars().any(|c| !c.is_whitespace());
        if !manner.stays && !manner.joins && !is_seen(&text) {
            let name = mode.map_or("Morse code", |m| m.label());
            return Err(format!("{name} has no signs for this text"));
        }
        if !manner.joins {
            self.outgoing.asked = asked;
        }
        if self.is_outgoing() {
            return self.add_to_text(text, signal, manner);
        }
        let what = mode.map_or("Morse code", |m| m.label()).to_string();
        let load = Load::Text {
            signal,
            text: text.clone(),
        };
        self.send_load(what, load, self.digital_place())?;
        self.outgoing.said = text;
        if let Some(run) = &mut self.outgoing.run {
            run.stays = manner.stays;
        }
        Ok(())
    }

    /// More for what is on its way.
    fn add_to_text(&mut self, text: String, signal: Signal, manner: Manner) -> Result<(), String> {
        let is_empty = text.is_empty();
        let kind = |s: Signal| match s {
            Signal::Data { mode, .. } => Some(mode),
            _ => None,
        };
        let place = self.digital_place();
        let has_said = !self.outgoing.said.is_empty();
        let is_same = |run: &&mut Run| run.from == place && run.signal.is_some();
        let Some(run) = self.outgoing.run.as_mut().filter(is_same) else {
            return Err("Something is being sent already".into());
        };
        let is_code = run.signal.is_some_and(|s| kind(s).is_none());
        if is_code != kind(signal).is_none() {
            return Err("Something is being sent already".into());
        }
        run.stays |= manner.stays;
        if is_empty {
            return Ok(());
        }
        let is_own = run.signal.is_some_and(|s| kind(s) == kind(signal));
        let before = match (manner.joins || !has_said, is_code) {
            (true, _) => "",
            (false, true) => " ",
            (false, false) => "\n",
        };
        let more = format!("{before}{text}");
        let channel = run.channel;
        let is_added = match (&run.writer, &mut run.waits) {
            _ if !is_own => false,
            (Some(writer), _) => writer.lock().push(&more),
            (None, Some((Load::Text { text: all, .. }, ..))) => {
                all.push_str(&more);
                true
            }
            (None, _) if channel != Channel::Sound => {
                self.hand_over(channel, &more)?;
                true
            }
            _ => false,
        };
        match is_added {
            true => self.outgoing.said.push_str(&more),
            false => self.outgoing.queue.push(text),
        }
        Ok(())
    }

    /// Sends every letter as soon as it is typed, while that is wanted.
    fn send_letters(&mut self) {
        let is_paused = self.outgoing.run.as_ref().is_some_and(|r| r.is_paused);
        let is_typed = self.editing == Some(TEXT) && !self.outgoing.is_put;
        if !self.is_on(LETTERS) || !is_typed || is_paused || !self.can_write() {
            return;
        }
        let typed = self.text(TEXT);
        // A word in braces has to be complete.
        let end = match typed.rfind('{') {
            Some(at) if !typed[at..].contains('}') => at,
            _ => typed.len(),
        };
        if end == 0 || self.has_packets() {
            return;
        }
        let rest = typed[end..].to_string();
        let text = typed[..end].to_string();
        let joins = Manner {
            joins: true,
            ..Manner::default()
        };
        let result = self
            .fill_in(&text, self.mode_to_send())
            .and_then(|text| self.send_text(text, joins));
        match result {
            Ok(()) => {
                self.texts.insert(TEXT, rest);
                // An empty field is no reason to end yet.
                self.outgoing.typing = (self.text(TEXT).len(), self.ticks);
            }
            Err(why) => {
                self.on.remove(LETTERS);
                self.say(why);
            }
        }
    }

    /// Whether text leaves in packets now.
    fn has_packets(&self) -> bool {
        matches!(self.digital_work(), DigitalWork::Packets(_)) && self.mode_to_send() != "CW"
    }

    /// Sends the text of a macro, whose words in braces are filled in already or not.
    pub fn send_macro_text(&mut self, text: String, keep: Keep) -> Result<(), String> {
        if keep.erases {
            self.texts.insert(TEXT, String::new());
        }
        let is_line = keep.starts_new_line && self.is_outgoing() && self.mode_to_send() != "CW";
        // What is added to a text begins a new line anyway, but not when it goes on behind letters.
        let manner = Manner {
            stays: keep.stays_keyed,
            joins: self.is_on(LETTERS) && self.is_outgoing() && !is_line,
        };
        match manner.joins {
            true => {
                let text = self.fill_in(text.trim(), self.mode_to_send())?;
                self.send_text(format!(" {text}"), manner)
            }
            false => self.send_text(text, manner),
        }
    }

    /// Adds a text to what stands in the field, to be changed before it is sent.
    pub fn put_into_field(&mut self, text: String) {
        self.outgoing.is_open = true;
        self.outgoing.is_put = true;
        self.texts.entry(TEXT).or_default().push_str(&text);
    }

    /// Gives a text to whatever keys the transceiver: a keyer, the line for RTTY, its own keyer, or its sound card.
    pub fn text_to_radio(&mut self, text: String) -> Result<(), String> {
        if self.outgoing_way() != Way::Radio {
            return Err("Switch on Allow transmitting first".into());
        }
        self.send_words(text)
    }

    /// The button beside the field, and Enter in it.
    pub fn send_typed(&mut self) {
        self.send_field(false);
    }

    /// Sends what is typed and stays on the air after it.
    pub fn send_and_stay(&mut self) {
        self.send_field(true);
    }

    /// Goes back to receiving when all of the text is out, also if it was to stay.
    pub fn send_and_end(&mut self) {
        if let Some(run) = &mut self.outgoing.run {
            run.stays = false;
        }
        if !self.is_outgoing() || !self.text(TEXT).trim().is_empty() || self.is_paused() {
            self.send_field(false);
        }
    }

    fn send_field(&mut self, stays: bool) {
        self.outgoing.is_put = false;
        if self.is_paused() {
            if let Some(run) = &mut self.outgoing.run {
                run.stays |= stays;
            }
            return self.go_on();
        }
        let result = self.send_typed_text(self.text(TEXT).to_string(), stays);
        if result.is_ok() {
            self.texts.insert(TEXT, String::new());
        }
        self.or_say(result);
    }

    /// A text that somebody has typed. With words in it that do something it is sent as a macro.
    fn send_typed_text(&mut self, text: String, stays: bool) -> Result<(), String> {
        let stays = stays && !self.has_packets();
        if crate::macros::does_something(&text) {
            let mut one = crate::macros::typed(&text);
            one.stays |= stays;
            return self.send_macro(&one);
        }
        let manner = Manner {
            stays,
            ..Manner::default()
        };
        self.send_text(text, manner)
    }

    /// What was sent last.
    pub fn last_sent(&self) -> String {
        self.outgoing.said.clone()
    }

    // Changes on the way

    pub fn is_paused(&self) -> bool {
        self.outgoing.run.as_ref().is_some_and(|r| r.is_paused)
    }

    /// Whether the signal goes on without text.
    pub fn stays_on_air(&self) -> bool {
        self.outgoing.run.as_ref().is_some_and(|r| r.stays)
    }

    /// Pauses in the middle of the text, or goes on.
    pub fn pause_or_go_on(&mut self) {
        match self.is_paused() {
            true => self.go_on(),
            false => {
                let result = self.pause();
                self.or_say(result);
            }
        }
    }

    /// Stops in the middle of the text. What was not sent comes back into the field.
    pub fn pause(&mut self) -> Result<(), String> {
        let left = self.letters_left();
        let Some(run) = &mut self.outgoing.run else {
            return Err("Nothing is being sent".into());
        };
        if run.is_paused {
            return Ok(());
        }
        let count = match (&run.writer, run.channel, run.waits.is_some()) {
            (Some(writer), _, _) => {
                let mut typed = writer.lock();
                typed.is_paused = true;
                typed.take_rest().chars().count()
            }
            (None, Channel::Own | Channel::Keyer | Channel::Fsk, false) => left,
            _ => return Err("This cannot be paused, only stopped".into()),
        };
        run.is_paused = true;
        match run.channel {
            Channel::Own => self.stop_over(),
            Channel::Keyer | Channel::Fsk => self.stop_keyer(),
            Channel::Sound => {}
        }
        let rest = split_end(&mut self.outgoing.said, count);
        let queue = std::mem::take(&mut self.outgoing.queue);
        let typed = self.texts.entry(TEXT).or_default();
        let parts = std::iter::once(rest).chain(queue);
        let parts = parts.chain([std::mem::take(typed)]);
        let parts: Vec<String> = parts.filter(|p| !p.trim().is_empty()).collect();
        *typed = parts.join(" ");
        Ok(())
    }

    /// Sends the rest after a pause.
    pub fn go_on(&mut self) {
        let text = self.text(TEXT).to_string();
        let text = match self.fill_in(&text, self.mode_to_send()) {
            Ok(text) => text,
            Err(why) => return self.say(why),
        };
        let Some(run) = self.outgoing.run.as_mut().filter(|r| r.is_paused) else {
            return;
        };
        run.is_paused = false;
        run.since = self.ticks;
        let writer = run.writer.as_ref();
        if let Some(writer) = writer {
            writer.lock().is_paused = false;
        }
        let joins = Manner {
            joins: true,
            ..Manner::default()
        };
        let result = match text.is_empty() {
            true => Ok(()),
            false => self.send_text(text, joins),
        };
        if result.is_ok() {
            self.texts.insert(TEXT, String::new());
        }
        self.or_say(result);
    }

    /// Takes the last letter back if it is still to be sent. For backspace in an empty field.
    pub fn take_letter_back(&mut self) {
        let run = self.outgoing.run.as_ref();
        let last = run.and_then(|r| r.writer.as_ref()?.lock().take_last());
        if last.is_some() {
            self.outgoing.said.pop();
        }
    }

    /// Sends the last text once more from its start.
    pub fn send_from_start(&mut self) -> Result<(), String> {
        match self.outgoing.said.trim() {
            "" => Err("Nothing was sent yet".into()),
            said => {
                let said = said.to_string();
                let result = self.send_words(said.clone());
                // Braces would be filled in now, and there are none left.
                self.outgoing.asked = said;
                result
            }
        }
    }

    pub fn press_again(&mut self) {
        let result = self.send_from_start();
        self.or_say(result);
    }

    /// Empties the field and forgets what is not sent yet.
    pub fn clear_outgoing(&mut self) {
        self.texts.insert(TEXT, String::new());
        self.outgoing.queue.clear();
        self.outgoing.is_put = false;
        let run = self.outgoing.run.as_ref();
        let rest = run.and_then(|r| r.writer.as_ref().map(|w| w.lock().take_rest()));
        match (self.is_outgoing(), rest) {
            (_, Some(rest)) => {
                split_end(&mut self.outgoing.said, rest.chars().count());
            }
            (false, _) => self.outgoing.said.clear(),
            _ => {}
        }
    }

    pub fn choose_text_file(&mut self) {
        self.show(self.digital_place());
        self.outgoing.is_open = true;
        self.file_wish = Some(FileWish::TextToSend);
    }

    /// Puts the content of a text file into the field.
    pub fn use_text_file(&mut self, path: &Path) -> Result<(), String> {
        let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
        if size > LARGEST {
            return Err(format!(
                "This file is too long to be sent. It may have up to {} letters",
                LARGEST
            ));
        }
        let content = std::fs::read(path).map_err(|e| e.to_string())?;
        if content.contains(&0) {
            return Err("This is no text file".into());
        }
        let text = String::from_utf8_lossy(&content).replace('\r', "");
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            return Err("There is no text in this file".into());
        }
        self.put_into_field(text.replace('\t', " "));
        Ok(())
    }

    // For the screen and for programs

    /// Whether the keys of the macros send something now.
    pub fn has_memory_keys(&self) -> bool {
        self.screen == self.digital_place() && self.dialog.is_none() && self.can_write()
    }

    /// Whether the keys for sending and pausing mean the open field now.
    pub fn has_writing_keys(&self) -> bool {
        let is_used = self.outgoing.is_open || self.is_outgoing();
        is_used && self.has_memory_keys()
    }

    /// Whether the Listen screen shows a strip from which text can be sent.
    fn can_write(&self) -> bool {
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        rx.is_some_and(|rx| match rx.mode {
            Mode::Cw => true,
            Mode::Usb | Mode::Lsb => self.reads_digital(),
            Mode::Nfm => {
                let way = DigitalWork::Packets(PacketWay::Afsk1200);
                self.reads_digital() && self.digital_work() == way
            }
            _ => false,
        })
    }

    /// Opens the field for a text.
    pub fn write_text(&mut self) {
        self.show(self.digital_place());
        self.outgoing.is_open = true;
        match self.can_write() {
            true => self.edit(TEXT),
            false => self.say(format!(
                "Text is sent in CW, or in a digital mode while \"{}\" is on",
                digital::SWITCH
            )),
        }
    }

    /// Letters that still have to be sent of what was handed over.
    fn unsent_letters(&self) -> usize {
        let Some(run) = &self.outgoing.run else {
            return 0;
        };
        match (&run.writer, &run.waits, run.channel) {
            (Some(writer), ..) => writer.lock().left(),
            (None, Some((Load::Text { text, .. }, ..)), _) => text.chars().count(),
            (None, None, Channel::Own) => self.transceiver.status.morse_left,
            (None, None, Channel::Keyer | Channel::Fsk) => self.keyer_state().left,
            _ => 0,
        }
    }

    /// The same with what follows afterwards.
    pub fn letters_left(&self) -> usize {
        let queue = self.outgoing.queue.iter().map(|t| t.chars().count());
        self.unsent_letters() + queue.sum::<usize>()
    }

    /// The text that is being sent or was sent last.
    #[allow(dead_code)] // The Digital screen writes it between what is received.
    pub fn outgoing_said(&self) -> &str {
        &self.outgoing.said
    }

    /// That text in two parts: what is out, and what is still to be sent.
    fn said_parts(&self) -> (&str, &str) {
        let said = self.outgoing.said.as_str();
        said.split_at(place_before(said, self.unsent_letters()))
    }

    /// What is being sent, or where the next thing goes.
    pub fn outgoing_words(&self) -> String {
        let Some(run) = &self.outgoing.run else {
            if let Some(seconds) = self.repeats_in() {
                return format!("Sent again in {seconds} s");
            }
            return match self.outgoing_way() {
                Way::Test => "Goes into a recording".into(),
                Way::Air => "Goes on the air".into(),
                Way::Radio => "Goes out with the transceiver".into(),
            };
        };
        if run.waits.is_some() {
            return "The transceiver is being tuned".into();
        }
        if run.is_paused {
            return match run.writer.is_some() {
                true => "Paused, the signal stays on".into(),
                false => "Paused".into(),
            };
        }
        let how = match run.way {
            Way::Test => "Recording",
            _ => "On the air",
        };
        let left = match self.letters_left() {
            0 if run.stays => ", waits for text".into(),
            0 => String::new(),
            1 => ", 1 letter left".into(),
            n => format!(", {n} letters left"),
        };
        format!("{how}{left}")
    }

    /// For other programs.
    pub fn outgoing_state(&self) -> Value {
        let (sent, _) = self.said_parts();
        json!({
            "running": self.is_outgoing(),
            "what": self.outgoing.run.as_ref().map(|r| &r.what),
            "text": self.outgoing.said.replace('\n', " "),
            "sent": sent.replace('\n', " "),
            "letters_left": self.letters_left(),
            "typed": self.text(TEXT),
            "stays_on_the_air": self.stays_on_air(),
            "paused": self.is_paused(),
            "repeats": self.is_on(REPEAT),
            "repeats_in_seconds": self.repeats_in(),
            "own_tone_hz": self.own_tone(),
            "last_packet": self.outgoing.packet,
            "on_the_air": self.outgoing_way() != Way::Test,
            "status": self.outgoing_words(),
        })
    }

    /// The part of the tool for digital modes that sends.
    pub fn outgoing_command(
        &mut self,
        text: Option<String>,
        ready: Option<usize>,
        to: Option<String>,
        place: bool,
        stays: bool,
    ) -> Result<(), String> {
        if let Some(to) = to {
            self.texts.insert(TO, to.trim().to_uppercase());
        }
        if let Some(number) = ready {
            let number = number.checked_sub(1).unwrap_or(usize::MAX);
            self.send_macro_number(number)?;
        }
        if place {
            if let Some(text) = &text {
                self.texts.insert(TEXT, text.clone());
            }
            return self.send_aprs_place();
        }
        match text {
            Some(text) => self.send_typed_text(text, stays),
            None => Ok(()),
        }
    }

    /// The same for what is on its way: pause it or go on, send it again, repeat it, and the own tone.
    pub fn outgoing_change(
        &mut self,
        pauses: Option<bool>,
        again: bool,
        repeats: Option<bool>,
        tone: Option<f64>,
    ) -> Result<(), String> {
        if let Some(hz) = tone {
            match hz == 0.0 {
                true => _ = self.on.remove(options::LOCK),
                false => self.set_own_tone(hz)?,
            }
        }
        match pauses {
            Some(true) => self.pause()?,
            Some(false) => self.go_on(),
            None => {}
        }
        if again {
            self.send_from_start()?;
        }
        match repeats {
            Some(true) => _ = self.on.insert(REPEAT),
            Some(false) => self.end_repeating(),
            None => {}
        }
        Ok(())
    }
}

/// Where the last so many letters begin.
fn place_before(text: &str, letters: usize) -> usize {
    let Some(last) = letters.checked_sub(1) else {
        return text.len();
    };
    text.char_indices().rev().nth(last).map_or(0, |(i, _)| i)
}

/// Takes the last so many letters away.
fn split_end(text: &mut String, letters: usize) -> String {
    text.split_off(place_before(text, letters))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_by_letters() {
        let mut text = String::from("ab\u{e9}\ncd");
        assert_eq!(place_before(&text, 0), text.len());
        assert_eq!(place_before(&text, 99), 0);
        assert_eq!(split_end(&mut text, 4), "\u{e9}\ncd");
        assert_eq!(text, "ab");
    }
}
