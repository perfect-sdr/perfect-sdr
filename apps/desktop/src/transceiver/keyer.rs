// SPDX-License-Identifier: MPL-2.0

//! Keyers beside the radio: a WinKeyer of K1EL, and the wires of a serial port that key Morse code or true FSK.
//!
//! [`Station::keyer_way`] and [`Station::fsk_way`] say whether what is typed goes that way. Then
//! [`Station::send_keyer`] or [`Station::send_fsk`] sends it, [`Station::keyer_state`] tells how far it is, and
//! [`Station::stop_keyer`] ends it. They key a radio, so all of it needs the switch [`ALLOWED`]. A transceiver need not be
//! connected: then the receiver says on which frequency the radio is.

use std::time::{Duration, Instant};

use gpui::{Context, Div, Stateful, div, px, rgb};
use perfect_sdr_rig::{
    Connection, CwLine, Fsk, FskPin, KeyLine, KeyerStatus, Line, LinePort, Lines, MorseStyle,
    Output, Paddle, WinKeyer, WinKeyerPlace, WinKeyerSettings, fit_fsk, fit_morse,
};
use serde_json::{Value, json};

use super::send::ALLOWED;
use super::setup::{self, CABLE, COMMAND, KEY_PORT, KEYING, VOX};
use super::{SWITCH, WAY};
use crate::dialogs::Item;
use crate::digital;
use crate::outgoing::options::{BY_ITSELF, MORSE_BY, TONES};
use crate::station::*;
use crate::theme::*;
use crate::transmit::{self, is_ham};
use crate::words::{prelude::*, raw};

pub const PAGE: &str = "Keyer";
pub const BOX: &str = "Interface box";
/// What makes them instead of the transceiver and the sound card.
pub const CW_WAY: &str = "Keyer for Morse code";
pub const FSK_WAY: &str = "Keyer for RTTY";
pub const USE_PTT: &str = "Use PTT for CW";
pub const LEAD: &str = "PTT before the key";
pub const TAIL: &str = "PTT after the key";
/// The switch that connects it, which is off at the start unless [`ITSELF`] is on.
pub const WINKEYER: &str = "WinKeyer";
pub const ITSELF: &str = "Connect the WinKeyer by itself";
pub const PORT: &str = "WinKeyer port";
const PADDLE: &str = "Paddle mode";
pub const SWAP: &str = "Swap paddles";
pub const AUTOSPACE: &str = "Autospace";
pub const CONTEST: &str = "Contest spacing";
pub const PADDLE_ECHO: &str = "Show what the paddle sends";
pub const TEXT_ECHO: &str = "Show what the WinKeyer sends";
pub const WATCHDOG: &str = "Paddle watchdog";
pub const KNOB: &str = "Speed knob of the WinKeyer";
const HANG: &str = "PTT between paddled words";
const OUTPUT: &str = "WinKeyer output";
const SIDETONE: &str = "WinKeyer sidetone";
pub const PADDLE_TONE: &str = "Sidetone only for the paddle";
pub const FSK_ON_KEY: &str = "FSK on the key socket";
pub const LINE_PORT: &str = "Keying line port";
pub const CW_LINE: &str = "Line for Morse code";
pub const PTT_LINE: &str = "Line for PTT";
pub const FSK_LINE: &str = "Line for FSK";
pub const FSK_REVERSED: &str = "FSK upside down";
pub const IDLES: &str = "Diddle";

const TRANSCEIVER: &str = "Transceiver";
const LINE: &str = "Serial line";
const NONE: &str = "None";
const RTS: &str = "RTS";
const DTR: &str = "DTR";
const BOTH: &str = "DTR and RTS";
const DATA: &str = "TX data";
const OFF: &str = "Off";

const NO_BOX: &str = "Another or none";
const RIGBLASTER: &str = "RIGblaster Advantage";
const MICROHAM: &str = "microHAM";
const NAVIGATOR: &str = "Navigator";
const SIGNALINK: &str = "SignaLink USB";

const TIMES: &[&str] = &[
    "0 ms", "10 ms", "20 ms", "30 ms", "50 ms", "80 ms", "100 ms", "150 ms", "200 ms", "300 ms",
    "500 ms", "1000 ms",
];

pub const OPTIONS: [(&str, &str); 12] = [
    (BOX, NO_BOX),
    (CW_WAY, NONE),
    (FSK_WAY, NONE),
    (LEAD, "50 ms"),
    (TAIL, "50 ms"),
    (PADDLE, "Iambic B"),
    (HANG, "1 dot more"),
    (OUTPUT, "1"),
    (SIDETONE, OFF),
    (CW_LINE, DTR),
    (PTT_LINE, TRANSCEIVER),
    (FSK_LINE, DTR),
];

