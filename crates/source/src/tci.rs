// SPDX-License-Identifier: MPL-2.0

//! Radios behind TCI, the open network protocol of Expert Electronics for SunSDR transceivers, which other programs
//! offer too.
//!
//! An address is `tci://host:port`. Commands are short texts such as `dds:0,7100000;`, first the number of the receiver
//! and then the value. Samples come as data with a header of 16 numbers. From the "TCI Protocol" 2.0 of the maker.
//! Nothing here can make the radio transmit.

use std::io;
use std::time::{Duration, Instant};

use num_complex::Complex32;
use tungstenite::Message;

use crate::address::split;
use crate::offers::{self, Offer, offers};
use crate::resample::Resampler;
use crate::web_socket::{self, Connection, Orders};
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

/// What the addresses begin with.
pub const SCHEME: &str = "tci://";
/// Of ExpertSDR3. ExpertSDR2 uses 40001.
pub const DEFAULT_PORT: u16 = 50001;

/// How long the program may take to describe its radio.
const DESCRIPTION: Duration = Duration::from_secs(6);

/// Rates in the protocol.
const RATES: [u32; 4] = [48_000, 96_000, 192_000, 384_000];
/// How much of its rate the radio receives well.
const GOOD_PART: f64 = 0.92;
/// The first receiver of the radio.
const RECEIVER: u32 = 0;

const HEADER: usize = 64;
/// The kind of data with I and Q.
const SIGNAL: u32 = 0;

pub fn connect(rest: &str) -> io::Result<Receiver> {
    let (host, port) = split(rest, DEFAULT_PORT)?;
    let (mut connection, orders) = web_socket::connect(&host, port, "/")?;
    let description = Description::read(&mut connection)?;
    let offers = offers(&RATES, GOOD_PART);
    let offer = offers[offers.len() - 1];
    connection.send(&format!("iq_samplerate:{};", offer.given))?;
    // The radio itself may still be off.
    connection.send("start;")?;
    connection.send(&format!("iq_start:{RECEIVER};"))?;
    Ok(Receiver {
        info: ReceiverInfo {
            name: format!("{} (TCI)", description.name),
            gains: Vec::new(),
            gain_count: 1,
            range: description.range,
            fixed: None,
            bypass: false,
            // The other program has it.
            gain_is_fixed: true,
            rates: offers::rates(&offers),
            is_shared: false,
        },
        stream: Box::new(TciStream {
            connection,
            wide: Vec::new(),
            offer,
            resampler: Resampler::new(offer.given.into(), offer.made.into()),
        }),
        control: Box::new(TciControl(orders)),
    })
}

/// What the program tells at the beginning.
#[derive(Debug, PartialEq)]
struct Description {
    name: String,
    range: (f64, f64),
}

impl Description {
    fn read(connection: &mut Connection) -> io::Result<Self> {
        let mut description = Self {
            name: "Radio".into(),
            range: (10e3, 30e6),
        };
        let limit = Instant::now() + DESCRIPTION;
        while Instant::now() < limit {
            if let Message::Text(text) = connection.next()?
                && description.learn(&text)
            {
                return Ok(description);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "connected, but the other program does not speak TCI",
        ))
    }

    /// Returns whether that was all.
    fn learn(&mut self, text: &str) -> bool {
        for command in text.split(';') {
            let (name, value) = command.split_once(':').unwrap_or((command, ""));
            match name.trim().to_ascii_lowercase().as_str() {
                "device" if !value.is_empty() => self.name = value.trim().into(),
                "vfo_limits" => {
                    let mut limits = value.split(',').map(|x| x.trim().parse::<f64>());
                    if let (Some(Ok(lowest)), Some(Ok(highest))) = (limits.next(), limits.next())
                        && lowest < highest
                    {
                        self.range = (lowest, highest);
                    }
                }
                "ready" => return true,
                _ => {}
            }
        }
        false
    }
}

struct TciStream {
    connection: Connection,
    wide: Vec<Complex32>,
    offer: Offer,
    resampler: Resampler,
}

/// Reads the samples of the receiver and returns their rate, or `None` if this is something else.
fn decode(data: &[u8], samples: &mut Vec<Complex32>) -> Option<u32> {
    let (header, data) = data.split_at_checked(HEADER)?;
    let header = header.as_chunks::<4>().0;
    let number = |i: usize| u32::from_le_bytes(header[i]);
    let (receiver, rate, format, packing) = (number(0), number(1), number(2), number(3));
    if receiver != RECEIVER || number(6) != SIGNAL || packing != 0 || rate == 0 {
        return None;
    }
    // Counted without I and Q being one.
    let count = number(5) as usize / 2;
    let full = 2_147_483_648.0;
    match format {
        0 => {
            let level = |a, b| f32::from(i16::from_le_bytes([a, b])) / 32_768.0;
            let pairs = data.as_chunks::<4>().0.iter().take(count);
            samples.extend(pairs.map(|p| Complex32::new(level(p[0], p[1]), level(p[2], p[3]))));
        }
        1 => {
            let level = |a, b, c| i32::from_le_bytes([0, a, b, c]) as f32 / full;
            let pairs = data.as_chunks::<6>().0.iter().take(count);
            samples.extend(
                pairs.map(|p| Complex32::new(level(p[0], p[1], p[2]), level(p[3], p[4], p[5]))),
            );
        }
        2 | 3 => {
            let level = |x: [u8; 4]| match format {
                2 => i32::from_le_bytes(x) as f32 / full,
                _ => f32::from_le_bytes(x),
            };
            let pairs = data.as_chunks::<4>().0.as_chunks::<2>().0;
            let pairs = pairs.iter().take(count);
            samples.extend(pairs.map(|p| Complex32::new(level(p[0]), level(p[1]))));
        }
        _ => return None,
    }
    Some(rate)
}

