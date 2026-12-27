// SPDX-License-Identifier: MPL-2.0

//! KiwiSDR receivers for shortwave, which many people share over the internet.
//!
//! An address is `kiwi://host:port`. A KiwiSDR shows a web page, but also lets programs in if its owner allows it: there
//! is a number of places for them, and a KiwiSDR without one says so. It sends about 12 kHz of the band. Commands are
//! texts that begin with `SET`, and answers are data that begins with a word of three letters.

use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use num_complex::Complex32;

use crate::address::split;
use crate::offers::{self, Offer, offers};
use crate::resample::Resampler;
use crate::web_socket::{self, Connection, Orders};
use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

/// What the addresses begin with.
pub const SCHEME: &str = "kiwi://";
pub const DEFAULT_PORT: u16 = 8073;

/// How long the KiwiSDR may take until it is ready.
const WELCOME: Duration = Duration::from_secs(10);
/// Without a sign of life it ends the connection.
const SIGN_OF_LIFE: Duration = Duration::from_secs(5);

/// Lowest and highest frequency in Hz.
const RANGE: (f64, f64) = (10e3, 30e6);
/// How much of its rate is received well.
const GOOD_PART: f64 = 0.98;
/// The gain goes from 0 to 120 dB.
const STEP_DB: usize = 5;
const GAIN_COUNT: usize = 25;

/// Bits in the third byte of a block of samples: I and Q, packed, and the other order of bytes.
const IS_SIGNAL: u8 = 0x08;
const IS_PACKED: u8 = 0x10;
const IS_LITTLE: u8 = 0x80;
/// Bytes before the samples: the word, the bits, a number and the level, and then the time by satellite.
const HEADER: usize = 10;
const TIME: usize = 10;

pub fn connect(rest: &str) -> io::Result<Receiver> {
    let (host, port) = split(rest, DEFAULT_PORT)?;
    // Each connection needs another number.
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let number = now.unwrap_or_default().as_millis();
    let path = format!("/kiwi/{number}/SND");
    let (mut connection, orders) = web_socket::connect(&host, port, &path)?;
    // Without a password.
    connection.send("SET auth t=kiwi p=")?;
    let rate = welcome(&mut connection)?;
    let offers = offers(&[rate], GOOD_PART);
    let Some(offer) = offers.first().copied() else {
        return Err(refused("the KiwiSDR names no sample rate"));
    };
    for order in [
        "SET ident_user=Perfect%20SDR",
        "SET squelch=0 max=0",
        "SET genattn=0",
        "SET gen=0 mix=-1",
        "SET compression=0",
        AUTO_GAIN,
        &tune(7_100_000, rate),
        "SET keepalive",
    ] {
        connection.send(order)?;
    }
    Ok(Receiver {
        info: ReceiverInfo {
            name: "KiwiSDR".into(),
            gains: (0..GAIN_COUNT).map(|i| (10 * STEP_DB * i) as i32).collect(),
            gain_count: GAIN_COUNT,
            range: RANGE,
            fixed: None,
            bypass: false,
            gain_is_fixed: false,
            rates: offers::rates(&offers),
            is_shared: true,
        },
        stream: Box::new(KiwiStream {
            connection,
            wide: Vec::new(),
            resampler: Resampler::new(offer.given.into(), offer.made.into()),
            lived: Instant::now(),
        }),
        control: Box::new(KiwiControl { orders, offer }),
    })
}

const AUTO_GAIN: &str = "SET agc=1 hang=0 thresh=-100 slope=6 decay=1000 manGain=50";

fn tune(hz: u64, rate: u32) -> String {
    let edge = rate / 2;
    let khz = hz as f64 / 1000.0;
    format!("SET mod=iq low_cut=-{edge} high_cut={edge} freq={khz:.3}")
}

fn refused(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionRefused, reason)
}