pub const TEXTS: [&str; 2] = [PORT, LINE_PORT];
pub const HELP: &[(&str, &str)] = &[
    (
        BOX,
        "Sets what each line of the serial port does, as the maker of the box says. The ports themselves have to be chosen below. \
         The SignaLink has no serial port: it hears the sound and makes the radio transmit by itself.",
    ),
    (
        CW_WAY,
        "What keys the radio for Morse code. A WinKeyer makes the code by itself and has a paddle. Serial line switches the key of \
         the radio with a wire of a serial port. Without one it is the keyer inside the radio, or a tone through the sound card.",
    ),
    (
        FSK_WAY,
        "Without one RTTY is two tones from the sound card. With one the radio makes the tones itself in its RTTY mode, and a wire \
         says which. Only RTTY 45, 50 and 75 can go that way, and only a WinKeyer 3.1 or newer can do it.",
    ),
    (
        USE_PTT,
        "Switches the radio to transmitting before the first sign and back after the last one. Without it the radio does that by \
         itself when the key is pressed, which most can: break-in or QSK in their menu.",
    ),
    (
        LEAD,
        "The time between PTT and the first sign. An amplifier needs some to switch over.",
    ),
    (
        TAIL,
        "How long the radio goes on transmitting after the last sign.",
    ),
    (
        WINKEYER,
        "Connects the keyer of K1EL, which is also inside other boxes. Its paddle and its knob work with and without the app.",
    ),
    (ITSELF, "Connects the WinKeyer whenever the app starts."),
    (
        PORT,
        "The serial port of the WinKeyer, or host and port of a serial server that offers it on the network with 1200 baud, 8 bits \
         and 2 stop bits.",
    ),
    (
        PADDLE,
        "Iambic sends dots and dashes in turn while both sides are pressed; B adds one more after you let go. Ultimatic repeats the \
         side that was pressed last, or always dashes or dots. Bug makes the dots, and you make the dashes.",
    ),
    (SWAP, "Dots on the other side of the paddle."),
    (
        AUTOSPACE,
        "Keeps the right pause between two letters that you make with the paddle, even if you are a little early.",
    ),
    (CONTEST, "Six dots between two words instead of seven."),
    (
        PADDLE_ECHO,
        "The WinKeyer tells which letters you have made with the paddle, and they stand here.",
    ),
    (
        TEXT_ECHO,
        "The WinKeyer tells each letter when it was sent, so that you see how far it is.",
    ),
    (
        WATCHDOG,
        "Lets the key go after 128 equal signs, because then something lies on the paddle.",
    ),
    (
        KNOB,
        "The knob on the WinKeyer sets the speed, from 5 to 36 words per minute, instead of Morse speed.",
    ),
    (
        HANG,
        "How long PTT stays after a word made with the paddle: the pause between two words and a few dots.",
    ),
    (
        OUTPUT,
        "Which key socket of the WinKeyer is used, for one with two radios.",
    ),
    (
        SIDETONE,
        "The tone the WinKeyer makes in its own loudspeaker. A WinKeyer 1 has either this or PTT.",
    ),
    (PADDLE_TONE, "No tone for what comes from the computer."),
    (
        FSK_ON_KEY,
        "The key socket has the two states of RTTY and the PTT socket makes the radio transmit. Usually it is the other way around.",
    ),
    (
        LINE_PORT,
        "The serial port whose wires key the radio. Empty is the port of the transceiver, for a radio that has everything on one \
         USB cable.",
    ),
    (
        CW_LINE,
        "The wire for the key. Most programs and boxes use DTR. In the menu of a radio with USB it is called USB keying.",
    ),
    (
        PTT_LINE,
        "What makes the radio transmit: another wire of the same port, or Transceiver, which does it as its settings say. RTTY always \
         needs it, Morse code only with Use PTT for CW.",
    ),
    (
        FSK_LINE,
        "The wire that switches between the two tones. TX data sends the letters with the port itself, for boxes such as those \
         of microHAM; not every port can be that slow.",
    ),
    (
        FSK_REVERSED,
        "Turns the two tones around. Try it if nobody can read you, or if your radio sends upside down.",
    ),
    (
        IDLES,
        "Sends an empty sign again and again while you type nothing, so that the other side stays in step.",
    ),
    (
        "Keyer now",
        "What the keyer is doing. Break-in is on while the paddle is used, Buffer full while the keyer takes no more text. Below is \
         what was sent last. Test sends VVV, or RYRY for RTTY. Tune holds the key of a WinKeyer until you press it again.",
    ),
];

/// One short sentence below the name, on a wide screen.
pub const ABOUT: &[(&str, &str)] = &[
    (BOX, "Sets what every line does, as its maker says."),
    (
        CW_WAY,
        "Without one it is the radio itself or the sound card.",
    ),
    (FSK_WAY, "Without one the sound card sends two tones."),
    (
        USE_PTT,
        "Not needed if the radio transmits when its key is pressed.",
    ),
    (LEAD, "An amplifier needs some time to switch over."),
    (
        PORT,
        "Or the address of a serial server, such as 192.168.1.20:4001.",
    ),
    (WATCHDOG, "Lets the key go if something lies on the paddle."),
    (LINE_PORT, "Empty is the port of the transceiver."),
    (FSK_REVERSED, "Try it if nobody can read you."),
    (
        IDLES,
        "Keeps the other side in step while you type nothing.",
    ),
];

/// What makes the Morse code, if it is not the transceiver itself and not the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyerWay {
    WinKeyer,
    Line,
}

