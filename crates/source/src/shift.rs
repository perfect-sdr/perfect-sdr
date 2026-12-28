// SPDX-License-Identifier: MPL-2.0

//! A radio behind a converter, which moves the signals of the antenna to frequencies that the radio reaches.
//!
//! The address is `shift:`, how much higher the radio is tuned in kHz, `:` and the address of the radio. A converter that adds 125 MHz to
//! shortwave in front of a stick is `shift:125000:usb:00000001`. Everything else sees the frequencies on the air.

use std::io;

use crate::{Control, Gain, Reach, Receiver, connect as connect_radio};

const START: &str = "shift:";

pub fn is_address(address: &str) -> bool {
    parts(address).is_some()
}

/// `hz` is how much higher the radio is tuned than the signal is on the air.
pub fn address(hz: f64, radio: &str) -> String {
    format!("{START}{}:{radio}", hz / 1e3)
}

/// How much higher the radio is tuned in Hz, and its own address.
pub fn parts(address: &str) -> Option<(f64, &str)> {
    let (khz, radio) = address.trim().strip_prefix(START)?.split_once(':')?;
    let khz = khz.trim().parse::<f64>().ok().filter(|k| k.is_finite())?;
    let is_radio = !radio.is_empty() && !radio.starts_with(START);
    is_radio.then_some((khz * 1e3, radio))
}

pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    let wrong = "an address with a converter looks like shift:125000:usb:00000001";
    let (shift, radio) =
        parts(address).ok_or(io::Error::new(io::ErrorKind::InvalidInput, wrong))?;
    let mut receiver = connect_radio(radio)?;
    let info = &mut receiver.info;
    info.range = moved(info.range, shift);
    if let Some((center, _)) = &mut info.fixed {
        *center -= shift;
    }
    // Which way in is used depends on the frequency of the radio, and its driver knows that one.
    info.bypass = false;
    receiver.control = Box::new(Shifted {
        shift,
        radio: receiver.control,
    });
    Ok(receiver)
}

fn moved((low, high): (f64, f64), shift: f64) -> (f64, f64) {
    ((low - shift).max(0.0), high - shift)
}

struct Shifted {
    shift: f64,
    radio: Box<dyn Control>,
}

impl Control for Shifted {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let hz = (hz as f64 + self.shift).round().max(0.0);
        self.radio.set_frequency(hz as u64)
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        self.radio.set_sample_rate(rate)
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        self.radio.set_gain(gain)
    }

    fn close(&mut self) {
        self.radio.close();
    }

    fn reach(&self) -> Option<Reach> {
        let reach = self.radio.reach()?;
        Some(Reach {
            centers: moved(reach.centers, self.shift),
            range: moved(reach.range, self.shift),
            ..reach
        })
    }

    // It does not send: what the converter does the other way round is not known.
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    struct Radio(Arc<Mutex<u64>>);

    impl Control for Radio {
        fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
            *self.0.lock().unwrap() = hz;
            Ok(())
        }
        fn set_sample_rate(&mut self, _: u32) -> io::Result<()> {
            Ok(())
        }
        fn set_gain(&mut self, _: Gain) -> io::Result<()> {
            Ok(())
        }
        fn close(&mut self) {}
        fn reach(&self) -> Option<Reach> {
            Some(Reach {
                centers: (24e6, 1766e6),
                range: (24e6, 1766e6),
                gain_is_fixed: false,
                width: None,
            })
        }
    }

    #[test]
    fn reads_and_writes_addresses() {
        let own = address(125e6, "usb:00000001");
        assert_eq!(own, "shift:125000:usb:00000001");
        assert_eq!(parts(&own), Some((125e6, "usb:00000001")));
        assert_eq!(
            parts("shift:-9750000.5:a:1234"),
            Some((-9_750_000_500.0, "a:1234"))
        );
        for wrong in [
            "usb",
            "shift:",
            "shift:1",
            "shift:x:usb",
            "shift:1:",
            "shift:1:shift:2:usb",
        ] {
            assert_eq!(parts(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_radio_is_tuned_elsewhere() {
        let tuned = Arc::new(Mutex::new(0));
        let radio = Box::new(Radio(tuned.clone()));
        let mut up = Shifted {
            shift: 125e6,
            radio,
        };
        up.set_frequency(7_100_000).unwrap();
        assert_eq!(*tuned.lock().unwrap(), 132_100_000);
        assert_eq!(up.reach().unwrap().centers, (0.0, 1641e6));
        let radio = Box::new(Radio(tuned.clone()));
        let mut dish = Shifted {
            shift: -9_750e6,
            radio,
        };
        dish.set_frequency(10_489_675_000).unwrap();
        assert_eq!(*tuned.lock().unwrap(), 739_675_000);
    }
}
