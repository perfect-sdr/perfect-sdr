// SPDX-License-Identifier: MPL-2.0

//! HackRF One and its relatives on USB.
//!
//! An address is `usb:hackrf`, the first one, or `usb:hackrf/SERIAL`. The requests are those of the maker's own library.
//! The converter has only eight bits, so it always runs faster than needed and the rate is lowered here, which also
//! keeps what lies beside the band out of it.

mod send;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use num_complex::Complex32;

use crate::devices::Stick;
use crate::level::AutoGain;
use crate::resample::Narrower;
use crate::usb::{self, BulkPipe, Found, Pipe, Wires};
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

pub(crate) const KIND: &str = "hackrf";
/// HackRF One and Pro, Jawbreaker and rad1o.
const NUMBERS: [(u16, u16); 3] = [(0x1d50, 0x6089), (0x1d50, 0x604b), (0x1d50, 0xcc15)];

/// Lowest and highest frequency in Hz.
const RANGE: (f64, f64) = (1e6, 6000e6);

/// 3 ms.
const BLOCK_BYTES: usize = 32 * 1024;
const BLOCKS: usize = 32;
/// What is delivered at once while the board sends and hears nothing.
const SILENCE: Duration = Duration::from_millis(20);

/// Numbers of the requests.
const SET_MODE: u8 = 1;
const SET_RATE: u8 = 6;
const SET_FILTER: u8 = 7;
const SET_FREQUENCY: u8 = 16;
const SET_AMPLIFIER: u8 = 17;
const SET_FIRST_GAIN: u8 = 19;
const SET_SECOND_GAIN: u8 = 20;
const SET_ANTENNA_POWER: u8 = 23;

/// Widths of the analog filter in Hz, lowest first.
const FILTERS: [u32; 16] = [
    1_750_000, 2_500_000, 3_500_000, 5_000_000, 5_500_000, 6_000_000, 7_000_000, 8_000_000,
    9_000_000, 10_000_000, 12_000_000, 14_000_000, 15_000_000, 20_000_000, 24_000_000, 28_000_000,
];

/// What the board does. A HackRF can only do one thing at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off = 0,
    Receive = 1,
    Send = 2,
}

/// How the gain is shared out between the amplifier at the antenna, the one behind it and the one before the converter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    amplifier: bool,
    first: u8,
    second: u8,
}

const fn step(amplifier: bool, first: u8, second: u8) -> Step {
    Step {
        amplifier,
        first,
        second,
    }
}

/// What the amplifier at the antenna adds in dB.
const AMPLIFIER_DB: i32 = 11;

/// Lowest first. The amplifier at the antenna breaks when a strong signal reaches it, so it comes last.
const STEPS: [Step; 17] = [
    step(false, 0, 0),
    step(false, 8, 0),
    step(false, 16, 0),
    step(false, 16, 8),
    step(false, 24, 8),
    step(false, 24, 16),
    step(false, 32, 16),
    step(false, 32, 24),
    step(false, 40, 24),
    step(false, 40, 30),
    step(false, 40, 36),
    step(false, 40, 42),
    step(true, 40, 36),
    step(true, 40, 42),
    step(true, 40, 48),
    step(true, 40, 56),
    step(true, 40, 62),
];

/// Automatic gain never switches the amplifier at the antenna on.
const AUTO_STEPS: usize = 12;
const FIRST_AUTO_STEP: usize = 6;

pub(crate) fn list() -> Vec<Stick> {
    usb::sticks(KIND, "HackRF", found())
}

fn found() -> io::Result<Vec<Found>> {
    // Written with many zeros before it.
    usb::found(&NUMBERS, |serial| serial.trim_start_matches('0'))
}

pub(crate) fn connect(serial: Option<&str>) -> io::Result<Receiver> {
    let (found, interface) = usb::open(found()?, serial, None)?;
    let closed = Arc::new(AtomicBool::new(false));
    let sends = Arc::new(AtomicBool::new(false));
    let pipe = BulkPipe::new(&interface, BLOCKS, BLOCK_BYTES, closed.clone())?;
    let pipe = pipe.silent_during(sends.clone());
    let outlet = send::outlet(interface.clone());
    start(
        found.name("HackRF"),
        interface,
        (pipe, outlet),
        closed,
        sends,
    )
}

/// The requests that a HackRF understands.
pub(crate) struct Board<W>(W);

impl<W: Wires> Board<W> {
    pub fn new(wires: W) -> Self {
        Self(wires)
    }

    pub fn set_mode(&self, mode: Mode) -> io::Result<()> {
        self.0.write(SET_MODE, mode as u16, 0, &[])
    }