/// How far a keyer is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyerState {
    pub connected: bool,
    /// It keys the radio now, or is about to.
    pub sending: bool,
    /// Letters that still have to be sent.
    pub left: usize,
    /// It has no room for more at the moment.
    pub is_full: bool,
    /// Somebody presses the paddle.
    pub breaks_in: bool,
    /// The last letters that were sent, also with the paddle.
    pub echo: String,
    /// What it is doing or what is wrong, in a few words.
    pub words: String,
}

/// A text that waits until the transceiver transmits.
struct Waiting {
    text: String,
    is_fsk: bool,
    since: Instant,
    /// Since when it transmits.
    keyed: Option<Instant>,
}

#[derive(Default)]
pub struct Keyer {
    winkeyer: Option<(WinKeyerPlace, WinKeyer)>,
    line: Option<(Lines, KeyLine)>,
    /// How both were a moment ago.
    status: (KeyerStatus, KeyerStatus),
    /// What is missing in the settings, for each.
    missing: (Option<String>, Option<String>),
    waits: Option<Waiting>,
    /// The transceiver was keyed for this.
    keys_transceiver: bool,
    /// The WinKeyer holds the key.
    tunes: bool,
    /// The first look is over, at which [`ITSELF`] counts.
    has_begun: bool,
}

impl Keyer {
    /// Lets everything go before the app ends.
    pub fn close(&mut self) {
        *self = Self {
            has_begun: true,
            ..Default::default()
        };
    }
}

/// The choices of one of [`OPTIONS`].
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let all: &[&str] = match name {
        BOX if crate::MOBILE => &[NO_BOX, SIGNALINK],
        BOX => &[NO_BOX, RIGBLASTER, MICROHAM, NAVIGATOR, SIGNALINK],
        CW_WAY | FSK_WAY if crate::MOBILE => &[NONE, WINKEYER],
        CW_WAY | FSK_WAY => &[NONE, WINKEYER, LINE],
        LEAD | TAIL => TIMES,
        PADDLE => &PADDLES.map(|p| p.0),
        HANG => &["1 dot more", "2 dots more", "4 dots more", "8 dots more"],
        OUTPUT => &["1", "2", "Both"],
        SIDETONE => &[
            OFF, "400 Hz", "444 Hz", "500 Hz", "571 Hz", "666 Hz", "800 Hz", "1000 Hz",
        ],
        CW_LINE => &[DTR, RTS, BOTH],
        PTT_LINE => &[TRANSCEIVER, RTS, DTR, NONE],
        FSK_LINE => &[DTR, RTS, DATA],
        _ => return None,
    };
    Some(all.to_vec())
}

const PADDLES: [(&str, Paddle); 6] = [
    ("Iambic A", Paddle::IambicA),
    ("Iambic B", Paddle::IambicB),
    ("Ultimatic", Paddle::Ultimatic),
    ("Ultimatic, dashes first", Paddle::UltimaticDash),
    ("Ultimatic, dots first", Paddle::UltimaticDot),
    ("Bug", Paddle::Bug),
];

/// For the page of the settings: which of the two keyers there is something to set for.
const WITH_WINKEYER: &str = "WinKeyer";
const WITH_LINE: &str = "Line";
const WITH_BOTH: &str = "WinKeyer and line";

/// What there is to set.
pub fn items(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    let port = match cfg!(windows) {
        true => "COM5",
        false => "/dev/ttyUSB1",
    };
    let mut all = vec![
        (BOX, Options),
        (CW_WAY, Options),
        (MORSE_BY, Options),
        (FSK_WAY, Options),
        (ALLOWED, Check),
        ("Keyer now", Keyer),
        (transmit::SPEED, Slide(Slider::Morse)),
        ("PTT", Heading),
        (USE_PTT, Check),
        (LEAD, Options),
        (TAIL, Options),
    ];
    if [WITH_LINE, WITH_BOTH].contains(&way) {
        all.extend([
            ("Serial line", Heading),
            (LINE_PORT, Ports("The port of the transceiver")),
            (CW_LINE, Options),
            (PTT_LINE, Options),
            (FSK_LINE, Options),
            (FSK_REVERSED, Check),
            (IDLES, Check),
        ]);
    }
    if [WITH_WINKEYER, WITH_BOTH].contains(&way) {
        all.extend([
            ("WinKeyer of K1EL", Heading),
            (WINKEYER, Check),
            (ITSELF, Check),
            (
                PORT,
                Ports(if crate::MOBILE {
                    "192.168.1.20:4001"
                } else {
                    port
                }),
            ),
            (PADDLE, Options),
            (SWAP, Check),
            (AUTOSPACE, Check),
            (CONTEST, Check),
            (WATCHDOG, Check),
            (KNOB, Check),
            (PADDLE_ECHO, Check),
            (TEXT_ECHO, Check),
            (HANG, Options),
            (OUTPUT, Options),
            (SIDETONE, Options),
            (PADDLE_TONE, Check),
        ]);
        if way == WITH_WINKEYER {
            all.extend([(FSK_REVERSED, Check), (IDLES, Check)]);
        }
        all.push((FSK_ON_KEY, Check));
    }
    all
}

pub const NOTE: &str = "A keyer makes your radio transmit only while Allow transmitting is on, which is off after every start. It also works \
     without a connection to the transceiver. Then the radio has to stand where the receiver of the app is. A paddle always works.";

