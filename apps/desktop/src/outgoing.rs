// SPDX-License-Identifier: MPL-2.0

//! What is sent from the strips below the waterfall and from the screen for pictures: Morse code, text in the digital
//! modes, packets and pictures.
//!
//! It leaves through [`Station::send_message`] or, with a transceiver, [`Station::send_over`]. So it stays in a recording
//! until a person allows one of them to transmit.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gpui::{Context, Div, SharedString, Stateful, canvas, div, point, px, rgb};
use perfect_sdr_dsp::digital::Sender;
use perfect_sdr_dsp::packet::{self, Address, Packet};
use perfect_sdr_engine::{DigitalMode, DigitalWork, Message, PacketWay, SoundFeed, Voice};
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::choice::At;
use crate::digital;
use crate::ft8::send::DATA;
use crate::station::*;
use crate::theme::*;
use crate::transceiver::send::ALLOWED;
use crate::transmit::{self, is_ham};
use crate::words::prelude::*;

/// The fields for what is typed.
pub const TEXT: &str = "Text to send";
pub const TO: &str = "APRS message to";
pub const STOP: &str = "Stop sending";
pub const PLACE: &str = "Send APRS position";

pub const HELP: &[(&str, &str)] = &[
    (
        TEXT,
        "Sends what you type, in Morse code or in the chosen digital mode, at the marked place in the waterfall. Enter sends it. While it is sent you can go on typing. It goes out with an SDR while \"Send on the air\" is on, or with the transceiver while \"Allow transmitting\" is on. Without both it goes into a recording.",
    ),
    (
        TO,
        "The callsign that shall get the message, such as Q1ABC-9. Without one the text goes to everybody as your status.",
    ),
    (
        PLACE,
        "Sends the place from your grid locator as an APRS station, with the typed text as a comment. Everybody can see it on the maps in the internet.",
    ),
];

/// The tones that every transmitter lets through.
const SENT: (f64, f64) = (300.0, 2_700.0);
/// Samples that are made ahead.
const AHEAD: usize = 19_200;
/// The names that radios have for FM with sound from a computer.
const DATA_FM: [&str; 6] = ["FM-D", "DATA-FM", "PKTFM", "FM-DATA", "DATA-FM-N", "FMN-D"];
/// The transceiver may stand so many Hz beside what was asked for.
const NEAR: f64 = 20.0;
/// Ticks until the transceiver has to stand there, and until it may be asked for it.
const PATIENCE: u64 = 120;
const EARLY: u64 = 4;
/// While something stands in the field the signal goes on, for so many ticks after the last letter.
const TYPING: u64 = 600;
/// Letters of what is sent that are shown.
const SHOWN: usize = 60;
/// An APRS message is not longer.
const MESSAGE: usize = 67;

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

/// What is to be sent.
pub enum Load {
    Text {
        mode: DigitalMode,
        /// The tone in the middle of the signal.
        hz: f64,
        is_mirrored: bool,
        text: String,
    },
    Sound(Vec<f32>),
    Morse(String),
}

/// A text that is made into a signal while more of it is typed.
struct Typed {
    sender: Sender,
    /// Somebody is typing, so the signal does not end yet.
    holds: bool,
    /// Nothing more can be added.
    is_closed: bool,
    is_done: bool,
    /// The transmission is gone.
    is_over: bool,
}

/// The side of the app. Without it the signal ends.
struct Writer(Arc<Mutex<Typed>>);

impl Writer {
    fn lock(&self) -> MutexGuard<'_, Typed> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.lock().is_over = true;
    }
}

