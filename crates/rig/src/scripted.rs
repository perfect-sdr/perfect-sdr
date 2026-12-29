// SPDX-License-Identifier: MPL-2.0

//! Speaks to a radio the way its file says, over any wire.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::cable::{Cable, Pace, Split};
use crate::definition::{Definition, Item, Kind, Protocol, When, definitions, like};
use crate::link::{Link, Portrait};
use crate::notation::{makes_it_send, typed};
use crate::pattern::{Content, Pattern, same_code};
use crate::scope::{Collector, Pieces, Sweep, kenwood};
use crate::tuning::Tuning;
use crate::wire::{Line, Wire};
use crate::{Error, RadioMode, Result, Stop, lost};

/// Our address on the CI-V bus, the usual one for a computer.
const COMPUTER: u8 = 0xe0;

/// An answer counts for a second question of the same kind for this long. Several values are often in one answer.
const FRESH: Duration = Duration::from_millis(60);

/// Opening its port can start a radio with sound on its cable again, like many small boards. It answers after this.
const START: Duration = Duration::from_secs(4);

/// Time between two rounds of questions while a radio sends its sound, because each one makes a gap in that.
const CALM: Duration = Duration::from_secs(1);

/// Its sound begins at once when it is switched on.
const PROOF: Duration = Duration::from_millis(1500);

/// The characters Morse code has and every radio takes.
const MORSE: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 /?.,=+-@:()'\"";

/// How a radio is reached.
#[derive(Default)]
pub struct Manner {
    /// Over its own network connection, where some commands differ.
    pub lan: bool,
    /// It has to be switched on first, at this speed of the serial port.
    pub wake: Option<u32>,
    pub tuning: Tuning,
    /// For the sound of a radio that has it on the same cable.
    pub cable: Option<Arc<Cable>>,
}

pub struct Scripted {
    radio: Arc<Definition>,
    wire: Box<dyn Wire>,
    /// Of the radio on the CI-V bus.
    address: u8,
    /// What arrived and was not looked at yet.
    heard: Vec<u8>,
    /// With what the radio begins its answer to the harmless question.
    greeting: Vec<u8>,
    last: Option<(Vec<u8>, Vec<u8>, Instant)>,
    name: Option<String>,
    frequency: f64,
    /// Width of the radio's own spectrum in Hz, for the ones that do not send it along.
    width: f64,
    collector: Collector,
    sweep: Option<Sweep>,
    /// The same of the second receiver.
    sub_collector: Collector,
    sub_sweep: Option<Sweep>,
    pieces: Pieces,
    /// What was set or read last, for what cannot be read and for the steps up and down.
    known: HashMap<String, f64>,
    /// The name of the mode it is in.
    mode: String,
    lan: bool,
    /// It transmits, as far as it has told.
    sends: bool,
    /// The radio is left alone after a command: for how long, and until when now.
    pause: Duration,
    quiet: Option<Instant>,
    answer: Option<Duration>,
    /// The frequency and the mode that were set, for a radio that cannot tell them.
    told: (Option<f64>, Option<String>),
    /// The parts of its one command that were set.
    parts: BTreeMap<String, String>,
    /// We have keyed it.
    keyed: bool,
    /// The command it is going to repeat.
    echo: Option<Vec<u8>>,
    /// It was told what it is told once.
    begun: bool,
    cable: Option<Arc<Cable>>,
    /// It was told to send its sound.
    hears: bool,
    /// Its sound is switched off and on again, as it does not always come back by itself after transmitting.
    again: bool,
    /// Its sound is left as it is until then.
    later: Instant,
    /// It transmits the sound of the cable.
    pace: Option<Pace>,
}

