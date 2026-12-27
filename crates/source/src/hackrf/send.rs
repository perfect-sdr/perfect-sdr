// SPDX-License-Identifier: MPL-2.0

//! Sending with a HackRF. It cannot receive meanwhile: its receiver delivers silence, and goes on as before afterwards.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::*;
use crate::send::{Carrier, SendInfo, Sending, Transmitter};
use crate::usb::{BulkOutlet, Outlet};

/// Samples per second while it sends. Slower the board does not work well.
const RATE: u32 = 4_800_000;
/// The narrowest filter keeps the copies of the signal around the rate away.
const FILTER: u32 = FILTERS[0];
/// 3 ms.
const BLOCK_BYTES: usize = 32 * 1024;
/// What waits to be sent, in case this computer is busy.
const BLOCKS: usize = 16;
/// Of the amplifier before the one at the antenna.
const MOST_GAIN: f32 = 47.0;
const SET_SEND_GAIN: u8 = 21;

/// Makes the way for the samples.
pub(super) type OpenOutlet = Box<dyn Fn() -> io::Result<Box<dyn Outlet>> + Send + Sync>;

/// The endpoint for samples of this board.
pub(super) fn outlet(interface: nusb::Interface) -> OpenOutlet {
    Box::new(move || Ok(Box::new(BulkOutlet::new(&interface, 0x02, BLOCKS)?)))
}

/// Whether the amplifier at the antenna is on, and what the other one adds.
fn share(db: f32) -> (bool, u8) {
    let amplifier = AMPLIFIER_DB as f32;
    let on = db > -amplifier;
    let rest = MOST_GAIN + db + if on { 0.0 } else { amplifier };
    (on, rest.clamp(0.0, MOST_GAIN) as u8)
}

impl<W: Wires> Board<W> {
    fn set_power(&self, db: f32) -> io::Result<()> {
        let (amplifier, gain) = share(db);
        // Never both high for a moment.
        if !amplifier {
            self.set_amplifier(false)?;
        }
        self.amplify(SET_SEND_GAIN, gain)?;
        if amplifier {
            self.set_amplifier(true)?;
        }
        Ok(())
    }
}

pub(super) struct HackRfTransmitter<W> {
    pub name: String,
    pub common: Arc<Common<W>>,
    pub closed: Arc<AtomicBool>,
}

impl<W: Wires + 'static> Transmitter for HackRfTransmitter<W> {
    fn info(&self) -> SendInfo {
        SendInfo {
            name: self.name.clone(),
            range: RANGE,
            power: (-MOST_GAIN - AMPLIFIER_DB as f32, 0.0),
            duplex: false,
        }
    }

    fn open(&self, carrier: Carrier) -> io::Result<Box<dyn Sending>> {
        if !(RANGE.0..=RANGE.1).contains(&carrier.frequency) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "this radio cannot send on this frequency",
            ));
        }
        // Held until it is done, so that nothing changes meanwhile.
        let shared = self.common.shared();
        if self.closed.load(Relaxed) {
            return Err(io::Error::other("closed"));
        }
        if self.common.sends.swap(true, Relaxed) {
            return Err(io::Error::other("the radio is sending already"));
        }
        // From here on it goes back to receiving, also after an error.
        let mut sending = HackRfSending {
            common: self.common.clone(),
            closed: self.closed.clone(),
            outlet: None,
            waiting: Vec::with_capacity(BLOCK_BYTES),
            frequency: carrier.frequency,
            is_on: true,
        };
        let begun = sending.begin(carrier, &self.common.outlet);
        drop(shared);
        begun?;
        Ok(Box::new(sending))
    }
}

struct HackRfSending<W: Wires> {
    common: Arc<Common<W>>,
    closed: Arc<AtomicBool>,
    outlet: Option<Box<dyn Outlet>>,
    waiting: Vec<u8>,
    frequency: f64,
    is_on: bool,
}

impl<W: Wires> HackRfSending<W> {
    fn begin(&mut self, carrier: Carrier, outlet: &OpenOutlet) -> io::Result<()> {
        let board = &self.common.board;
        board.set_mode(Mode::Off)?;
        board.set_amplifier(false)?;
        board.set_antenna_power(false)?;
        board.set_rate(RATE, FILTER)?;
        board.set_frequency(carrier.frequency.round() as u64)?;
        self.outlet = Some(outlet()?);
        board.set_mode(Mode::Send)?;
        board.set_power(carrier.power_db)
    }

    fn check(&self) -> io::Result<()> {
        match self.closed.load(Relaxed) || !self.is_on {
            true => Err(io::Error::other("closed")),
            false => Ok(()),
        }
    }
}

impl<W: Wires> Sending for HackRfSending<W> {
    fn rate(&self) -> u32 {
        RATE
    }

    fn frequency(&self) -> f64 {
        self.frequency
    }