    pub fn set_frequency(&self, hz: u64) -> io::Result<()> {
        let (mhz, rest) = ((hz / 1_000_000) as u32, (hz % 1_000_000) as u32);
        let data = [mhz.to_le_bytes(), rest.to_le_bytes()].concat();
        self.0.write(SET_FREQUENCY, 0, 0, &data)
    }

    /// The rate of the converter in Hz, and the width of the analog filter before it.
    pub fn set_rate(&self, rate: u32, filter: u32) -> io::Result<()> {
        let divider = 1u32;
        let data = [rate.to_le_bytes(), divider.to_le_bytes()].concat();
        self.0.write(SET_RATE, 0, 0, &data)?;
        let (low, high) = (filter as u16, (filter >> 16) as u16);
        self.0.write(SET_FILTER, low, high, &[])
    }

    /// The amplifier at the antenna, for receiving and for sending.
    pub fn set_amplifier(&self, on: bool) -> io::Result<()> {
        self.0.write(SET_AMPLIFIER, on.into(), 0, &[])
    }

    /// The power for an active antenna, which can harm others.
    pub fn set_antenna_power(&self, on: bool) -> io::Result<()> {
        self.0.write(SET_ANTENNA_POWER, on.into(), 0, &[])
    }

    fn set_gain(&self, step: Step) -> io::Result<()> {
        self.set_amplifier(step.amplifier)?;
        self.amplify(SET_FIRST_GAIN, step.first)?;
        self.amplify(SET_SECOND_GAIN, step.second)
    }

    fn amplify(&self, request: u8, db: u8) -> io::Result<()> {
        // The board says whether it likes the value.
        match self.0.read(request, 0, db.into(), 1)?.first() {
            Some(1..) => Ok(()),
            _ => Err(io::Error::other("the HackRF refuses this gain")),
        }
    }
}

/// The narrowest filter that lets this width through.
pub(crate) fn filter_for(width: u32) -> u32 {
    let widest = FILTERS[FILTERS.len() - 1];
    FILTERS.into_iter().find(|f| *f >= width).unwrap_or(widest)
}

/// The rate at which the converter runs for this one.
fn converter_rate(rate: u32) -> u32 {
    // Below about 2 MS/s the board does not work well, and twice the rate keeps the edges of its filter away.
    rate * 4_000_000u32.div_ceil(rate).max(2)
}

/// What both halves know.
struct Shared {
    rate: u32,
    frequency: Option<u64>,
    /// Of the gain, see [`STEPS`].
    step: usize,
    auto: Option<AutoGain>,
}

struct Common<W> {
    board: Board<W>,
    outlet: send::OpenOutlet,
    /// While it sends, what is set for the receiver waits.
    sends: Arc<AtomicBool>,
    shared: Mutex<Shared>,
}

impl<W> Common<W> {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sends(&self) -> bool {
        self.sends.load(Relaxed)
    }
}

impl<W: Wires> Common<W> {
    /// Switches the receiver on as it was set.
    fn receive(&self, shared: &Shared) -> io::Result<()> {
        let rate = shared.rate;
        self.board
            .set_rate(converter_rate(rate), filter_for(rate))?;
        if let Some(hz) = shared.frequency {
            self.board.set_frequency(hz)?;
        }
        self.board.set_gain(STEPS[shared.step])?;
        self.board.set_mode(Mode::Receive)
    }
}

fn info(name: String) -> ReceiverInfo {
    let gain =
        |s: Step| 10 * (i32::from(s.first + s.second) + if s.amplifier { AMPLIFIER_DB } else { 0 });
    ReceiverInfo {
        name,
        gains: STEPS.map(gain).to_vec(),
        gain_count: STEPS.len(),
        range: RANGE,
        fixed: None,
        bypass: false,
        gain_is_fixed: false,
        rates: Vec::new(),
        is_shared: false,
    }
}

fn start<W: Wires + 'static>(
    name: String,
    wires: W,
    (pipe, outlet): (impl Pipe + 'static, send::OpenOutlet),
    closed: Arc<AtomicBool>,
    sends: Arc<AtomicBool>,
) -> io::Result<Receiver> {
    let board = Board::new(wires);
    // It keeps what the last program has set.
    board.set_mode(Mode::Off)?;
    board.set_antenna_power(false)?;
    let rate = 960_000;
    let common = Arc::new(Common {
        board,
        outlet,
        sends,
        shared: Mutex::new(Shared {
            rate,
            frequency: None,
            step: FIRST_AUTO_STEP,
            auto: Some(AutoGain::new(AUTO_STEPS, FIRST_AUTO_STEP)),
        }),
    });
    common.receive(&common.shared())?;
    Ok(Receiver {
        info: info(name.clone()),
        stream: Box::new(Stream {
            pipe,
            common: common.clone(),
            bytes: Vec::new(),
            wide: Vec::new(),
            narrower: (rate, Narrower::new(converter_rate(rate), rate)),
        }),
        control: Box::new(HackRf {
            name,
            common,
            closed,
        }),
    })
}