/// The number at the beginning of a choice.
fn number(choice: &str) -> f32 {
    let digits = choice.split(' ').next();
    digits.and_then(|n| n.parse().ok()).unwrap_or(0.0)
}

/// The speed of a digital mode that a wire can key.
fn baud(mode: &str) -> Option<f64> {
    match mode {
        "RTTY 45" => Some(45.45),
        "RTTY 50" => Some(50.0),
        "RTTY 75" => Some(75.0),
        _ => None,
    }
}

/// `host:port` or the name of a serial port.
fn place(text: &str) -> WinKeyerPlace {
    let is_network = text
        .rsplit_once(':')
        .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok());
    match is_network {
        true => WinKeyerPlace::Network(text.into()),
        false => WinKeyerPlace::Serial(text.into()),
    }
}

impl Station {
    /// The keyer that sends Morse code, if one is chosen instead of the transceiver and the sound.
    pub fn keyer_way(&self) -> Option<KeyerWay> {
        if self.option(MORSE_BY) != BY_ITSELF {
            return None;
        }
        match self.option(CW_WAY) {
            WINKEYER => Some(KeyerWay::WinKeyer),
            LINE => Some(KeyerWay::Line),
            _ => None,
        }
    }

    /// Whether RTTY leaves as true FSK over a wire instead of as sound.
    pub fn fsk_way(&self) -> bool {
        self.fsk_keyer().is_some()
    }

    /// The keyer for the digital mode that is chosen now.
    fn fsk_keyer(&self) -> Option<KeyerWay> {
        baud(self.option(digital::MODE))?;
        match self.option(FSK_WAY) {
            WINKEYER => Some(KeyerWay::WinKeyer),
            LINE => Some(KeyerWay::Line),
            _ => None,
        }
    }

    /// How Morse code is keyed. The keyers count the speed of the whole text and that of the letters.
    fn keyed_style(&self) -> MorseStyle {
        let style = self.morse_style();
        let is_spaced = style.spacing > 0.0;
        MorseStyle {
            speed: if is_spaced {
                style.spacing
            } else {
                style.speed
            },
            letters: is_spaced.then_some(style.speed),
            weight: style.weight,
            first_ms: style.first_ms,
            compensation_ms: style.compensation_ms,
        }
    }

    fn time_of(&self, name: &str) -> Duration {
        Duration::from_millis(number(self.option(name)) as u64)
    }

    fn fsk(&self) -> Fsk {
        Fsk {
            baud: baud(self.option(digital::MODE)).unwrap_or(45.45),
            idles: self.is_on(IDLES),
            is_reversed: self.is_on(FSK_REVERSED),
        }
    }

    fn winkeyer_settings(&self) -> WinKeyerSettings {
        let paddle = PADDLES.iter().find(|p| p.0 == self.option(PADDLE));
        let hang = entries(HANG).unwrap_or_default();
        let hang = hang.iter().position(|h| *h == self.option(HANG));
        WinKeyerSettings {
            style: self.keyed_style(),
            knob: self.is_on(KNOB),
            paddle: paddle.map(|p| p.1).unwrap_or_default(),
            swaps_paddle: self.is_on(SWAP),
            autospace: self.is_on(AUTOSPACE),
            contest_spacing: self.is_on(CONTEST),
            echoes_paddle: self.is_on(PADDLE_ECHO),
            echoes_text: self.is_on(TEXT_ECHO),
            watchdog: self.is_on(WATCHDOG),
            ptt: self.is_on(USE_PTT),
            lead: self.time_of(LEAD),
            tail: self.time_of(TAIL),
            hang: hang.unwrap_or(0) as u8,
            output: match self.option(OUTPUT) {
                "2" => Output::Two,
                "Both" => Output::Both,
                _ => Output::One,
            },
            sidetone: Some(number(self.option(SIDETONE)) as u16).filter(|hz| *hz > 0),
            sidetone_for_paddle: self.is_on(PADDLE_TONE),
            fsk_on_key: self.is_on(FSK_ON_KEY),
        }
    }

    /// The port and the wires, or what is missing.
    fn keying_lines(&self) -> Result<Lines, String> {
        let text = |name| self.text(name).trim().to_string();
        let own = text(LINE_PORT);
        let has_cable = self.is_on(SWITCH) && self.option(WAY) == CABLE;
        let mut of_radio: Vec<String> = Vec::new();
        if has_cable {
            of_radio.push(text(setup::PORT));
        }
        if self.is_on(SWITCH) && ![COMMAND, VOX].contains(&self.option(KEYING)) {
            of_radio.push(text(KEY_PORT));
        }
        let port = match own.is_empty() {
            true if has_cable && !of_radio[0].is_empty() => LinePort::OfRadio(of_radio[0].clone()),
            true => return Err("Choose the port of the keying line in the settings".into()),
            false if of_radio.contains(&own) => LinePort::OfRadio(own),
            false => LinePort::Own(own),
        };
        Ok(Lines {
            port,
            cw: match self.option(CW_LINE) {
                RTS => CwLine::Rts,
                BOTH => CwLine::Both,
                _ => CwLine::Dtr,
            },
            fsk: match self.option(FSK_LINE) {
                RTS => FskPin::Line(Line::Rts),
                DATA => FskPin::Data,
                _ => FskPin::Line(Line::Dtr),
            },
            ptt: match self.option(PTT_LINE) {
                RTS => Some(Line::Rts),
                DTR => Some(Line::Dtr),
                _ => None,
            },
        })
    }