impl Scripted {
    /// Asks the radio something harmless. With a file for a whole family it changes to the one for the model.
    pub fn connect(
        radio: Arc<Definition>,
        wire: Box<dyn Wire>,
        name: Option<String>,
        address: Option<u8>,
        manner: Manner,
        stop: &Stop,
    ) -> Result<Self> {
        let (mut link, _) = Self::meet(radio, wire, name, address, &manner, stop)?;
        link.pause = manner
            .tuning
            .pause
            .unwrap_or(Duration::from_millis(link.radio.pause));
        link.begun = true;
        if let Some(cable) = &link.cable {
            cable.connect(true);
        }
        for command in link.radio.begin.clone() {
            match link.tell(&command) {
                Ok(()) | Err(Error::Rejected) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(link)
    }

    /// Only asks something harmless and changes nothing in the radio. Also gives back what it answered.
    pub fn meet(
        radio: Arc<Definition>,
        wire: Box<dyn Wire>,
        name: Option<String>,
        address: Option<u8>,
        manner: &Manner,
        stop: &Stop,
    ) -> Result<(Self, Vec<u8>)> {
        let cable = manner.cable.clone().filter(|_| radio.sound.is_some());
        let wire = match &cable {
            Some(cable) => Box::new(Split::new(wire, cable.clone())),
            None => wire,
        };
        let mut link = Self {
            address: address.unwrap_or(radio.address),
            wire: crate::trace::over(wire),
            heard: Vec::new(),
            greeting: Vec::new(),
            last: None,
            name,
            frequency: 0.0,
            width: 0.0,
            collector: Collector::default(),
            sweep: None,
            sub_collector: Collector::default(),
            sub_sweep: None,
            pieces: Pieces::default(),
            known: HashMap::new(),
            mode: String::new(),
            lan: manner.lan,
            sends: false,
            pause: Duration::ZERO,
            quiet: None,
            answer: manner.tuning.answer,
            told: (None, None),
            parts: BTreeMap::new(),
            keyed: false,
            echo: None,
            begun: false,
            cable,
            hears: false,
            again: false,
            later: Instant::now(),
            pace: None,
            radio,
        };
        if link.radio.protocol == Protocol::Nothing {
            return Ok((link, Vec::new()));
        }
        stop.check()?;
        if let Some(baud) = manner.wake {
            link.wake(baud, stop)?;
        }
        let answer = match link.radio.protocol {
            Protocol::Civ => link.find_address(stop)?,
            _ => link.greet(stop)?,
        };
        if link.radio.family {
            let radio = link.radio.clone();
            let model = definitions().iter().find(|d| {
                d.maker == radio.maker
                    && !d.family
                    && match d.protocol {
                        Protocol::Civ => d.address == link.address && d.receiver == radio.receiver,
                        _ => d.answers.as_ref().is_some_and(|a| *a == answer),
                    }
            });
            if let Some(model) = model {
                link.radio = model.clone();
                link.name.get_or_insert(model.name.clone());
            }
        }
        Ok((link, answer))
    }

    /// What it turned out to be, and its address on the CI-V bus.
    pub fn who(&self) -> (Arc<Definition>, u8) {
        (self.radio.clone(), self.address)
    }

    /// Switches a sleeping radio on. The first bytes only wake it up.
    fn wake(&mut self, baud: u32, stop: &Stop) -> Result<()> {
        let Ok(item) = self.item("power_on") else {
            return Ok(());
        };
        let commands = item.fill(&Content::default()).unwrap_or_default();
        let wake = Duration::from_millis(self.radio.wake);
        match self.radio.protocol {
            // As many as fit into the time an Icom needs, 7 at 4800 and 150 at 115200 baud.
            Protocol::Civ => {
                let count = baud.div_ceil(768).min(150) as usize;
                self.wire.write(&vec![0xfe; count])?;
            }
            Protocol::Five => self.wire.write(&[0; 5])?,
            _ => self.wire.write(&[self.radio.end; 4])?,
        }
        if self.radio.protocol != Protocol::Civ {
            let end = Instant::now() + wake;
            while Instant::now() < end {
                stop.check()?;
                self.wire.read(&mut self.heard, Duration::from_millis(50))?;
            }
        }
        commands.iter().try_for_each(|c| self.send(c))
    }

    fn greet(&mut self, stop: &Stop) -> Result<Vec<u8>> {
        let check = self.radio.check.clone();
        let length = self.check_length();
        let wait = Duration::from_millis(350) + travel(length);
        let mut end = Instant::now() + (wait * 3).max(Duration::from_millis(1200));
        if let (Some(_), Some(sound)) = (&self.cable, self.radio.sound.clone()) {
            end = Instant::now() + START;
            // A program that ended badly may have left it transmitting or sending its sound.
            self.wire.write(&sound.release)?;
            sound.off.iter().try_for_each(|c| self.send(c))?;
        }
        self.drain()?;
        // Some of these answer nothing before they were told that a computer is there.
        let first = match self.radio.protocol {
            Protocol::Five => self.radio.begin.clone(),
            _ => Vec::new(),
        };
        while Instant::now() < end {
            stop.check()?;
            for command in &first {
                self.tell(command)?;
            }
            // The first command after switching on often ends in the middle of something.
            self.send(&check)?;
            if let Some(answer) = self.frame(wait, &[], length)? {
                // Among sound there may be anything.
                let is_noise = self.cable.is_some() && answer.get(..2) != check.get(..2);
                if self.is_refusal(&answer) || is_noise {
                    continue;
                }
                self.greeting = answer[..answer.len().min(2)].to_vec();
                return Ok(answer);
            }
        }
        Err(lost("the radio does not answer, is it switched on?"))
    }

    /// How long the answer to the harmless question is at least.
    fn check_length(&self) -> usize {
        if self.radio.protocol != Protocol::Five {
            return 1;
        }
        let check = &self.radio.check;
        let mut answers = self.radio.items.iter().flat_map(|i| {
            let mine = i.ask.iter().zip(&i.answer);
            mine.filter(|(ask, _)| *ask == check)
                .map(|(_, a)| a.length())
        });
        answers.next().unwrap_or(5)
    }

    /// Waits until it says nothing any more, and forgets what that was.
    fn hush(&mut self, silence: Duration, longest: Duration) -> Result<()> {
        let end = Instant::now() + longest;
        let mut last = Instant::now();
        while last.elapsed() < silence && Instant::now() < end {
            self.heard.clear();
            self.wire.read(&mut self.heard, Duration::from_millis(10))?;
            if !self.heard.is_empty() {
                last = Instant::now();
            }
        }
        self.heard.clear();
        Ok(())
    }

    /// Asks at the address of this model, and then at all others that are known. Many people have changed it.
    fn find_address(&mut self, stop: &Stop) -> Result<Vec<u8>> {
        let check = self.radio.check.clone();
        self.drain()?;
        for _ in 0..2 {
            if self.address == 0 {
                break;
            }
            stop.check()?;
            self.send(&check)?;
            if let Some(answer) = self.frame(Duration::from_millis(400), &check, check.len())? {
                return Ok(answer);
            }
        }
        let own = std::mem::take(&mut self.address);
        let mut all: Vec<u8> = definitions()
            .iter()
            .filter(|d| d.protocol == Protocol::Civ && d.address != own)
            .map(|d| d.address)
            .collect();
        all.push(0);
        all.sort();
        all.dedup();
        for address in all {
            stop.check()?;
            self.wire.write(&envelope(address, &check))?;
        }
        // With no address of its own every radio counts, and the one that answers stays.
        let end = Instant::now() + Duration::from_millis(900);
        while Instant::now() < end {
            stop.check()?;
            self.wire.read(&mut self.heard, Duration::from_millis(50))?;
            for frame in self.heard.split(|b| *b == 0xfd) {
                if let Some([0xfe, 0xfe, COMPUTER, from, content @ ..]) = after_noise(frame)
                    && content.len() > check.len()
                    && content.starts_with(&check)
                {
                    self.address = *from;
                    let content = content.to_vec();
                    self.drain()?;
                    return Ok(content);
                }
            }
        }
        self.address = own;
        Err(lost("no radio answers over CI-V, is it switched on?"))
    }

    fn drain(&mut self) -> Result<()> {
        // What the radio tells by itself, such as its spectrum, is not thrown away.
        while self.frame(Duration::ZERO, &[], 1)?.is_some() {}
        if self.radio.protocol == Protocol::Five {
            self.heard.clear();
        }
        Ok(())
    }

    fn is_refusal(&self, answer: &[u8]) -> bool {
        match self.radio.protocol {
            Protocol::Civ => answer == [0xfa],
            _ => self.radio.refuse.iter().any(|r| answer.starts_with(r)),
        }
    }

    fn send(&mut self, command: &[u8]) -> Result<()> {
        if let Some(quiet) = self.quiet.take() {
            std::thread::sleep(quiet.saturating_duration_since(Instant::now()));
        }
        match self.radio.protocol {
            Protocol::Civ => self.wire.write(&envelope(self.address, command)),
            Protocol::Five if self.radio.gap > 0 => {
                for byte in command {
                    self.wire.write(&[*byte])?;
                    std::thread::sleep(Duration::from_millis(self.radio.gap));
                }
                Ok(())
            }
            Protocol::Five if !self.radio.confirm.is_empty() => {
                for _ in 0..3 {
                    self.heard.clear();
                    self.wire.write(command)?;
                    let end = Instant::now() + Duration::from_millis(600);
                    while self.heard.len() < command.len() && Instant::now() < end {
                        self.wire.read(&mut self.heard, Duration::from_millis(20))?;
                    }
                    if self.heard.starts_with(command) {
                        self.heard.drain(..command.len());
                        return self.wire.write(&self.radio.confirm);
                    }
                    if self.heard.is_empty() {
                        break;
                    }
                    // It heard something else, so it must not do it. Or this was the end of an answer that came late.
                    self.hush(Duration::from_millis(50), Duration::from_millis(400))?;
                }
                Ok(())
            }
            _ => {
                if self.radio.echo {
                    self.echo = Some(command.trim_ascii().to_vec());
                }
                self.wire.write(command)
            }
        }
    }

    /// The next answer of the radio. One that begins like `start` is at least `length` bytes long, even if the
    /// character that ends it comes earlier.
    fn frame(&mut self, wait: Duration, start: &[u8], length: usize) -> Result<Option<Vec<u8>>> {
        let end = Instant::now() + wait;
        loop {
            while let Some(frame) = self.cut(start, length) {
                if self.echo.is_some() && self.echo.as_deref() == Some(frame.trim_ascii()) {
                    self.echo = None;
                    continue;
                }
                if !self.is_spectrum(&frame) {
                    return Ok(Some(frame));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            let before = self.heard.len();
            self.wire
                .read(&mut self.heard, left.min(Duration::from_millis(50)))?;
            // A radio that talks without end, or something that is no radio.
            if self.heard.len() > 100_000 {
                self.heard.clear();
            }
            if left.is_zero() && self.heard.len() == before {
                return Ok(None);
            }
        }
    }

    /// Takes one whole answer from what was heard.
    fn cut(&mut self, start: &[u8], length: usize) -> Option<Vec<u8>> {
        match self.radio.protocol {
            Protocol::Nothing => None,
            Protocol::Five => {
                (self.heard.len() >= length).then(|| self.heard.drain(..length).collect())
            }
            Protocol::Text => {
                let skip = match self.heard.starts_with(start) && !start.is_empty() {
                    true => length.saturating_sub(1),
                    false => 0,
                };
                let rest = self.heard.get(skip..)?;
                let end = skip + rest.iter().position(|b| *b == self.radio.end)?;
                let frame: Vec<u8> = self.heard.drain(..=end).collect();
                // Some send a new line after it.
                let blank =
                    |b: &&u8| matches!(b, b'\r' | b'\n' | b' ' | 0) && **b != self.radio.end;
                let noise = frame.iter().take_while(blank).count();
                Some(frame[noise..].to_vec())
            }
            Protocol::Civ => loop {
                let end = self.heard.iter().position(|b| *b == 0xfd)?;
                let bytes: Vec<u8> = self.heard.drain(..=end).collect();
                // Our own commands come back on a bus with one wire, and others may talk there too.
                if let Some([0xfe, 0xfe, to, from, content @ ..]) =
                    after_noise(&bytes[..bytes.len() - 1])
                    && *from == self.address
                    && (*to == COMPUTER || (*to == 0 && content.starts_with(&[0x27])))
                {
                    return Some(content.to_vec());
                }
            },
        }
    }

    fn is_spectrum(&mut self, frame: &[u8]) -> bool {
        let Some(scope) = &self.radio.scope else {
            return false;
        };
        let (highest, range) = (scope.highest, scope.range);
        if self.radio.protocol == Protocol::Civ
            && let Some(part) = frame.strip_prefix(&[0x27, 0x00])
        {
            let (collector, sweep) = match part.first() {
                Some(0) => (&mut self.collector, &mut self.sweep),
                Some(1) if scope.sub => (&mut self.sub_collector, &mut self.sub_sweep),
                _ => return true,
            };
            if let Some(new) = collector.add(part, highest, range) {
                *sweep = Some(new);
            }
            return true;
        }
        let is_kenwood = frame.starts_with(b"##DD");
        if is_kenwood {
            let sweep = kenwood(frame, self.frequency, self.width, highest, range);
            self.sweep = sweep.or(self.sweep.take());
        }
        let is_part = frame.starts_with(b"DD4") || frame.starts_with(b"DD2");
        if is_part {
            let sweep = self
                .pieces
                .add(frame, self.frequency, self.width, highest, range);
            self.sweep = sweep.or(self.sweep.take());
        }
        is_kenwood || is_part
    }

    /// How often something is asked until the radio counts as gone, and how long an answer may take.
    fn patience(&self) -> (usize, Duration) {
        let (tries, wait) = match self.radio.protocol {
            Protocol::Civ => (4, Duration::from_millis(700)),
            _ => (3, Duration::from_millis(600)),
        };
        (tries, self.answer.unwrap_or(wait))
    }

    fn gone() -> Error {
        lost("the radio is connected but does not react, is it switched on?")
    }

    fn ask(&mut self, question: &[u8], pattern: &Pattern) -> Result<Content> {
        if let Some((asked, answer, when)) = &self.last
            && asked == question
            // A long answer counts for as long as it took to arrive.
            && (when.elapsed() < FRESH.max(travel(answer.len())) || self.is_too_long(answer.len()))
            && let Some(found) = pattern.find(answer)
        {
            return Ok(found);
        }
        let (tries, mut wait) = self.patience();
        let (start, length) = pattern.start();
        let start = start.to_vec();
        self.drain()?;
        for attempt in 1..=tries {
            if self.radio.protocol == Protocol::Five {
                if attempt == 1 {
                    wait += travel(length);
                } else {
                    // The rest of an answer that came too late.
                    self.hush(Duration::from_millis(40), wait)?;
                }
            }
            self.send(question)?;
            let end = Instant::now() + wait;
            while let left = end.saturating_duration_since(Instant::now())
                && !left.is_zero()
            {
                let Some(answer) = self.frame(left, &start, length)? else {
                    break;
                };
                if self.is_refusal(&answer) {
                    return Err(Error::Rejected);
                }
                if let Some(found) = pattern.find(&answer) {
                    if self.radio.protocol == Protocol::Five && pattern.is_open() {
                        self.hush(Duration::from_millis(20), Duration::from_millis(200))?;
                    }
                    self.last = Some((question.to_vec(), answer, Instant::now()));
                    return Ok(found);
                }
                // The right kind of answer, but with something else in it, for example while the radio transmits.
                if !start.is_empty()
                    && answer.starts_with(&start)
                    && self.radio.protocol != Protocol::Five
                {
                    return Err(Error::Rejected);
                }
            }
            // Some radios say nothing at all to a question they do not know. A packet may get lost, too.
            let is_enough = attempt > 1 || self.radio.protocol == Protocol::Text;
            if is_enough && question != self.radio.check && self.is_there()? {
                return Err(Error::Rejected);
            }
        }
        Err(Self::gone())
    }

    /// Whether it answers the harmless question.
    fn is_there(&mut self) -> Result<bool> {
        let check = self.radio.check.clone();
        let length = self.check_length();
        self.send(&check)?;
        let wait = Duration::from_millis(400) + travel(length);
        let answer = self.frame(wait, &[], length)?;
        Ok(answer.is_some_and(|a| !self.is_refusal(&a)))
    }

    /// Sends a command, and makes sure that the radio took it.
    fn tell(&mut self, command: &[u8]) -> Result<()> {
        self.last = None;
        let (tries, wait) = self.patience();
        self.drain()?;
        match self.radio.protocol {
            Protocol::Nothing => return Err(Error::Rejected),
            Protocol::Five => {
                self.send(command)?;
                self.rest();
                if !self.radio.confirm.is_empty() {
                    // It answers with its whole state.
                    return self.hush(Duration::from_millis(50), Duration::from_secs(1));
                }
                // It may answer with a byte that means nothing.
                let end = Instant::now() + Duration::from_millis(50);
                while Instant::now() < end {
                    self.wire.read(&mut self.heard, Duration::from_millis(10))?;
                }
                self.heard.clear();
                return Ok(());
            }
            Protocol::Civ => {
                for _ in 0..tries {
                    self.send(command)?;
                    self.rest();
                    let end = Instant::now() + wait;
                    while let left = end.saturating_duration_since(Instant::now())
                        && !left.is_zero()
                    {
                        match self.frame(left, &[], 1)?.as_deref() {
                            Some([0xfa]) => return Err(Error::Rejected),
                            Some([0xfb]) => return Ok(()),
                            _ => {}
                        }
                    }
                }
            }
            Protocol::Text if !self.radio.accept.is_empty() => {
                for _ in 0..tries {
                    self.send(command)?;
                    let end = Instant::now() + wait;
                    while let left = end.saturating_duration_since(Instant::now())
                        && !left.is_zero()
                    {
                        let Some(answer) = self.frame(left, &[], 1)? else {
                            break;
                        };
                        if self.is_refusal(&answer) {
                            return Err(Error::Rejected);
                        }
                        if answer.starts_with(&self.radio.accept) {
                            return Ok(());
                        }
                    }
                }
            }
            Protocol::Text => {
                // Such a radio only says no. The answer to a question behind the command shows that it did not.
                self.send(command)?;
                self.rest();
                let check = self.radio.check.clone();
                let mut refused = false;
                for _ in 0..tries {
                    self.send(&check)?;
                    let end = Instant::now() + wait;
                    while let left = end.saturating_duration_since(Instant::now())
                        && !left.is_zero()
                    {
                        let Some(answer) = self.frame(left, &[], 1)? else {
                            break;
                        };
                        if self.is_refusal(&answer) {
                            refused = true;
                        } else if answer.starts_with(&self.greeting) {
                            return if refused {
                                Err(Error::Rejected)
                            } else {
                                Ok(())
                            };
                        }
                    }
                }
            }
        }
        Err(Self::gone())
    }

    /// Leaves the radio alone for a while, if it needs that.
    fn rest(&mut self) {
        if !self.pause.is_zero() {
            self.quiet = Some(Instant::now() + self.pause);
        }
    }

    fn tell_all(&mut self, commands: &[Vec<u8>]) -> Result<()> {
        commands.iter().try_for_each(|c| self.tell(c))
    }

    /// Switches the sound of the radio on while somebody wants it, and gives it what it has to transmit.
    fn follow_sound(&mut self) -> Result<()> {
        let (Some(cable), Some(sound)) = (self.cable.clone(), self.radio.sound.clone()) else {
            return Ok(());
        };
        if let Some(pace) = &mut self.pace {
            cable.excuse();
            return pace.go_on(&cable, &mut *self.wire);
        }
        if self.sends {
            // Somebody has pressed its own key.
            cable.excuse();
            return Ok(());
        }
        if Instant::now() < self.later {
            return Ok(());
        }
        let is_wanted = cable.is_wanted();
        let done = if self.hears && (self.again || !is_wanted) {
            (self.hears, self.again) = (false, false);
            self.later = Instant::now() + Duration::from_millis(200);
            self.tell_all(&sound.off)
        } else if !self.hears && is_wanted {
            self.hears = true;
            cable.excuse();
            self.tell_all(&sound.on)
        } else {
            return Ok(());
        };
        match done {
            // Then there will be no sound, and that is told.
            Err(Error::Rejected) => Ok(()),
            done => done,
        }
    }

    /// It does not transmit any more.
    fn listen_again(&mut self) {
        if let Some(cable) = &self.cable {
            cable.excuse();
        }
        self.again = self.hears;
        self.later = Instant::now() + Duration::from_millis(50);
    }

    /// Every byte belongs to the sound now, so nothing can be asked or told.
    fn is_busy(&self) -> bool {
        self.pace.is_some()
    }

    /// An item as it is in the mode the radio is in.
    fn item(&self, name: &str) -> Result<Item> {
        let item = self.radio.item(name).cloned().ok_or(Error::Rejected)?;
        Ok(item.in_mode(&self.mode))
    }

    /// The next value of an item that is counted up or down, and starts again at the other end.
    fn next(&mut self, name: &str, by: f64) -> Result<f64> {
        let item = self.item(name)?;
        let now = match self.known.get(name) {
            Some(value) => Some(*value),
            None => self.value(name)?,
        };
        let (low, high) = match &item.control.kind {
            Kind::Level { low, high, .. } => (*low, *high),
            Kind::Choice(all) => (0.0, all.len() as f64 - 1.0),
            _ => return Err(Error::Rejected),
        };
        Ok(match now.map(|n| n + by) {
            Some(next) if next > high => low,
            Some(next) if next < low => high,
            Some(next) => next,
            None => low,
        })
    }

    /// Everything in the answers to the questions of an item.
    fn look(&mut self, item: &Item) -> Result<Option<Content>> {
        let mut all: Option<Content> = None;
        for (question, answer) in item.ask.iter().zip(&item.answer) {
            let found = match self.ask(question, answer) {
                Ok(found) => found,
                // A part that this mode does not have.
                Err(Error::Rejected) if all.is_some() => Content::code("-"),
                Err(e) => return Err(e),
            };
            match &mut all {
                None => all = Some(found),
                Some(all) => all.code.extend(found.code),
            }
        }
        Ok(all)
    }

    /// Whether an answer takes so long that letting go of the key cannot wait for it.
    fn is_too_long(&self, length: usize) -> bool {
        self.keyed && self.radio.protocol == Protocol::Five && length > 60
    }

    /// Sends the one command that says everything.
    fn tell_whole(&mut self) -> Result<()> {
        let radio = self.radio.clone();
        let (Some(whole), Some(hz)) = (&radio.whole, self.told.0) else {
            // It goes along with the first frequency.
            return Ok(());
        };
        let code = |(name, usual): &(String, String)| {
            let set = self.parts.get(name);
            set.unwrap_or(usual).clone()
        };
        let content = Content {
            number: Some(self.item("a")?.raw(hz)),
            code: whole.parts.iter().map(code).collect(),
            ..Default::default()
        };
        let command = whole.set.write(&content).ok_or(Error::Rejected)?;
        self.tell(&command)
    }

    fn show(&self, answer: &[u8]) -> String {
        match self.radio.protocol {
            Protocol::Civ if answer == [0xfb] => "OK".into(),
            Protocol::Civ if answer == [0xfa] => "Not accepted".into(),
            Protocol::Text => String::from_utf8_lossy(answer).trim_end().to_string(),
            _ => {
                let bytes: Vec<String> = answer.iter().map(|b| format!("{b:02X}")).collect();
                bytes.join(" ")
            }
        }
    }
}

/// How long so many bytes need at 4800 baud, the usual speed of the radios that answer with many.
fn travel(bytes: usize) -> Duration {
    Duration::from_micros(2300 * bytes as u64)
}

impl Drop for Scripted {
    fn drop(&mut self) {
        if self.begun {
            if let (Some(cable), Some(sound)) = (&self.cable, self.radio.sound.clone()) {
                cable.connect(false);
                if self.pace.take().is_some() {
                    let _ = self.wire.write(&sound.release);
                }
                if self.hears {
                    let _ = sound.off.iter().try_for_each(|c| self.send(c));
                }
            }
            for command in self.radio.leave.clone() {
                let _ = self.send(&command);
            }
        }
    }
}

fn envelope(address: u8, command: &[u8]) -> Vec<u8> {
    [&[0xfe, 0xfe, address, COMPUTER], command, &[0xfd]].concat()
}

/// A frame of CI-V from its beginning on. After a collision there may be anything in front of it.
fn after_noise(bytes: &[u8]) -> Option<&[u8]> {
    let mut at = bytes.windows(2).position(|w| w == [0xfe, 0xfe])?;
    while bytes.get(at + 2) == Some(&0xfe) {
        at += 1;
    }
    Some(&bytes[at..])
}

impl Link for Scripted {
    fn portrait(&self) -> Portrait {
        Portrait {
            name: self.name.clone().or_else(|| {
                let known = self.radio.protocol != Protocol::Nothing && !self.radio.family;
                known.then(|| self.radio.title())
            }),
            controls: self.radio.controls(),
            modes: self.radio.modes.iter().map(|m| m.0.clone()).collect(),
            keys: self.radio.item("ptt").is_some(),
            has_two_keys: (self.radio.item("ptt")).is_some_and(|i| !i.on_data.is_empty()),
            morse: self.radio.morse.is_some(),
            spectrum: self.radio.scope.is_some(),
            raw: self.radio.protocol != Protocol::Nothing,
            hold: self.radio.hold,
            sub_spectrum: self.radio.scope.as_ref().is_some_and(|s| s.sub),
            menu: self.radio.menu.is_some(),
            menu_items: self.radio.menu_items(),
            step: self.radio.step,
        }
    }

    fn frequency(&mut self) -> Result<Option<f64>> {
        let Ok(item) = self.item("a") else {
            return Ok(None);
        };
        if !item.is_readable() {
            return Ok(self.told.0);
        }
        if self.is_busy() {
            return Ok(Some(self.frequency));
        }
        let found = self.look(&item)?;
        let hz = found.and_then(|f| item.value(&f));
        self.frequency = hz.unwrap_or(self.frequency);
        Ok(hz)
    }

    fn mode(&mut self) -> Result<Option<RadioMode>> {
        let Ok(item) = self.item("mode") else {
            return Ok(None);
        };
        let named = |name: &String| RadioMode {
            name: name.clone(),
            like: like(name),
        };
        if self.is_busy() {
            return Ok(Some(named(&self.mode)));
        }
        let Some(found) = self.look(&item)? else {
            return Ok(self.told.1.as_ref().map(named));
        };
        let modes = match self.radio.heard_modes.is_empty() {
            true => &self.radio.modes,
            false => &self.radio.heard_modes,
        };
        let mode = modes.iter().find(|m| same_code(&m.1, &found.code));
        self.mode = mode.map(|m| m.0.clone()).unwrap_or_default();
        Ok(mode.map(|m| named(&m.0)))
    }

    fn sending(&mut self) -> Result<Option<bool>> {
        if self.is_busy() {
            return Ok(Some(true));
        }
        let before = self.sends;
        match self.item("ptt") {
            Ok(item) if item.answer.iter().any(|a| self.is_too_long(a.length())) => Ok(None),
            Ok(item) if !item.ask.is_empty() => {
                let found = self.look(&item)?;
                let sends = found.and_then(|f| item.value(&f)).map(|v| v != 0.0);
                self.sends = sends.unwrap_or(false);
                if before && !self.sends {
                    self.listen_again();
                }
                Ok(sends)
            }
            _ => Ok(None),
        }
    }

    fn when(&self, name: &str) -> When {
        self.radio.item(name).map(|i| i.when).unwrap_or_default()
    }

    fn value(&mut self, name: &str) -> Result<Option<f64>> {
        let item = self.item(name)?;
        if self.is_busy() {
            return Ok(self.known.get(name).copied());
        }
        let now = if self.sends {
            When::Sending
        } else {
            When::Receiving
        };
        let meter = matches!(item.control.kind, Kind::Meter { .. });
        let silent = !meter && item.when != When::Always && item.when != now;
        if silent || !item.is_readable() {
            return Ok(self.known.get(name).copied());
        }
        let value = self.look(&item)?.and_then(|f| item.value(&f));
        if let Some(value) = value {
            self.known.insert(name.into(), value);
        }
        if name == "scope_span"
            && let (Kind::Choice(all), Some(value)) = (&item.control.kind, value)
        {
            let label = all.get(value as usize).map(String::as_str).unwrap_or("");
            // To each side, or as a whole.
            let (label, sides) = match label.strip_prefix('±') {
                Some(rest) => (rest, 2.0),
                None => (label, 1.0),
            };
            let number = label.split(' ').next().and_then(|n| n.parse::<f64>().ok());
            self.width = number.map_or(0.0, |n| n * sides * 1000.0);
        }
        Ok(value)
    }

    fn set_frequency(&mut self, hz: f64) -> Result<()> {
        if self.is_busy() {
            return Err(Error::Rejected);
        }
        if self.radio.whole.is_some() {
            let before = self.told.0.replace(hz);
            return self.tell_whole().inspect_err(|_| self.told.0 = before);
        }
        self.set("a", hz)?;
        self.told.0 = Some(hz);
        Ok(())
    }

    fn set_mode(&mut self, name: &str) -> Result<()> {
        if self.is_busy() {
            return Err(Error::Rejected);
        }
        let item = self.item("mode")?;
        let (name, code) = self.radio.mode(name).ok_or(Error::Rejected)?.clone();
        if item.in_whole {
            self.parts.insert("mode".into(), code);
            self.tell_whole()?;
        } else {
            let commands = item.fill(&Content::code(&code)).ok_or(Error::Rejected)?;
            self.tell_all(&commands)?;
        }
        self.told.1 = Some(name);
        Ok(())
    }

    fn set(&mut self, name: &str, value: f64) -> Result<()> {
        if self.is_busy() {
            return Err(Error::Rejected);
        }
        let item = self.item(name)?;
        if let Some((other, by)) = &item.of {
            let next = self.next(other, *by)?;
            return self.set(other, next);
        }
        if item.in_whole {
            let code = item.code(value).ok_or(Error::Rejected)?;
            self.parts.insert(name.into(), code.into());
            self.tell_whole()?;
            self.known.insert(name.into(), value);
            return Ok(());
        }
        if !item.toggle.is_empty() {
            self.last = None;
            if self.value(name)? == Some(value) {
                return Ok(());
            }
        }
        let mode = self.radio.modes.iter().find(|m| m.0 == self.mode);
        let item = item.with_mode(mode.map_or("", |m| m.1.as_str()));
        let commands = match item.control.kind {
            Kind::Action => match &item.takes {
                Some(other) => {
                    let value = self.known.get(other).ok_or(Error::Rejected)?;
                    item.fill(&Content::number(self.item(other)?.raw(*value)))
                }
                None => item.fill(&Content::default()),
            },
            _ => item.commands(value),
        };
        let commands = commands.filter(|c| !c.is_empty()).ok_or(Error::Rejected)?;
        let done = self.tell_all(&commands);
        match self.tell_all(item.back()) {
            Ok(()) | Err(Error::Rejected) => {}
            Err(e) => return Err(e),
        }
        done?;
        if item.control.kind != Kind::Action {
            self.known.insert(name.into(), value);
        }
        Ok(())
    }

    fn sends(&self, name: &str) -> bool {
        self.radio.item(name).is_none_or(|i| i.sends)
    }

    fn key(&mut self, on: bool, sound: bool) -> Result<()> {
        if let (Some(cable), Some(radio)) = (self.cable.clone(), self.radio.sound.clone()) {
            if on && cable.has_sender() {
                if self.pace.is_none() {
                    if !self.hears {
                        self.tell_all(&radio.on)?;
                        self.hears = true;
                    }
                    // One that knows nothing of sound would transmit and take every sample for a command.
                    let end = Instant::now() + PROOF;
                    while !cable.is_proven() && Instant::now() < end {
                        self.wire.read(&mut self.heard, Duration::from_millis(20))?;
                    }
                    if !cable.is_proven() {
                        cable.give_up();
                        return Err(Error::Rejected);
                    }
                    // It cannot answer any more after that.
                    self.last = None;
                    self.wire.write(&radio.key)?;
                    self.pace = Some(Pace::begin());
                }
                self.sends = true;
                return Ok(());
            }
            if self.pace.is_some() {
                self.tell(&radio.release)?;
                (self.pace, self.sends) = (None, false);
                self.listen_again();
                return Ok(());
            }
            if on && self.hears {
                // Otherwise it would wait for sound from here instead of taking its microphone.
                self.hears = false;
                self.tell_all(&radio.off)?;
            }
        }
        let item = self.item("ptt")?;
        let commands = match on && sound && !item.on_data.is_empty() {
            true => Some(item.on_data.clone()),
            false => item.commands(if on { 1.0 } else { 0.0 }),
        };
        // What it said last is all there is to show while it transmits.
        let last = self.last.take();
        self.tell_all(&commands.ok_or(Error::Rejected)?)?;
        self.keyed = on;
        if self.cable.is_some() {
            self.sends = on;
            if !on {
                self.listen_again();
            }
        }
        self.last = last.filter(|l| self.is_too_long(l.1.len()));
        Ok(())
    }

    fn line(&mut self, line: Line, on: bool) -> Result<()> {
        self.wire.line(line, on)
    }

    fn morse(&mut self, text: &str) -> Result<usize> {
        let morse = self.radio.morse.clone().ok_or(Error::Rejected)?;
        if let Some((question, pattern)) = &morse.room {
            let found = self.ask(question, pattern)?;
            if !same_code("0", &found.code) {
                return Ok(0);
            }
        }
        // Between two words, if there is a gap.
        let mut end = text
            .char_indices()
            .nth(morse.size)
            .map_or(text.len(), |c| c.0);
        if end < text.len()
            && let Some(gap) = text[..end].rfind(' ')
        {
            end = gap + 1;
        }
        let part = Content {
            text: text[..end]
                .to_uppercase()
                .chars()
                .filter(|c| MORSE.contains(*c))
                .collect(),
            ..Default::default()
        };
        if !part.text.is_empty() {
            let command = morse.send.write(&part).ok_or(Error::Rejected)?;
            self.tell(&command)?;
        }
        Ok(end)
    }

    fn morse_is_counted(&self) -> bool {
        self.radio.morse.as_ref().is_some_and(|m| m.room.is_some())
    }

    fn stop_morse(&mut self) -> Result<()> {
        match self.radio.morse.clone() {
            Some(morse) => self.tell_all(&morse.stop),
            None => Ok(()),
        }
    }

    fn raw(&mut self, text: &str) -> Result<String> {
        if self.is_busy() {
            return Err(Error::Rejected);
        }
        let commands = typed(&self.radio, text).ok_or(Error::Rejected)?;
        self.last = None;
        self.drain()?;
        let mut answers = Vec::new();
        for command in commands {
            self.send(&command)?;
            let mut wait = Duration::from_millis(350);
            while let Some(answer) = self.frame(wait, &[], 1)? {
                answers.push(self.show(&answer));
                wait = Duration::from_millis(40);
            }
        }
        Ok(match self.radio.protocol {
            Protocol::Five => answers.join(" "),
            _ => answers.join("\n"),
        })
    }

    fn raw_sends(&self, text: &str) -> bool {
        makes_it_send(&self.radio, text)
    }

    fn spectrum(&mut self, on: bool) -> Result<()> {
        let scope = self.radio.scope.clone().ok_or(Error::Rejected)?;
        let (mut all, serial) = match on {
            true => (&scope.on, &scope.on_serial),
            false => (&scope.off, &scope.off_serial),
        };
        if !self.lan && !serial.is_empty() {
            all = serial;
        }
        self.tell_all(all)
    }

    fn sweep(&mut self) -> Option<Sweep> {
        self.sweep.take()
    }

    fn sub_sweep(&mut self) -> Option<Sweep> {
        self.sub_sweep.take()
    }

    fn menu(&mut self, number: u32) -> Result<String> {
        let menu = self.radio.menu.clone().ok_or(Error::Rejected)?;
        let wanted = Content::number(number.into());
        let question = menu.ask.write(&wanted).ok_or(Error::Rejected)?;
        let found = self.ask(&question, &menu.answer)?;
        // Not every radio repeats the number.
        match found.number.is_none() || found.number == wanted.number {
            true => Ok(found.text),
            false => Err(Error::Rejected),
        }
    }

    fn set_menu(&mut self, number: u32, value: &str) -> Result<()> {
        let menu = self.radio.menu.clone().ok_or(Error::Rejected)?;
        let content = Content {
            number: Some(number.into()),
            text: value.into(),
            ..Default::default()
        };
        let command = menu.set.write(&content).ok_or(Error::Rejected)?;
        // Nothing in the value may end the command and begin another one.
        let body = match self.radio.protocol {
            Protocol::Civ => &command[..],
            _ => value.as_bytes(),
        };
        let is_safe = |b: &u8| match self.radio.protocol {
            Protocol::Civ => *b < 0xfa,
            _ => *b != self.radio.end && (b' '..=b'~').contains(b),
        };
        if !body.iter().all(is_safe) {
            return Err(Error::Rejected);
        }
        self.tell(&command)
    }

    fn idle(&mut self) -> Result<()> {
        self.wire.keep()?;
        self.follow_sound()?;
        self.drain()
    }

    fn has_sound_to_send(&self) -> bool {
        self.is_busy() || self.cable.as_ref().is_some_and(|c| c.has_sender())
    }

    fn calm(&self) -> Duration {
        match self.hears {
            true => CALM,
            false => Duration::ZERO,
        }
    }
}