/// Waits until the KiwiSDR lets this program in and tells its sample rate.
fn welcome(connection: &mut Connection) -> io::Result<u32> {
    let limit = Instant::now() + WELCOME;
    let mut is_told = false;
    while Instant::now() < limit {
        let message = connection.next().map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset => {
                refused("the KiwiSDR lets nobody in at the moment")
            }
            _ => e,
        })?;
        let data = message.into_data();
        let rate = news(&data)?;
        // Some wait for this before they tell the exact rate.
        if !is_told && (rate.is_some() || data.starts_with(b"MSG audio_rate=")) {
            is_told = true;
            connection.send("SET AR OK in=12000 out=48000")?;
        }
        if let Some(rate) = rate {
            return Ok(rate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "connected, but this KiwiSDR does not answer programs",
    ))
}

/// Reads a message that is no signal. Returns the sample rate if it tells one, and an error if it ends the connection.
fn news(data: &[u8]) -> io::Result<Option<u32>> {
    let Some(text) = data.strip_prefix(b"MSG ") else {
        return Ok(None);
    };
    let text = String::from_utf8_lossy(text);
    let mut rate = None;
    for word in text.split_ascii_whitespace() {
        let (name, value) = word.split_once('=').unwrap_or((word, ""));
        match (name, value) {
            ("too_busy", _) => {
                return Err(refused(
                    "all places of this KiwiSDR are taken, or its owner lets no programs in",
                ));
            }
            ("badp", "0") => {}
            ("badp", _) => {
                return Err(refused(
                    "this KiwiSDR wants a password, or its owner lets you in only for some time",
                ));
            }
            ("down", _) => return Err(refused("this KiwiSDR is switched off at the moment")),
            ("redirect", _) => {
                return Err(refused(
                    "this KiwiSDR is busy and names another one instead",
                ));
            }
            ("inactivity_timeout" | "ip_limit" | "time_limit", _) => {
                return Err(refused(
                    "the time that this KiwiSDR gives each listener is over",
                ));
            }
            // The exact one, such as 12001.135, changes with the temperature. The filter needs a round one.
            ("sample_rate", value) => {
                let exact = value.parse::<f64>().ok();
                let exact = exact.filter(|r| (4_000.0..100_000.0).contains(r));
                rate = exact.map(|r| (r / 50.0).round() as u32 * 50);
            }
            _ => {}
        }
    }
    Ok(rate)
}

struct KiwiStream {
    connection: Connection,
    wide: Vec<Complex32>,
    resampler: Resampler,
    lived: Instant,
}

/// Returns whether these are samples with I and Q.
fn decode(data: &[u8], samples: &mut Vec<Complex32>) -> bool {
    let Some((header, data)) = data.split_at_checked(HEADER + TIME) else {
        return false;
    };
    let bits = header[3];
    if !header.starts_with(b"SND") || bits & IS_SIGNAL == 0 || bits & IS_PACKED != 0 {
        return false;
    }
    let level = |a, b| {
        let number = match bits & IS_LITTLE {
            0 => i16::from_be_bytes([a, b]),
            _ => i16::from_le_bytes([a, b]),
        };
        f32::from(number) / 32_768.0
    };
    let pairs = data.as_chunks::<4>().0.iter();
    samples.extend(pairs.map(|p| Complex32::new(level(p[0], p[1]), level(p[2], p[3]))));
    true
}

impl SampleStream for KiwiStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            if self.lived.elapsed() > SIGN_OF_LIFE {
                self.lived = Instant::now();
                self.connection.send("SET keepalive")?;
            }
            let data = self.connection.next()?.into_data();
            self.wide.clear();
            match decode(&data, &mut self.wide) {
                true => self.resampler.process(&self.wide, samples),
                false => drop(news(&data)?),
            }
        }
        Ok(())
    }
}

struct KiwiControl {
    orders: Orders,
    offer: Offer,
}

impl Control for KiwiControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let hz = hz.clamp(RANGE.0 as u64, RANGE.1 as u64);
        self.orders.send(tune(hz, self.offer.given))
    }

    /// There is only one.
    fn set_sample_rate(&mut self, _rate: u32) -> io::Result<()> {
        Ok(())
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        self.orders.send(match gain {
            Gain::Auto => AUTO_GAIN.into(),
            Gain::Step(step) => {
                let db = step.min(GAIN_COUNT - 1) * STEP_DB;
                format!("SET agc=0 hang=0 thresh=-100 slope=6 decay=1000 manGain={db}")
            }
        })
    }

    fn close(&mut self) {
        self.orders.close();
    }
}