    /// Connects the keyers as the settings say, and goes on with what is being sent. Runs all the time.
    pub fn follow_keyer(&mut self) {
        if !std::mem::replace(&mut self.keyer.has_begun, true) && self.is_on(ITSELF) {
            self.on.insert(WINKEYER);
        }
        self.connect_winkeyer();
        self.connect_line();
        let (allowed, longest) = (
            self.is_on(ALLOWED),
            Duration::from_secs_f64(self.longest_test()),
        );
        let mut problem = None;
        self.keyer.status = Default::default();
        let fsk = self.fsk();
        if let Some((_, keyer)) = &self.keyer.winkeyer {
            keyer.set(self.winkeyer_settings());
            keyer.set_fsk(fsk);
            keyer.set_longest(longest);
            keyer.allow_sending(allowed);
            problem = keyer.take_problem();
            self.keyer.status.0 = keyer.status();
        }
        if let Some((_, line)) = &self.keyer.line {
            line.set_style(self.keyed_style());
            line.set_fsk(fsk);
            line.set_times(self.time_of(LEAD), self.time_of(TAIL));
            line.use_ptt_for_morse(self.is_on(USE_PTT));
            line.set_longest(longest);
            line.allow_sending(allowed);
            problem = line.take_problem().or(problem);
            self.keyer.status.1 = line.status();
        }
        self.keyer.tunes &= self.keyer.status.0.sending;
        if let Some(problem) = problem {
            self.stop_keyer();
            self.say(problem);
        }
        if self.is_keying() && self.keyer_hz().is_ok_and(|hz| !is_ham(hz)) {
            self.stop_keyer();
            self.say("Outside the ham bands, so sending has stopped");
        }
        if let Err(why) = self.follow_waiting(allowed) {
            self.stop_keyer();
            self.say(why);
        }
    }

    fn connect_winkeyer(&mut self) {
        self.keyer.missing.0 = None;
        if !self.is_on(WINKEYER) {
            self.keyer.winkeyer = None;
            return;
        }
        // Not while it is being typed.
        if self.editing == Some(PORT) {
            return;
        }
        let port = self.text(PORT).trim();
        if port.is_empty() {
            self.keyer.winkeyer = None;
            self.keyer.missing.0 = Some("Choose the port of the WinKeyer in the settings".into());
            return;
        }
        let place = place(port);
        if self.keyer.winkeyer.as_ref().map(|k| &k.0) != Some(&place) {
            // The old one first, because it may have the same port.
            self.keyer.winkeyer = None;
            let keyer = WinKeyer::connect(place.clone(), self.winkeyer_settings());
            self.keyer.winkeyer = Some((place, keyer));
        }
    }

    fn connect_line(&mut self) {
        self.keyer.missing.1 = None;
        if self.option(CW_WAY) != LINE && self.option(FSK_WAY) != LINE {
            self.keyer.line = None;
            return;
        }
        if self.editing == Some(LINE_PORT) {
            return;
        }
        match self.keying_lines() {
            Ok(lines) if self.keyer.line.as_ref().map(|l| &l.0) == Some(&lines) => {}
            Ok(lines) => {
                self.keyer.line = None;
                self.keyer.line = Some((lines.clone(), open_line(lines)));
            }
            Err(why) => {
                self.keyer.line = None;
                self.keyer.missing.1 = Some(why);
            }
        }
    }

    /// Where the radio transmits: the transceiver knows, or else it has to stand where the receiver is.
    fn keyer_hz(&self) -> Result<f64, String> {
        let status = &self.transceiver.status;
        if self.is_on(SWITCH)
            && status.connection == Connection::Connected
            && let Some(hz) = status.frequency
        {
            return Ok(hz);
        }
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let rx = rx.ok_or("Connect a radio first")?;
        Ok(self.on_air(rx))
    }

    /// Whether a keyer could key the radio now, or why not.
    pub fn can_key(&self) -> Result<(), String> {
        if !self.is_on(ALLOWED) {
            return Err("Switch on Allow transmitting first".into());
        }
        if !is_ham(self.keyer_hz()?) {
            return Err("Outside the ham bands, so nothing is sent".into());
        }
        let others = self.transceiver.now.is_some() || self.transceiver.status.morse_left > 0;
        if others || self.is_testing() || self.keyer.tunes {
            return Err("Something else is being sent".into());
        }
        Ok(())
    }

    /// Whether a keyer beside the radio keys it, or is about to.
    pub fn is_keying(&self) -> bool {
        let (winkeyer, line) = &self.keyer.status;
        self.keyer.waits.is_some() || winkeyer.sending || line.sending
    }