struct Stream<W, P> {
    pipe: P,
    common: Arc<Common<W>>,
    bytes: Vec<u8>,
    wide: Vec<Complex32>,
    /// And the rate it makes.
    narrower: (u32, Narrower),
}

impl<W: Wires, P: Pipe> SampleStream for Stream<W, P> {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            if self.common.sends() {
                std::thread::sleep(SILENCE);
                let rate = self.common.shared().rate as usize;
                samples.resize(
                    rate * SILENCE.as_millis() as usize / 1000,
                    Complex32::default(),
                );
                return Ok(());
            }
            self.pipe.next(&mut self.bytes)?;
            let level = |byte: u8| f32::from(byte as i8) / 128.0;
            let (pairs, _) = self.bytes.as_chunks::<2>();
            self.wide.clear();
            self.wide.extend(
                pairs
                    .iter()
                    .map(|p| Complex32::new(level(p[0]), level(p[1]))),
            );
            let mut shared = self.common.shared();
            let rate = shared.rate;
            if self.common.sends() {
                continue;
            }
            if let Some(auto) = &mut shared.auto
                && let Some(step) = auto.see(&self.wide, converter_rate(rate))
            {
                shared.step = step;
                self.common.board.set_gain(STEPS[step])?;
            }
            drop(shared);
            if self.narrower.0 != rate {
                self.narrower = (rate, Narrower::new(converter_rate(rate), rate));
            }
            self.narrower.1.process(&self.wide, samples);
        }
        Ok(())
    }
}

struct HackRf<W: Wires> {
    name: String,
    common: Arc<Common<W>>,
    closed: Arc<AtomicBool>,
}

impl<W: Wires + 'static> Control for HackRf<W> {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let (lowest, highest) = (RANGE.0 as u64, RANGE.1 as u64);
        let hz = hz.clamp(lowest, highest);
        let mut shared = self.common.shared();
        shared.frequency = Some(hz);
        match self.common.sends() {
            true => Ok(()),
            false => self.common.board.set_frequency(hz),
        }
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        let mut shared = self.common.shared();
        if !self.common.sends() {
            let converter = converter_rate(rate);
            self.common.board.set_rate(converter, filter_for(rate))?;
        }
        shared.rate = rate;
        Ok(())
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let mut shared = self.common.shared();
        let step = match gain {
            Gain::Auto if shared.auto.is_some() => return Ok(()),
            Gain::Auto => {
                shared.auto = Some(AutoGain::new(AUTO_STEPS, FIRST_AUTO_STEP));
                FIRST_AUTO_STEP
            }
            Gain::Step(step) => {
                shared.auto = None;
                step.min(STEPS.len() - 1)
            }
        };
        shared.step = step;
        match self.common.sends() {
            true => Ok(()),
            false => self.common.board.set_gain(STEPS[step]),
        }
    }

    fn transmitter(&self) -> Option<Arc<dyn crate::send::Transmitter>> {
        Some(Arc::new(send::HackRfTransmitter {
            name: self.name.clone(),
            common: self.common.clone(),
            closed: self.closed.clone(),
        }))
    }

    fn close(&mut self) {
        switch_off(&self.common, &self.closed);
    }
}

fn switch_off<W: Wires>(common: &Common<W>, closed: &AtomicBool) {
    {
        let _shared = common.shared();
        if !closed.swap(true, Relaxed) {
            // Fails if it was unplugged, and then there is nothing to switch off.
            let _ = common.board.set_amplifier(false);
            let _ = common.board.set_mode(Mode::Off);
        }
    }
}