enum Sink {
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
    loop {
        let Some(room) = sink.room() else { return };
        {
            let mut typed = typed.lock().unwrap_or_else(PoisonError::into_inner);
            if typed.is_over {
                break;
            }
            if !typed.holds && !typed.is_closed && typed.sender.waiting() == 0 {
                typed.sender.finish();
                typed.is_closed = true;
            }
            let sound = typed.sender.take(room);
            typed.is_done = sound.len() < room;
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

struct Run {
    /// In a few words.
    what: String,
    way: Way,
    from: Screen,
    /// What waits until the transceiver is at its frequency.
    waits: Option<(Load, f64, u64)>,
    writer: Option<Writer>,
    is_morse: bool,
}

#[derive(Default)]
pub struct Outgoing {
    run: Option<Run>,
    /// Text for afterwards.
    queue: Vec<String>,
    /// What was sent last.
    said: String,
    /// The fields and the buttons are shown.
    pub is_open: bool,
    /// The length of what is typed, and the tick at which it changed.
    typing: (usize, u64),
    /// The last packet, as programs for APRS write it.
    packet: Option<String>,
    /// Of the last APRS message.
    number: u32,
}

/// The place as APRS writes it, with the sign for a house.
fn aprs_place(latitude: f64, longitude: f64, comment: &str) -> String {
    let part = |value: f64, digits: usize, signs: [char; 2]| {
        let hundredths = (value.abs() * 6_000.0).round() as u64;
        let (degrees, rest) = (hundredths / 6_000, hundredths % 6_000);
        let sign = signs[usize::from(value < 0.0)];
        let minutes = format!("{:02}.{:02}", rest / 100, rest % 100);
        format!("{degrees:0digits$}{minutes}{sign}")
    };
    let north = part(latitude, 2, ['N', 'S']);
    let east = part(longitude, 3, ['E', 'W']);
    format!("!{north}/{east}-{comment}")
}

/// The content of an APRS message or, to nobody, of a status.
fn aprs_text(to: &str, text: &str, number: u32) -> Result<String, String> {
    if to.is_empty() {
        return Ok(format!(">{text}"));
    }
    let to: Address = to.parse().map_err(|()| {
        format!(
            "\"{to}\" is no callsign for APRS, it has up to 6 letters and digits, such as Q1ABC-9"
        )
    })?;
    if text.chars().count() > MESSAGE {
        return Err(format!("An APRS message has up to {MESSAGE} letters"));
    }
    if text.contains(['|', '~', '{']) {
        return Err("An APRS message cannot have the signs |, ~ and {".into());
    }
    Ok(format!(":{:<9}:{text}{{{number}", to.to_string()))
}

/// A callsign without what stands before or after a slash, as packets need it.
fn bare(call: &str) -> Result<Address, String> {
    let longest = call.trim().split('/').max_by_key(|p| p.len());
    let address = longest.and_then(|c| c.parse().ok());
    address.ok_or_else(|| match call.trim() {
        "" => "Enter your callsign in Settings, Station first".into(),
        call => format!("{call} does not fit into a packet, which has 6 letters and digits"),
    })
}

impl Station {
    /// The way of the next thing that is sent. An SDR that may send goes first.
    pub fn outgoing_way(&self) -> Way {
        match self.sends_on_air() {
            true => Way::Air,
            false if self.is_on(ALLOWED) && self.has_transceiver() => Way::Radio,
            false => Way::Test,
        }
    }

    pub fn is_outgoing(&self) -> bool {
        self.outgoing.run.is_some()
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
            from,
            waits: None,
            writer: None,
            is_morse: matches!(load, Load::Morse(_)),
        };
        if way == Way::Radio {
            let hz = self.tune_to_send(&load, from)?;
            run.waits = Some((load, hz, self.ticks));
        } else {
            run.writer = self.at(At::On(from), |s| s.start_load(load))?;
        }
        self.outgoing.run = Some(run);
        Ok(())
    }

    /// Into a recording or on the air, as the transmitter is set.
    fn start_load(&mut self, load: Load) -> Result<Option<Writer>, String> {
        let mut writer = None;
        let message = match load {
            Load::Morse(text) => Message::Morse(text, self.morse_speed()),
            Load::Sound(sound) => Message::Sound(sound.into()),
            load @ Load::Text { .. } => {
                let feed = SoundFeed::tones();
                writer = Some(writing(load, Sink::Feed(feed.clone())));
                Message::Stream(feed)
            }
        };
        self.send_message(message)?;
        Ok(writer)
    }

    /// Brings the transceiver to the frequency of the receiver. Gives back the frequency.
    fn tune_to_send(&mut self, load: &Load, from: Screen) -> Result<f64, String> {
        self.can_send_over()?;
        let rx = self.receivers.get(self.selected_on(from));
        let rx = rx.ok_or("Connect a radio first")?;
        let (hz, mode) = (self.on_air(rx), rx.mode);
        if !is_ham(hz) {
            return Err("Outside the ham bands, so nothing is sent".into());
        }
        if matches!(load, Load::Morse(_)) {
            if !self.transceiver.status.portrait.morse {
                return Err("This transceiver cannot be given text to send in Morse code".into());
            }
            self.set_transceiver(Some(hz), Some(Mode::Cw))?;
            return Ok(hz);
        }
        self.set_transceiver(Some(hz), Some(mode))?;
        let modes = &self.transceiver.status.portrait.modes;
        let there = |names: &[&'static str]| {
            let mut names = names.iter();
            let has = |name: &&&str| modes.iter().any(|m| m.eq_ignore_ascii_case(name));
            names.find(has).copied()
        };
        let data = match mode {
            Mode::Usb => there(&DATA),
            Mode::Nfm => there(&DATA_FM),
            _ => None,
        };
        if let Some(name) = data {
            self.set_transceiver_mode(name)?;
        }
        Ok(hz)
    }

    fn start_over(&mut self, what: String, load: Load) -> Result<Option<Writer>, String> {
        match load {
            Load::Morse(text) => self.send_morse_over(&text).map(|()| None),
            Load::Sound(sound) => self
                .send_over(what, Voice::Samples(sound), None)
                .map(|()| None),
            load @ Load::Text { .. } => {
                let (input, output) = rtrb::RingBuffer::new(AHEAD);
                self.send_over(what, Voice::Live(output), None)?;
                Ok(Some(writing(load, Sink::Live(input))))
            }
        }
    }

    /// Goes on with what is being sent. Runs with every tick.
    pub fn follow_outgoing(&mut self) {
        let length = self.text(TEXT).len();
        if length != self.outgoing.typing.0 {
            self.outgoing.typing = (length, self.ticks);
        }
        let is_typing = self.editing == Some(TEXT)
            && length > 0
            && self.ticks < self.outgoing.typing.1 + TYPING;
        let Some(mut run) = self.outgoing.run.take() else {
            return;
        };
        if let Some((load, hz, since)) = run.waits.take() {
            let waited = self.ticks.saturating_sub(since);
            let status = &self.transceiver.status;
            let is_there = status.frequency.is_some_and(|f| (f - hz).abs() <= NEAR);
            if waited > PATIENCE {
                self.outgoing.queue.clear();
                return self.say("The transceiver does not go to this frequency");
            }
            if waited < EARLY || !status.settled || !is_there {
                run.waits = Some((load, hz, since));
            } else {
                match self.start_over(run.what.clone(), load) {
                    Ok(writer) => run.writer = writer,
                    Err(why) => {
                        self.outgoing.queue.clear();
                        return self.say(why);
                    }
                }
            }
            self.outgoing.run = Some(run);
            return;
        }
        let runs = match run.way {
            Way::Radio => self.is_over(),
            _ => self.is_testing(),
        };
        if runs {
            if let Some(writer) = &run.writer {
                writer.lock().holds = is_typing;
            }
            self.outgoing.run = Some(run);
            return;
        }
        let is_whole = run.writer.as_ref().is_none_or(|w| w.lock().is_done);
        drop(run);
        // Whoever ended it does not want the rest either.
        let rest = std::mem::take(&mut self.outgoing.queue).join(" ");
        if is_whole && !rest.is_empty() {
            let result = self.send_words(rest);
            self.or_say(result);
        }
    }

    /// Ends it, and forgets what was still to be sent.
    pub fn stop_outgoing(&mut self) {
        self.outgoing.queue.clear();
        match self
            .outgoing
            .run
            .as_ref()
            .map(|r| (r.way, r.waits.is_some()))
        {
            Some((_, true)) => {}
            Some((Way::Radio, _)) => self.stop_over(),
            Some(_) => self.stop_sending(),
            None => return,
        }
        self.outgoing.run = None;
    }

    /// Somebody ended what is being sent, so nothing follows.
    pub fn forget_queue(&mut self) {
        self.outgoing.queue.clear();
    }

    /// The mode in which text is sent now, as the logbook calls it.
    fn mode_to_send(&self) -> &'static str {
        let rx = self.receivers.get(self.selected_on(Screen::Receive));
        match rx.is_some_and(|r| r.mode == Mode::Cw) {
            true => "CW",
            false => self.option(digital::MODE),
        }
    }

    /// Sends a text from the receiver of the Listen screen: in Morse code, or as the digital mode is set. It is added to
    /// one that is being sent.
    pub fn send_words(&mut self, text: String) -> Result<(), String> {
        let text = self.fill_in(text.trim(), self.mode_to_send())?;
        if text.is_empty() {
            return Err("Type a text first".into());
        }
        let rx = self.receivers.get(self.selected_on(Screen::Receive));
        let rx = rx.ok_or("Connect a radio first")?;
        if rx.mode == Mode::Cw {
            return self.send_code(text);
        }
        if !self.is_on(digital::SWITCH) {
            return Err(format!(
                "Text is sent in CW, or in a digital mode while \"{}\" is on",
                digital::SWITCH
            ));
        }
        let mode = match self.digital_work() {
            DigitalWork::Text(mode) => mode,
            DigitalWork::Packets(way) => {
                let to = self.text(TO).trim().to_uppercase();
                return self.send_packet(way, &to, &text);
            }
            DigitalWork::Band(_) => {
                return Err("Click the station you want to answer in the list first, or switch off Whole band".into());
            }
        };
        let (offset, side) = (self.digital_offset(rx), rx.mode);
        let is_beside = match side {
            Mode::Usb => offset > 0.0,
            Mode::Lsb => offset < 0.0,
            _ => return Err("Choose USB or LSB to send text".into()),
        };
        let (hz, half) = (offset.abs(), mode.width() / 2.0);
        if !is_beside || hz - half < SENT.0 || hz + half > SENT.1 {
            return Err(format!(
                "The signal has to lie {:.0} to {:.0} Hz beside the frequency. Click there in the waterfall, or tune a little",
                SENT.0, SENT.1
            ));
        }
        if !text
            .chars()
            .any(|c| !c.is_whitespace() && perfect_sdr_dsp::digital::can_send(mode, c))
        {
            return Err(format!("{} has no signs for this text", mode.label()));
        }
        // More for the one that is on its way.
        if let Some(run) = &mut self.outgoing.run
            && run.from == Screen::Receive
            && !run.is_morse
        {
            let added = match (&run.writer, &mut run.waits) {
                (Some(writer), _) => {
                    let mut typed = writer.lock();
                    let is_open = !typed.is_closed && typed.sender.mode() == mode;
                    is_open && typed.sender.push(&format!("\n{text}"))
                }
                (None, Some((Load::Text { text: all, .. }, ..))) => {
                    *all += &format!("\n{text}");
                    true
                }
                _ => return Err("Something is being sent already".into()),
            };
            match added {
                true => self.outgoing.said += &format!(" {text}"),
                false => self.outgoing.queue.push(text),
            }
            return Ok(());
        }
        // The lower sideband turns the signal around, and stations expect it the right way up.
        let is_mirrored = (side == Mode::Lsb) != self.is_on(digital::REVERSED);
        let load = Load::Text {
            mode,
            hz,
            is_mirrored,
            text: text.clone(),
        };
        self.send_load(mode.label().to_string(), load, Screen::Receive)?;
        self.outgoing.said = text;
        Ok(())
    }

    /// Morse code. What comes while some is being sent follows it.
    pub fn send_code(&mut self, text: String) -> Result<(), String> {
        match &mut self.outgoing.run {
            Some(run) if run.is_morse => {
                match (&mut run.waits, run.way) {
                    (Some((Load::Morse(all), ..)), _) => *all += &format!(" {text}"),
                    // The keyer of the radio has a queue of its own.
                    (_, Way::Radio) => self.send_morse_over(&format!(" {text}"))?,
                    _ => {
                        self.outgoing.queue.push(text);
                        return Ok(());
                    }
                }
                self.outgoing.said += &format!(" {text}");
                return Ok(());
            }
            _ => {}
        }
        let load = Load::Morse(text.clone());
        self.send_load("Morse code".into(), load, Screen::Receive)?;
        self.outgoing.said = text;
        Ok(())
    }

    /// Sends a text with packets, in APRS to one station or as a status.
    pub fn send_packet(&mut self, way: PacketWay, to: &str, text: &str) -> Result<(), String> {
        let content = match way {
            PacketWay::Hf300 if to.is_empty() => text.to_string(),
            _ => aprs_text(to, text, self.outgoing.number + 1)?,
        };
        self.send_frame(way, &content)?;
        self.outgoing.number = (self.outgoing.number + 1) % 9_999;
        self.outgoing.said = match to {
            "" => text.to_string(),
            to => format!("To {to}: {text}"),
        };
        Ok(())
    }

    fn send_frame(&mut self, way: PacketWay, content: &str) -> Result<(), String> {
        let rx = self.receivers.get(self.selected_on(Screen::Receive));
        let rx = rx.ok_or("Connect a radio first")?;
        let hz = match (way, rx.mode) {
            (PacketWay::Afsk1200, Mode::Nfm) => 1_700.0,
            (PacketWay::Afsk1200, _) => return Err("Choose NFM for packets with 1200 baud".into()),
            (PacketWay::Hf300, Mode::Usb | Mode::Lsb) => {
                let hz = self.digital_offset(rx).abs();
                if !(SENT.0 + 200.0..=SENT.1 - 200.0).contains(&hz) {
                    return Err(
                        "Tune so that the packets lie 500 to 2500 Hz beside the frequency".into(),
                    );
                }
                hz
            }
            (PacketWay::Hf300, _) => return Err("Choose USB for packets with 300 baud".into()),
            (PacketWay::Fsk9600, _) => {
                return Err("Packets with 9600 baud can only be received".into());
            }
        };
        let own = bare(self.text("Callsign"))?;
        // Signs that begin with APZ are for programs without one of their own.
        let to = "APZPSD".parse().expect("a good address");
        let via = match way {
            PacketWay::Afsk1200 => vec!["WIDE1-1".parse().expect("a good address")],
            _ => Vec::new(),
        };
        let packet = Packet::broadcast(own, to, via, content);
        let sound = packet::sound(way, &packet, hz);
        self.send_load("Packet".into(), Load::Sound(sound), Screen::Receive)?;
        self.outgoing.packet = Some(packet.line());
        Ok(())
    }

    /// Sends the own place with APRS.
    pub fn send_aprs_place(&mut self) -> Result<(), String> {
        let DigitalWork::Packets(way) = self.digital_work() else {
            return Err("Choose Packet 1200, APRS as the digital mode first".into());
        };
        let home = Location::from_grid(self.text("Grid locator"));
        let home = home.ok_or("Enter your grid locator in Settings, Station first")?;
        let comment = self.fill_in(self.text(TEXT).trim(), "FM")?;
        let place = aprs_place(home.latitude, home.longitude, &comment);
        self.send_frame(way, &place)?;
        self.outgoing.said = "Your position".into();
        self.texts.insert(TEXT, String::new());
        Ok(())
    }

    /// The button beside the field, and Enter in it.
    pub fn send_typed(&mut self) {
        let result = self.send_words(self.text(TEXT).to_string());
        if result.is_ok() {
            self.texts.insert(TEXT, String::new());
        }
        self.or_say(result);
    }

    pub fn send_ready(&mut self, number: usize) {
        let text = self.ready_text(number, self.mode_to_send());
        let result = text.and_then(|text| self.send_words(text));
        self.or_say(result);
    }

    /// Whether the keys F1 to F8 send something now.
    pub fn has_memory_keys(&self) -> bool {
        self.screen == Screen::Receive && self.dialog.is_none() && self.can_write()
    }

    /// Whether the Listen screen shows a strip from which text can be sent.
    fn can_write(&self) -> bool {
        let rx = self.receivers.get(self.selected_on(Screen::Receive));
        rx.is_some_and(|rx| match rx.mode {
            Mode::Cw => true,
            Mode::Usb | Mode::Lsb => {
                self.is_on(digital::SWITCH) && !matches!(self.digital_work(), DigitalWork::Band(_))
            }
            Mode::Nfm => {
                let way = DigitalWork::Packets(PacketWay::Afsk1200);
                self.is_on(digital::SWITCH) && self.digital_work() == way
            }
            _ => false,
        })
    }

    /// Opens the field for a text.
    pub fn write_text(&mut self) {
        self.show(Screen::Receive);
        self.outgoing.is_open = true;
        match self.can_write() {
            true => self.edit(TEXT),
            false => self.say(format!(
                "Text is sent in CW, or in a digital mode while \"{}\" is on",
                digital::SWITCH
            )),
        }
    }

    /// Letters that still have to be sent.
    fn letters_left(&self) -> usize {
        let run = self.outgoing.run.as_ref();
        let writer = run.and_then(|r| r.writer.as_ref());
        let now = writer.map_or(0, |w| w.lock().sender.waiting());
        let queue = self.outgoing.queue.iter().map(|t| t.chars().count());
        now + queue.sum::<usize>()
    }

    /// What is being sent, or where the next thing goes.
    pub fn outgoing_words(&self) -> String {
        let Some(run) = &self.outgoing.run else {
            return match self.outgoing_way() {
                Way::Test => "Goes into a recording".into(),
                Way::Air => "Goes on the air".into(),
                Way::Radio => "Goes out with the transceiver".into(),
            };
        };
        if run.waits.is_some() {
            return "The transceiver is being tuned".into();
        }
        let how = match run.way {
            Way::Test => "Recording",
            _ => "On the air",
        };
        let left = match self.letters_left() {
            0 => String::new(),
            1 => ", 1 letter left".into(),
            n => format!(", {n} letters left"),
        };
        format!("{how}{left}")
    }

    /// The button that opens the fields for sending.
    pub fn write_button(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let is_open = self.outgoing.is_open;
        self.can_write().then(|| {
            chip("write", "Write", is_open).on_click(Self::act(cx, |s| {
                s.outgoing.is_open = !s.outgoing.is_open;
                s.editing = None;
                if s.outgoing.is_open && !phone() {
                    s.edit(TEXT);
                }
            }))
        })
    }

    /// A button that opens the list of an option.
    pub fn option_chip(
        &self,
        name: &'static str,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let places = self.places.clone();
        chip(name, self.option(name), false)
            .relative()
            .child(" ▾")
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Opener(name), bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_click(Self::act(cx, move |s| {
                let place = s.places.borrow().get(&Place::Opener(name)).copied();
                s.popup = place.map(|p| Popup {
                    name,
                    position: point(p.left(), p.bottom() + px(4.0)),
                });
            }))
    }

    /// The fields and buttons below what is read, while they are open.
    pub fn write_rows(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.can_write() || !(self.outgoing.is_open || self.is_outgoing()) {
            return None;
        }
        let is_morse = self.mode_to_send() == "CW";
        let packets = match self.digital_work() {
            DigitalWork::Packets(way) if !is_morse => Some(way),
            _ => None,
        };
        let gap = px(tight(8.0));
        let row = || div().flex().flex_wrap().items_center().gap(gap);
        let to = packets.map(|_| {
            div()
                .flex_none()
                .w(px(wide(110.0)))
                .child(self.field(TO, "To everybody", cx))
        });
        let empty = match packets {
            Some(_) => "Text of the message",
            None => "Type here, Enter sends",
        };
        let stop = self.is_outgoing().then(|| {
            chip("stop outgoing", "Stop", false)
                .bg(rgb(hue().transmit))
                .text_color(rgb(hue().text_strong))
                .on_click(Self::act(cx, Self::stop_outgoing))
        });
        let place = packets.is_some().then(|| {
            chip("send place", "Position", false).on_click(Self::act(cx, |s| {
                let result = s.send_aprs_place();
                s.or_say(result);
            }))
        });
        let write = row()
            .children(to)
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.0))
                    .child(self.field(TEXT, empty, cx)),
            )
            .child(
                chip("send typed", "Send", !self.text(TEXT).trim().is_empty())
                    .on_click(Self::act(cx, Self::send_typed)),
            )
            .children(stop)
            .children(place)
            .children(self.info(if packets.is_some() { TO } else { TEXT }, cx));
        let ready = packets.is_none().then(|| {
            let all = self.ready_names().into_iter().map(|(number, name)| {
                let label = match phone() {
                    true => name,
                    false => format!("F{} {name}", number + 1),
                };
                chip(crate::ready::READY[number], "", false)
                    .child(SharedString::from(label))
                    .on_click(Self::act(cx, move |s| s.send_ready(number)))
            });
            let all: Vec<_> = all.collect();
            row()
                .children(all)
                .when(is_morse, |d| {
                    d.child(self.option_chip(transmit::SPEED, chip, cx))
                })
                .child(
                    chip("edit ready texts", "Edit", false)
                        .on_click(Self::act(cx, |s| s.open_settings(digital::PAGE))),
                )
        });
        let said = &self.outgoing.said;
        let said = said
            .char_indices()
            .rev()
            .nth(SHOWN - 1)
            .map_or(said.as_str(), |(i, _)| &said[i..]);
        let state = div()
            .flex()
            .gap(gap)
            .min_w_0()
            .whitespace_nowrap()
            .text_size(px(small()))
            .child(dim(self.outgoing_words()).flex_none())
            .when(!said.is_empty(), |d| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(!self.is_outgoing(), |d| d.text_color(rgb(hue().text_dim)))
                        .child(said.replace('\n', " ")),
                )
            });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(gap)
                .child(write)
                .children(ready)
                .child(state),
        )
    }

    /// For other programs.
    pub fn outgoing_state(&self) -> Value {
        json!({
            "running": self.is_outgoing(),
            "what": self.outgoing.run.as_ref().map(|r| &r.what),
            "text": self.outgoing.said,
            "letters_left": self.letters_left(),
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
    ) -> Result<(), String> {
        if let Some(to) = to {
            self.texts.insert(TO, to.trim().to_uppercase());
        }
        if let Some(number) = ready {
            let number = number.checked_sub(1).unwrap_or(usize::MAX);
            let text = self.ready_text(number, self.mode_to_send())?;
            self.send_words(text)?;
        }
        if place {
            if let Some(text) = &text {
                self.texts.insert(TEXT, text.clone());
            }
            return self.send_aprs_place();
        }
        match text {
            Some(text) => self.send_words(text),
            None => Ok(()),
        }
    }
}

/// Begins to make the signal of a text.
fn writing(load: Load, sink: Sink) -> Writer {
    let Load::Text {
        mode,
        hz,
        is_mirrored,
        text,
    } = load
    else {
        unreachable!("only text is written")
    };
    let mut sender = Sender::new(mode, hz, is_mirrored);
    sender.push(&text);
    let typed = Arc::new(Mutex::new(Typed {
        sender,
        holds: false,
        is_closed: false,
        is_done: false,
        is_over: false,
    }));
    let shared = typed.clone();
    std::thread::spawn(move || write(shared, sink));
    Writer(typed)
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::Complex32;
    use perfect_sdr_dsp::digital::Receiver;

    use super::*;

    #[test]
    fn writes_what_aprs_expects() {
        assert_eq!(
            aprs_place(49.0583, -72.0292, "hello"),
            "!4903.50N/07201.75W-hello"
        );
        assert_eq!(aprs_place(-0.5, 9.99999, ""), "!0030.00S/01000.00E-");
        assert_eq!(aprs_text("Q1ABC-9", "hi", 7).unwrap(), ":Q1ABC-9  :hi{7");
        assert_eq!(aprs_text("", "hi", 7).unwrap(), ">hi");
        assert!(aprs_text("Q1ABCDEF", "hi", 7).is_err());
        assert!(aprs_text("Q1ABC", "a{b", 7).is_err());
        assert!(aprs_text("Q1ABC", &"x".repeat(68), 7).is_err());
    }

    #[test]
    fn a_packet_has_only_the_callsign() {
        assert_eq!(bare("EA8/q1abc/P").unwrap().to_string(), "Q1ABC");
        assert_eq!(bare("Q1ABC-7").unwrap().to_string(), "Q1ABC-7");
        assert!(bare("").is_err() && bare("Q1ABCDEFG").is_err());
    }

    /// Takes sound out until there are so many seconds or it ends, however long that takes.
    fn take(output: &mut rtrb::Consumer<f32>, seconds: f64) -> Vec<Complex32> {
        let (mut sound, count) = (Vec::new(), (seconds * 48_000.0) as usize);
        while sound.len() < count {
            // Asked first, because the last sound may come just before the end.
            let is_over = output.is_abandoned();
            match output.pop() {
                Ok(x) => sound.push(Complex32::new(x, 0.0)),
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
            let mode = DigitalMode::from_label(name).unwrap();
            let load = Load::Text {
                mode,
                hz: 1_500.0,
                is_mirrored,
                text: "CQ DE Q1ABC".into(),
            };
            let (input, mut output) = rtrb::RingBuffer::new(AHEAD);
            let writer = writing(load, Sink::Live(input));
            writer.lock().holds = true;
            // Longer than the text alone.
            let mut sound = take(&mut output, 6.0);
            assert_eq!(sound.len(), 6 * 48_000, "{name}");
            assert!(writer.lock().sender.push("\nAND MORE TEXT"));
            writer.lock().holds = false;
            let rest = take(&mut output, 60.0);
            assert!(rest.len() < 60 * 48_000, "{name} does not end");
            assert!(writer.lock().is_done && writer.lock().is_closed);
            sound.extend(rest);
            sound.resize(sound.len() + 24_000, Complex32::default());

            let hz = if is_mirrored { -1_500.0 } else { 1_500.0 };
            let mut receiver = Receiver::new(mode, hz, false);
            sound.chunks(960).for_each(|part| receiver.process(part));
            let text = &receiver.reading().text;
            assert!(text.contains("CQ DE Q1ABC"), "{name}: {text}");
            assert!(text.contains("AND MORE TEXT"), "{name}: {text}");
        }
    }
}