    /// Sends Morse code with the chosen keyer. More can be added while it sends.
    pub fn send_keyer(&mut self, text: &str) -> Result<(), String> {
        let way = self.keyer_way().ok_or("No keyer is chosen")?;
        let (fits, _) = fit_morse(text, false);
        if fits.trim().is_empty() {
            return Err("Morse code has no signs for this text".into());
        }
        let needs_ptt = self.is_on(USE_PTT) && way == KeyerWay::Line;
        self.give(way, fits, false, needs_ptt)
    }

    /// Sends RTTY over the FSK wire. More can be added while it sends.
    pub fn send_fsk(&mut self, text: &str) -> Result<(), String> {
        let way = self
            .fsk_keyer()
            .ok_or("Only RTTY 45, 50 and 75 can be keyed as FSK")?;
        let (fits, _) = fit_fsk(text, false);
        if fits.trim().is_empty() {
            return Err("RTTY has no signs for this text".into());
        }
        self.give(way, fits, true, way == KeyerWay::Line)
    }

    fn give(
        &mut self,
        way: KeyerWay,
        text: String,
        is_fsk: bool,
        needs_ptt: bool,
    ) -> Result<(), String> {
        self.can_key()?;
        if let Some(waiting) = &mut self.keyer.waits {
            if waiting.is_fsk != is_fsk {
                return Err("Something else is being sent".into());
            }
            waiting.text += &text;
            return Ok(());
        }
        let by_transceiver = needs_ptt && self.option(PTT_LINE) == TRANSCEIVER;
        if by_transceiver && !self.keyer.keys_transceiver {
            if self.keyer.status.1.connection != Connection::Connected {
                return Err(self.line_words());
            }
            self.can_send_over()?;
            self.ask_to_key(false)?;
            self.keyer.keys_transceiver = true;
            self.keyer.waits = Some(Waiting {
                text,
                is_fsk,
                since: Instant::now(),
                keyed: None,
            });
            return Ok(());
        }
        self.give_now(way, &text, is_fsk)
    }

    fn give_now(&mut self, way: KeyerWay, text: &str, is_fsk: bool) -> Result<(), String> {
        let keyer = &mut self.keyer;
        match (way, &keyer.winkeyer, &keyer.line) {
            (KeyerWay::WinKeyer, Some((_, winkeyer)), _) => {
                match is_fsk {
                    true => winkeyer.send_fsk(text)?,
                    false => winkeyer.send_morse(text)?,
                }
                keyer.status.0 = winkeyer.status();
                Ok(())
            }
            (KeyerWay::Line, _, Some((_, line))) => {
                match is_fsk {
                    true => line.send_fsk(text)?,
                    false => line.send_morse(text)?,
                }
                keyer.status.1 = line.status();
                Ok(())
            }
            (KeyerWay::WinKeyer, ..) => Err("The WinKeyer is not connected".into()),
            (KeyerWay::Line, ..) => Err(self.line_words()),
        }
    }

    /// Keys the transceiver before a text and lets it go afterwards.
    fn follow_waiting(&mut self, allowed: bool) -> Result<(), String> {
        if !self.keyer.keys_transceiver {
            return Ok(());
        }
        let keyed = self.transceiver.status.keyed;
        let lead = self.time_of(LEAD);
        let Some(mut waiting) = self.keyer.waits.take() else {
            if !self.keyer.status.1.sending {
                // The keyer itself has waited for the end of the last sign and for the time after it.
                self.keyer.keys_transceiver = false;
                if let Some((_, rig)) = &self.transceiver.rig {
                    rig.stop_sending();
                }
                return Ok(());
            }
            return match keyed {
                true => Ok(()),
                false => Err("The radio has stopped transmitting".into()),
            };
        };
        if !allowed {
            return Err("Transmitting was switched off".into());
        }
        if waiting.since.elapsed() > PATIENCE {
            return Err("The radio does not transmit".into());
        }
        if keyed {
            let since = *waiting.keyed.get_or_insert_with(Instant::now);
            if since.elapsed() >= lead {
                return self.give_now(KeyerWay::Line, &waiting.text, waiting.is_fsk);
            }
        }
        self.keyer.waits = Some(waiting);
        Ok(())
    }

    /// While more is being typed the radio stays keyed, and RTTY idles.
    pub fn hold_keyer(&self, on: bool) {
        if let Some((_, keyer)) = &self.keyer.winkeyer {
            keyer.stay(on);
        }
        if let Some((_, line)) = &self.keyer.line {
            line.stay(on);
        }
    }

    /// Ends what a keyer or the FSK wire is sending, at once.
    pub fn stop_keyer(&mut self) {
        self.keyer.waits = None;
        self.keyer.tunes = false;
        if let Some((_, keyer)) = &self.keyer.winkeyer {
            keyer.stop();
        }
        if let Some((_, line)) = &self.keyer.line {
            line.stop();
        }
        if std::mem::take(&mut self.keyer.keys_transceiver)
            && let Some((_, rig)) = &self.transceiver.rig
        {
            rig.stop_sending();
        }
    }

    /// Sends something short with whatever is chosen.
    pub fn test_keyer(&mut self) {
        if self.is_keying() {
            return self.stop_keyer();
        }
        if self.is_outgoing() {
            return self.say("Something else is being sent");
        }
        let done = match (self.keyer_way(), self.fsk_keyer()) {
            (Some(_), _) => self.send_keyer("VVV"),
            (_, Some(_)) => self.send_fsk("RYRYRYRY"),
            _ => Err("Choose a keyer for Morse code or RTTY first".into()),
        };
        self.or_say(done);
    }