impl SampleStream for TciStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            let Message::Binary(data) = self.connection.next()? else {
                continue;
            };
            self.wide.clear();
            let Some(rate) = decode(&data, &mut self.wide) else {
                continue;
            };
            // Another program may have chosen another one.
            if rate != self.offer.given && RATES.contains(&rate) {
                self.offer.given = rate;
                self.resampler = Resampler::new(rate.into(), self.offer.made.into());
            }
            self.resampler.process(&self.wide, samples);
        }
        Ok(())
    }
}

struct TciControl(Orders);

impl Control for TciControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        self.0.send(format!("dds:{RECEIVER},{hz};"))
    }

    /// There is only one that is worth it.
    fn set_sample_rate(&mut self, _rate: u32) -> io::Result<()> {
        Ok(())
    }

    fn set_gain(&mut self, _gain: Gain) -> io::Result<()> {
        Ok(())
    }

    fn close(&mut self) {
        // The program notices the end of the connection and stops the samples.
        self.0.close();
    }
}

impl Drop for TciControl {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_socket::tests::server;

    fn data(numbers: [u32; 8], values: &[u8]) -> Vec<u8> {
        let header = numbers.iter().flat_map(|n| n.to_le_bytes());
        header
            .chain([0; 32])
            .chain(values.iter().copied())
            .collect()
    }

    #[test]
    fn receives_and_never_transmits() {
        let (address, thread) = server(|mut socket| {
            for text in [
                "protocol:ExpertSDR3,2.0;",
                "device:SunSDR2 PRO;vfo_limits:10000,160000000;",
                "receive_only:false;",
                "ready;",
            ] {
                socket.send(Message::text(text)).unwrap();
            }
            let mut told = Vec::new();
            while told.len() < 3 {
                told.push(socket.read().unwrap().into_text().unwrap().to_string());
            }
            assert_eq!(told, ["iq_samplerate:384000;", "start;", "iq_start:0;"]);
            let floats = |count: usize| -> Vec<u8> {
                let pair = [0.5f32.to_le_bytes(), (-0.25f32).to_le_bytes()].concat();
                pair.repeat(count)
            };
            // Sound, and the other receiver.
            let sound = data([0, 48_000, 3, 0, 0, 4, 1, 2], &floats(2));
            let other = data([1, 384_000, 3, 0, 0, 4, 0, 2], &floats(2));
            socket.send(Message::binary(sound)).unwrap();
            socket.send(Message::binary(other)).unwrap();
            for _ in 0..4 {
                let signal = data([0, 384_000, 3, 0, 0, 4096, 0, 2], &floats(2048));
                socket.send(Message::binary(signal)).unwrap();
            }
            let slower = data([0, 192_000, 3, 0, 0, 4096, 0, 2], &floats(2048));
            socket.send(Message::binary(slower)).unwrap();
            let order = socket.read().unwrap();
            assert_eq!(order, Message::text("dds:0,14100000;"));
            assert!(socket.read().is_err(), "closed");
        });
        let mut receiver = connect(&address).unwrap();
        let info = &receiver.info;
        assert_eq!(info.name, "SunSDR2 PRO (TCI)");
        assert_eq!(info.range, (10e3, 160e6));
        assert!(info.gain_is_fixed);
        receiver.control.set_sample_rate(480_000).unwrap();
        receiver.control.set_gain(Gain::Auto).unwrap();
        let mut samples = Vec::new();
        for _ in 0..4 {
            receiver.stream.read(&mut samples).unwrap();
            assert!((samples.len() as f64 - 2560.0).abs() < 100.0);
        }
        assert!((samples[1000] - Complex32::new(0.5, -0.25)).norm() < 1e-3);
        receiver.stream.read(&mut samples).unwrap();
        assert!((samples.len() as f64 - 5120.0).abs() < 200.0);
        receiver.control.set_frequency(14_100_000).unwrap();
        // It goes out with the next read, which ends when the other side has nothing more to say.
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            receiver.control.close();
        });
        assert!(receiver.stream.read(&mut samples).is_err());
        closing.join().unwrap();
        thread.join().unwrap();
    }

    #[test]
    fn reads_every_kind_of_sample() {
        let read = |format: u32, values: &[u8]| {
            let mut samples = Vec::new();
            let data = data([0, 96_000, format, 0, 0, 2, 0, 2], values);
            assert_eq!(decode(&data, &mut samples), Some(96_000));
            samples
        };
        let half = Complex32::new(0.5, -0.5);
        assert_eq!(read(0, &[0, 64, 0, 192]), [half]);
        assert_eq!(read(1, &[0, 0, 64, 0, 0, 192]), [half]);
        assert_eq!(read(2, &[0, 0, 0, 64, 0, 0, 0, 192]), [half]);
        for bad in [vec![], vec![0; 63], data([0, 1, 9, 0, 0, 2, 0, 2], &[])] {
            assert_eq!(decode(&bad, &mut Vec::new()), None);
        }
    }

    #[test]
    fn learns_what_the_radio_is() {
        let mut description = Description {
            name: "Radio".into(),
            range: (1.0, 2.0),
        };
        assert!(!description.learn("VFO_LIMITS:5,x;device:;trx_count:2;"));
        assert_eq!(description.range, (1.0, 2.0));
        assert!(description.learn("DEVICE:MB1; READY;"));
        assert_eq!(description.name, "MB1");
    }
}