impl<W: Wires> Drop for HackRf<W> {
    fn drop(&mut self) {
        switch_off(&self.common, &self.closed);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::usb::tests::{FakeOutlet, FakePipe, FakeWires, Sent, Written};

    pub fn made_up(blocks: Vec<Vec<u8>>) -> (Arc<FakeWires>, Sent, Receiver) {
        let wires = FakeWires::new(|_, _, _, _| vec![1]);
        let pipe = FakePipe(blocks.into());
        let sent = Sent::default();
        let outlet = FakeOutlet(sent.clone());
        let receiver = start(
            "HackRF One".into(),
            wires.clone(),
            (pipe, Box::new(move || Ok(Box::new(outlet.clone())))),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        (wires, sent, receiver.unwrap())
    }

    pub fn gain(amplifier: u16, first: u16, second: u16) -> [Written; 3] {
        [
            (17, amplifier, 0, vec![]),
            (19, 0, first, vec![]),
            (20, 0, second, vec![]),
        ]
    }

    #[test]
    fn is_told_what_to_do() {
        let (wires, _, mut receiver) = made_up(Vec::new());
        let info = &receiver.info;
        assert_eq!(info.gain_count, info.gains.len());
        assert!(info.gains.is_sorted_by(|a, b| a < b), "{:?}", info.gains);
        assert_eq!(info.range, (1e6, 6e9));
        let first = wires.take();
        assert_eq!(first[0], (1, 0, 0, vec![]), "off");
        assert_eq!(first[1], (23, 0, 0, vec![]), "no power to the antenna");
        assert_eq!(first.last(), Some(&(1, 1, 0, vec![])), "receiving");

        let control = &mut receiver.control;
        control.set_frequency(5_760_100_250).unwrap();
        let hz = [&5760u32.to_le_bytes()[..], &100_250u32.to_le_bytes()].concat();
        assert_eq!(wires.take(), [(16, 0, 0, hz)]);

        control.set_sample_rate(2_400_000).unwrap();
        let rate = [&4_800_000u32.to_le_bytes()[..], &1u32.to_le_bytes()].concat();
        // 2.5 MHz in two halves.
        assert_eq!(wires.take(), [(6, 0, 0, rate), (7, 9632, 38, vec![])]);

        control.set_gain(Gain::Step(3)).unwrap();
        assert_eq!(wires.take(), gain(0, 16, 8));
        control.set_gain(Gain::Step(99)).unwrap();
        assert_eq!(wires.take(), gain(1, 40, 62));
        control.set_gain(Gain::Auto).unwrap();
        assert_eq!(wires.take(), gain(0, 32, 16));
        control.close();
        drop(receiver);
        assert_eq!(wires.take(), [(17, 0, 0, vec![]), (1, 0, 0, vec![])]);
    }

    #[test]
    fn runs_the_converter_faster_than_needed() {
        for rate in [960_000, 1_920_000, 2_400_000] {
            let converter = converter_rate(rate);
            assert!((4_000_000..=6_000_000).contains(&converter));
            assert!(converter.is_multiple_of(rate) && filter_for(rate) >= rate);
            // What the filter lets through at its other end does not fall into the band.
            assert!(converter - rate / 2 > filter_for(rate) / 2);
        }
        assert_eq!(filter_for(99_000_000), 28_000_000);
    }

    #[test]
    fn delivers_the_signal() {
        // An eighth of the converter's rate, at half the level.
        let tone = |i: usize| {
            let turn = i as f64 / 8.0 * std::f64::consts::TAU;
            [
                (turn.cos() * 64.0) as i8 as u8,
                (turn.sin() * 64.0) as i8 as u8,
            ]
        };
        let block: Vec<u8> = (0..BLOCK_BYTES / 2).flat_map(tone).collect();
        let (_, _, mut receiver) = made_up(vec![block; 3]);
        receiver.control.set_sample_rate(2_400_000).unwrap();
        let mut samples = Vec::new();
        for _ in 0..3 {
            receiver.stream.read(&mut samples).unwrap();
            assert_eq!(samples.len(), BLOCK_BYTES / 4);
        }
        // Now a quarter turn from one sample to the next, in the same direction.
        for pair in samples.windows(2) {
            assert!((pair[0].norm() - 0.5).abs() < 0.02, "{}", pair[0]);
            let turned = pair[0] * Complex32::new(0.0, 1.0);
            assert!((turned - pair[1]).norm() < 0.03);
        }
        let error = receiver.stream.read(&mut samples).unwrap_err();
        assert!(error.to_string().contains("unplugged"));
    }

    #[test]
    fn sets_the_gain_by_itself() {
        // Driven to its end.
        let (wires, _, mut receiver) = made_up(vec![vec![127; BLOCK_BYTES]; 400]);
        wires.take();
        let mut samples = Vec::new();
        for _ in 0..200 {
            receiver.stream.read(&mut samples).unwrap();
        }
        let steps = wires.take();
        assert_eq!(&steps[..3], &gain(0, 24, 16));
        assert_eq!(&steps[steps.len() - 3..], &gain(0, 0, 0));
        // With a gain chosen by hand it leaves that alone.
        receiver.control.set_gain(Gain::Step(5)).unwrap();
        wires.take();
        for _ in 0..200 {
            receiver.stream.read(&mut samples).unwrap();
        }
        assert_eq!(wires.take(), []);
    }

    #[test]
    fn says_when_a_gain_is_refused() {
        let board = Board::new(FakeWires::new(|_, _, _, _| vec![0]));
        assert!(board.set_gain(STEPS[0]).is_err());
    }
}