    /// Holds the key of the WinKeyer, or lets it go.
    pub fn tune_keyer(&mut self) {
        let done = self.try_to_tune();
        self.or_say(done);
    }

    fn try_to_tune(&mut self) -> Result<(), String> {
        if self.keyer.tunes {
            self.stop_keyer();
            return Ok(());
        }
        self.can_key()?;
        let keyer = self.keyer.winkeyer.as_ref();
        let (_, keyer) = keyer.ok_or("The WinKeyer is not connected")?;
        keyer.key(true)?;
        self.keyer.status.0 = keyer.status();
        self.keyer.tunes = true;
        Ok(())
    }

    /// Sets what the lines do as the maker of the box says.
    pub fn use_box(&mut self) {
        // RIGblaster Advantage: its owner's manual, the table "serial control lines". microHAM: the manual of the MK2R
        // for its USB Device Router, pages for the channels CW and FSK. Navigator: its manual names the port for the
        // WinKeyer and DTR for software, and gives no line for FSK. SignaLink USB: no serial port, PTT by the sound.
        let set: &[(&'static str, &'static str)] = match self.option(BOX) {
            RIGBLASTER => &[
                (CW_WAY, LINE),
                (MORSE_BY, BY_ITSELF),
                (FSK_WAY, LINE),
                (CW_LINE, DTR),
                (FSK_LINE, DTR),
                (PTT_LINE, RTS),
                (KEYING, RTS),
            ],
            MICROHAM => &[
                (CW_WAY, WINKEYER),
                (MORSE_BY, BY_ITSELF),
                (FSK_WAY, LINE),
                (CW_LINE, DTR),
                (FSK_LINE, DATA),
                (PTT_LINE, RTS),
            ],
            NAVIGATOR => &[(CW_WAY, WINKEYER), (MORSE_BY, BY_ITSELF), (CW_LINE, DTR)],
            SIGNALINK => &[
                (CW_WAY, NONE),
                (MORSE_BY, TONES),
                (FSK_WAY, NONE),
                (KEYING, VOX),
            ],
            _ => &[],
        };
        for (name, value) in set {
            self.set_option(name, value);
        }
    }

    /// For [`items`].
    pub fn keyer_page(&self) -> &'static str {
        let uses = |way| [CW_WAY, FSK_WAY].iter().any(|o| self.option(o) == way);
        match (uses(WINKEYER) || self.is_on(WINKEYER), uses(LINE)) {
            (true, true) => WITH_BOTH,
            (true, false) => WITH_WINKEYER,
            (false, true) => WITH_LINE,
            _ => "",
        }
    }

    pub fn keyer_state(&self) -> KeyerState {
        let (winkeyer, line) = &self.keyer.status;
        let way = self.keyer_way().or(self.fsk_keyer());
        // The one that is sending, or else the one that would.
        let is_line = line.sending || !winkeyer.sending && way == Some(KeyerWay::Line);
        let status = if is_line { line } else { winkeyer };
        let waiting = self.keyer.waits.as_ref();
        KeyerState {
            connected: status.connection == Connection::Connected,
            sending: self.is_keying(),
            left: waiting.map_or(status.left, |w| w.text.chars().count()),
            is_full: status.is_full,
            breaks_in: winkeyer.breaks_in,
            echo: status.echo.clone(),
            words: match (way, is_line) {
                (None, _) if !self.is_on(WINKEYER) => "No keyer is chosen".into(),
                (_, true) => self.line_words(),
                _ => self.winkeyer_words(),
            },
        }
    }

    fn winkeyer_words(&self) -> String {
        if !self.is_on(WINKEYER) {
            return "Not connected".into();
        }
        if let Some(missing) = &self.keyer.missing.0 {
            return missing.clone();
        }
        let status = &self.keyer.status.0;
        let version = status.version.unwrap_or(0);
        match (&status.connection, status.knob.filter(|_| self.is_on(KNOB))) {
            (Connection::Connected, Some(wpm)) => {
                format!("WinKeyer, version {version}, {wpm} wpm")
            }
            (Connection::Connected, None) => format!("WinKeyer, version {version}"),
            (other, _) => connection_words(other),
        }
    }

    fn line_words(&self) -> String {
        match &self.keyer.missing.1 {
            Some(missing) => missing.clone(),
            None => match &self.keyer.status.1.connection {
                Connection::Connected => "The keying line is ready".into(),
                other => connection_words(other),
            },
        }
    }

    /// Lamps, what was sent last and buttons, for the page of the settings.
    pub fn keyer_panel(&self, cx: &mut Context<Self>) -> Div {
        let state = self.keyer_state();
        let lamp = |label: &'static str, on: bool, color: u32| {
            row()
                .gap(px(6.0))
                .child(div().size(px(10.0)).rounded_full().bg(rgb(if on {
                    color
                } else {
                    hue().line
                })))
                .child(
                    div()
                        .when(!on, |d| d.text_color(rgb(hue().text_dim)))
                        .child(label),
                )
        };
        let lamps = row()
            .flex_wrap()
            .gap(px(16.0))
            .child(lamp("Sending", state.sending, hue().transmit))
            .child(lamp("Break-in", state.breaks_in, hue().selected))
            .child(lamp("Buffer full", state.is_full, hue().selected));
        let echo = Some(state.echo.trim())
            .filter(|e| !e.is_empty())
            .map(|echo| {
                let from = echo.char_indices().rev().nth(59).map_or(0, |(i, _)| i);
                div()
                    .min_w_0()
                    .truncate()
                    .child(raw(echo[from..].replace('\n', " ")))
            });
        let key = |id: &'static str, label, on, run: fn(&mut Self), cx: &mut Context<Self>| {
            button(id, label, on).on_click(Self::act(cx, run))
        };
        let test = if state.sending { "Stop" } else { "Test" };
        let buttons = row()
            .gap(px(6.0))
            .child(key("test keyer", test, false, Self::test_keyer, cx))
            .children((self.keyer.winkeyer.is_some()).then(|| {
                key("tune keyer", "Tune", self.keyer.tunes, Self::tune_keyer, cx)
                    .pressed(self.keyer.tunes)
            }));
        column()
            .min_w_0()
            .gap(px(6.0))
            .child(dim(state.words))
            .child(lamps)
            .children(echo)
            .child(buttons)
    }

    /// A button that opens the page, for the places where text is sent.
    pub fn keyer_button(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        chip("keyer settings", PAGE, self.is_keying())
            .on_click(Self::act(cx, |s| s.open_settings(PAGE)))
    }

    /// For other programs.
    pub fn keyer_json(&self) -> Value {
        let state = self.keyer_state();
        json!({
            "morse_way": self.option(CW_WAY),
            "rtty_way": self.option(FSK_WAY),
            "connected": state.connected,
            "sending": state.sending,
            "letters_left": state.left,
            "buffer_full": state.is_full,
            "break_in": state.breaks_in,
            "tuning": self.keyer.tunes,
            "sent": state.echo,
            "status": state.words,
        })
    }
}