impl Drop for KiwiControl {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web_socket::tests::server;
    use tungstenite::Message;

    fn block(bits: u8, samples: &[u8]) -> Vec<u8> {
        let header = [b'S', b'N', b'D', bits, 1, 0, 0, 0, 3, 0];
        [&header[..], &[0; TIME], samples].concat()
    }

    #[test]
    fn receives() {
        let (address, thread) = server(|mut socket| {
            let mut told = Vec::new();
            let mut listen = |socket: &mut tungstenite::WebSocket<_>, count: usize| {
                for _ in 0..count {
                    let message = socket.read().unwrap().into_text().unwrap();
                    told.push(message.to_string());
                }
            };
            listen(&mut socket, 1);
            for text in ["MSG badp=0", "MSG audio_rate=12000"] {
                socket.send(Message::binary(text)).unwrap();
            }
            listen(&mut socket, 1);
            let rate = "MSG version_maj=1 sample_rate=12001.135";
            socket.send(Message::binary(rate)).unwrap();
            listen(&mut socket, 8);
            socket
                .send(Message::binary("MSG audio_adpcm_state=0,0"))
                .unwrap();
            for _ in 0..4 {
                let samples = [0x40, 0, 0xe0, 0].repeat(512);
                socket
                    .send(Message::binary(block(IS_SIGNAL, &samples)))
                    .unwrap();
            }
            listen(&mut socket, 2);
            assert_eq!(told[0], "SET auth t=kiwi p=");
            assert!(told.contains(&"SET compression=0".to_string()));
            assert_eq!(
                told[10],
                "SET mod=iq low_cut=-6000 high_cut=6000 freq=14100.500"
            );
            assert!(told[11].starts_with("SET agc=0 ") && told[11].ends_with(" manGain=60"));
            socket
                .send(Message::binary("MSG inactivity_timeout=30"))
                .unwrap();
        });
        let mut receiver = connect(&address).unwrap();
        let info = &receiver.info;
        assert!(info.is_shared);
        assert_eq!((info.rates[0].rate, info.rates[0].width), (480_000, 11_760));
        receiver.control.set_sample_rate(480_000).unwrap();
        receiver.control.set_frequency(14_100_500).unwrap();
        receiver.control.set_gain(Gain::Step(12)).unwrap();
        let mut samples = Vec::new();
        for _ in 0..4 {
            receiver.stream.read(&mut samples).unwrap();
        }
        // Forty times as many.
        assert_eq!(samples.len(), 512 * 40);
        assert!((samples[9000] - Complex32::new(0.5, -0.25)).norm() < 1e-3);
        let error = receiver.stream.read(&mut samples).unwrap_err();
        assert!(error.to_string().contains("is over"), "{error}");
        thread.join().unwrap();
    }

    #[test]
    fn says_why_nobody_gets_in() {
        for (answer, reason) in [
            ("MSG too_busy=4", "all places"),
            ("MSG badp=1", "password"),
            ("MSG down=1", "switched off"),
            ("MSG redirect=http://other", "another one"),
        ] {
            let (address, thread) = server(move |mut socket| {
                socket.read().unwrap();
                socket.send(Message::binary(answer)).unwrap();
                let _ = socket.read();
            });
            let error = connect(&address).err().unwrap();
            assert!(error.to_string().contains(reason), "{error}");
            thread.join().unwrap();
        }
    }

    #[test]
    fn reads_samples() {
        let half = Complex32::new(0.5, -0.5);
        let mut samples = Vec::new();
        assert!(decode(&block(0x08, &[64, 0, 192, 0]), &mut samples));
        assert!(decode(&block(0x88, &[0, 64, 0, 192]), &mut samples));
        assert_eq!(samples, [half, half]);
        for other in [&block(0, &[0; 4])[..], &block(0x18, &[0; 4]), b"SND", b""] {
            assert!(!decode(other, &mut samples));
        }
        assert_eq!(news(b"MSG sample_rate=20250.7").unwrap(), Some(20_250));
        assert_eq!(news(b"MSG sample_rate=x").unwrap(), None);
    }
}