    fn write(&mut self, samples: &[Complex32]) -> io::Result<()> {
        self.check()?;
        let level = |x: f32| (x.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
        for x in samples {
            self.waiting.extend([level(x.re), level(x.im)]);
            if self.waiting.len() == BLOCK_BYTES {
                let block = std::mem::replace(&mut self.waiting, Vec::with_capacity(BLOCK_BYTES));
                let outlet = self.outlet.as_mut();
                outlet
                    .ok_or_else(|| io::Error::other("closed"))?
                    .write(block)?;
            }
        }
        Ok(())
    }

    fn set_frequency(&mut self, hz: f64) -> io::Result<()> {
        self.check()?;
        let hz = hz.clamp(RANGE.0, RANGE.1).round();
        self.common.board.set_frequency(hz as u64)?;
        self.frequency = hz;
        Ok(())
    }

    fn set_power(&mut self, db: f32) -> io::Result<()> {
        self.check()?;
        self.common.board.set_power(db)
    }

    fn stop(&mut self) -> io::Result<()> {
        if !std::mem::take(&mut self.is_on) {
            return Ok(());
        }
        let shared = self.common.shared();
        let board = &self.common.board;
        // Each of them takes the power away, so one that fails does not keep the others from it.
        let quiet = [
            board.set_amplifier(false),
            board.set_mode(Mode::Off),
            board.amplify(SET_SEND_GAIN, 0),
        ];
        self.outlet = None;
        let back = match self.closed.load(Relaxed) {
            true => Ok(()),
            false => self.common.receive(&shared),
        };
        self.common.sends.store(false, Relaxed);
        quiet.into_iter().chain([back]).collect()
    }
}

impl<W: Wires> Drop for HackRfSending<W> {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::tests::{gain, made_up};
    use super::*;

    const CARRIER: Carrier = Carrier {
        frequency: 145_500_000.0,
        power_db: -30.0,
    };

    #[test]
    fn shares_the_power_out() {
        assert_eq!(share(0.0), (true, 47));
        assert_eq!(share(-10.0), (true, 37));
        // The same power with and without the amplifier at the antenna.
        assert_eq!(share(-11.0), (false, 47));
        assert_eq!(share(-30.0), (false, 28));
        assert_eq!(share(-99.0), (false, 0));
        assert_eq!(share(9.0), (true, 47));
    }

    #[test]
    fn sends_and_receives_again() {
        let (wires, sent, mut receiver) = made_up(vec![vec![0; 8192]; 9]);
        receiver.control.set_frequency(145_000_000).unwrap();
        receiver.control.set_gain(Gain::Step(3)).unwrap();
        let transmitter = receiver.control.transmitter().unwrap();
        assert!(!transmitter.info().duplex);
        let outside = Carrier {
            frequency: 7e9,
            ..CARRIER
        };
        assert!(transmitter.open(outside).is_err());
        wires.take();

        let mut sending = transmitter.open(CARRIER).unwrap();
        assert!(transmitter.open(CARRIER).is_err(), "two at once");
        let told: Vec<_> = wires.take();
        let modes: Vec<_> = told.iter().filter(|w| w.0 == 1).map(|w| w.1).collect();
        assert_eq!(modes, [0, 2]);
        let on = told.iter().position(|w| w.0 == 1 && w.1 == 2).unwrap();
        let hz = [145u32.to_le_bytes(), 500_000u32.to_le_bytes()].concat();
        assert!(told[..on].contains(&(16, 0, 0, hz)));
        assert_eq!(told[on + 1..], [(17, 0, 0, vec![]), (21, 0, 28, vec![])]);

        // Meanwhile it hears nothing, at the usual pace, and what is set comes later.
        let (mut heard, began) = (Vec::new(), Instant::now());
        for _ in 0..5 {
            receiver.stream.read(&mut heard).unwrap();
            assert!(!heard.is_empty() && heard.iter().all(|x| x.norm() == 0.0));
        }
        assert!(began.elapsed() > Duration::from_millis(50));
        receiver.control.set_frequency(144_000_000).unwrap();
        receiver.control.set_gain(Gain::Step(12)).unwrap();
        assert_eq!(wires.take(), []);

        sending
            .write(&vec![Complex32::new(1.0, -0.5); BLOCK_BYTES])
            .unwrap();
        let blocks = std::mem::take(&mut *sent.lock().unwrap());
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0][..4], [127, -64i8 as u8, 127, -64i8 as u8]);
        sending.set_power(0.0).unwrap();
        assert_eq!(wires.take(), [(21, 0, 47, vec![]), (17, 1, 0, vec![])]);

        sending.stop().unwrap();
        assert!(sending.write(&[Complex32::default()]).is_err());
        drop(sending);
        let told = wires.take();
        assert_eq!(told[..2], [(17, 0, 0, vec![]), (1, 0, 0, vec![])]);
        let hz = [144u32.to_le_bytes(), 0u32.to_le_bytes()].concat();
        assert!(told.contains(&(16, 0, 0, hz)));
        assert!(told.windows(3).any(|w| w == gain(1, 40, 36)), "{told:?}");
        assert_eq!(told.last(), Some(&(1, 1, 0, vec![])));
        receiver.stream.read(&mut heard).unwrap();
        assert!(transmitter.open(CARRIER).is_ok());
    }

    #[test]
    fn a_closed_radio_stays_off() {
        let (wires, _, mut receiver) = made_up(Vec::new());
        let transmitter = receiver.control.transmitter().unwrap();
        let mut sending = transmitter.open(CARRIER).unwrap();
        receiver.control.close();
        assert!(sending.write(&[Complex32::default()]).is_err());
        drop(sending);
        let modes: Vec<_> = wires.take().into_iter().filter(|w| w.0 == 1).collect();
        assert_eq!(modes.last(), Some(&(1, 0, 0, vec![])));
        assert!(transmitter.open(CARRIER).is_err());
    }
}