/// Until the transceiver transmits.
const PATIENCE: Duration = Duration::from_secs(4);

fn connection_words(connection: &Connection) -> String {
    match connection {
        Connection::Connecting => "Connecting".into(),
        Connection::Connected => "Connected".into(),
        Connection::Retrying(reason) => format!("Trying again: {reason}"),
        Connection::Refused(reason) => reason.clone(),
    }
}

/// In the tests a port whose name begins like this only writes down what its wires do.
#[cfg(test)]
pub const MADE_UP: &str = "made up ";

/// The same with a clock that jumps over the pauses, so that the times it writes down are those that were meant, on a
/// busy computer too. It is about twenty times as fast.
#[cfg(test)]
pub const EXACT: &str = "made up exact ";

#[cfg(test)]
type Noted = Vec<(String, Instant, Line, bool)>;

#[cfg(test)]
pub static NOTED: std::sync::Mutex<Noted> = std::sync::Mutex::new(Vec::new());

fn open_line(lines: Lines) -> KeyLine {
    #[cfg(test)]
    if let LinePort::Own(name) = &lines.port
        && name.starts_with(MADE_UP)
    {
        let name = name.clone();
        let clock = match name.starts_with(EXACT) {
            true => perfect_sdr_rig::KeyClock::made_up(),
            false => perfect_sdr_rig::KeyClock::default(),
        };
        let time = clock.clone();
        let note = move |line, on| {
            let mut noted = NOTED.lock().unwrap();
            noted.push((name.clone(), time.now(), line, on));
            Ok(())
        };
        return KeyLine::over_with(lines, Box::new(note), clock);
    }
    KeyLine::connect(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_a_port_or_a_server() {
        for name in ["COM5", "/dev/ttyUSB0", "/dev/cu.usbserial-1", ""] {
            assert_eq!(place(name), WinKeyerPlace::Serial(name.into()));
        }
        for name in ["shack:4001", "10.0.0.2:4001", "[::1]:4001"] {
            assert_eq!(place(name), WinKeyerPlace::Network(name.into()));
        }
    }

    #[test]
    fn everything_has_choices_and_help() {
        for (name, first) in OPTIONS {
            assert!(entries(name).unwrap().contains(&first), "{name}");
        }
        let names = OPTIONS.iter().map(|o| o.0).chain(TEXTS);
        let switches = [
            WINKEYER,
            ITSELF,
            USE_PTT,
            SWAP,
            AUTOSPACE,
            CONTEST,
            WATCHDOG,
            KNOB,
            PADDLE_ECHO,
        ];
        let more = [TEXT_ECHO, PADDLE_TONE, FSK_ON_KEY, FSK_REVERSED, IDLES];
        for name in names.chain(switches).chain(more) {
            assert!(HELP.iter().any(|h| h.0 == name), "{name}");
            let shown = |way| items(way).iter().any(|i| i.0 == name);
            assert!(shown(WITH_BOTH), "{name}");
        }
    }

    #[test]
    fn numbers_stand_first() {
        assert_eq!(number("50 ms"), 50.0);
        assert_eq!(number(OFF), 0.0);
    }
}
