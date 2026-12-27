// SPDX-License-Identifier: MPL-2.0

//! What the FT8 screen shows with a radio that makes up its signals. The stations do not exist: no callsign begins with
//! a Q.

use perfect_sdr_engine::SpectrumFrame;
use perfect_sdr_engine::ft8::{Decode, Message, Protocol, START, TONES, tones};

/// Levels of a row.
const BINS: usize = 640;

/// Tone in Hz, strength, how late it is, and what is said in one slot after the other.
#[rustfmt::skip]
const STATIONS: [(f32, f32, f32, [&str; 4]); 12] = [
    (412.0, -7.0, 0.1, ["CQ Q3NAX JN58", "", "Q8TOR Q3NAX -04", ""]),
    (655.0, -12.0, 0.2, ["", "Q3NAX Q8TOR IO91", "", "Q3NAX Q8TOR R-09"]),
    (838.0, 3.0, 0.0, ["CQ DX Q5BLE PM95", "", "CQ DX Q5BLE PM95", ""]),
    (1_018.0, -16.0, 0.4, ["", "CQ Q0LUM KP20", "", "CQ Q0LUM KP20"]),
    (1_190.0, -1.0, 0.1, ["Q7VEK Q4SOL R-11", "", "Q7VEK Q4SOL RR73", ""]),
    (1_344.0, -10.0, 0.2, ["", "Q4SOL Q7VEK RRR", "", "CQ Q7VEK KN41"]),
    (1_527.0, -19.0, -0.3, ["CQ Q9ARO EM12", "", "", "CQ Q9ARO EM12"]),
    (1_701.0, 6.0, 0.0, ["", "CQ Q6TIN JO62", "", "Q2WAY Q6TIN +02"]),
    (1_884.0, -5.0, 0.1, ["Q2WAY Q5ORB FN31", "", "Q6TIN Q2WAY FN42", ""]),
    (2_062.0, -14.0, 0.3, ["", "Q9FIR Q3DUO 73", "", "CQ Q3DUO IM76"]),
    (2_290.0, -9.0, 0.2, ["CQ POTA Q8HIL DM79", "", "CQ POTA Q8HIL DM79", ""]),
    (2_511.0, -21.0, 0.1, ["", "CQ Q1RAY GF05", "", "CQ Q1RAY GF05"]),
];

fn text(station: usize, slot: u64) -> &'static str {
    STATIONS[station].3[(slot % 4) as usize]
}

/// What is read in the slot with this number.
pub fn decodes(slot: u64) -> Vec<Decode> {
    let all = STATIONS.iter().enumerate().filter_map(|(i, station)| {
        Some(Decode {
            message: Message::parse(text(i, slot)).filter(|_| !text(i, slot).is_empty())?,
            bits: 0,
            snr: station.1,
            late: station.2,
            hz: station.0,
        })
    });
    all.collect()
}

/// The tones of all stations in a slot, with their lowest frequency, level and beginning.
pub struct Slot {
    protocol: Protocol,
    number: u64,
    stations: Vec<(f32, f32, f64, Vec<u8>)>,
}

impl Slot {
    pub fn new(protocol: Protocol, number: u64) -> Self {
        let stations = decodes(number)
            .into_iter()
            .filter_map(|d| {
                let tones = tones(protocol, &d.message)?;
                Some((d.hz, d.snr, START + f64::from(d.late), tones))
            })
            .collect();
        Self {
            protocol,
            number,
            stations,
        }
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    /// The row so many seconds after the beginning of the slot.
    pub fn row(&self, frequency: f64, second: f64) -> SpectrumFrame {
        let mut seed = (self.number as u32) << 12 ^ (second * 100.0) as u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0
        };
        let bin = TONES.1 / BINS as f64;
        let mut levels: Vec<f32> = (0..BINS)
            .map(|_| -104.0 + 7.0 * (noise() + noise() - 1.0))
            .collect();
        let long = self.protocol.length() / self.stations.first().map_or(1.0, |s| s.3.len() as f64);
        for (hz, snr, start, tones) in &self.stations {
            let place = (second - start) / long;
            let Some(tone) = tones.get(place as usize).filter(|_| place >= 0.0) else {
                continue;
            };
            let middle = (f64::from(*hz) + f64::from(*tone) * self.protocol.spacing()) / bin;
            // The noise in 2500 Hz is that of 400 bins.
            let level = -104.0 + 26.0 + snr;
            let first = middle as usize - 3;
            for (i, bin) in levels.iter_mut().enumerate().skip(first).take(8) {
                let away = (i as f64 - middle) as f32;
                *bin = bin.max(level - 5.0 * away * away);
            }
        }
        SpectrumFrame {
            center: frequency + TONES.1 / 2.0,
            sample_rate: TONES.1 as u32,
            levels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stations_say_what_can_be_sent() {
        for slot in 0..4 {
            for (i, station) in STATIONS.iter().enumerate() {
                let text = text(i, slot);
                if text.is_empty() {
                    continue;
                }
                let found = decodes(slot).into_iter().find(|d| d.hz == station.0);
                let message = found.expect(text).message;
                assert_eq!(message.to_string(), text);
                assert!(matches!(message, Message::Contact { .. }), "{text}");
                assert!(tones(Protocol::Ft8, &message).is_some(), "{text}");
            }
        }
    }

    #[test]
    fn a_station_stands_where_it_sends() {
        for protocol in Protocol::ALL {
            let row = Slot::new(protocol, 0).row(14.074e6, 5.0);
            let level = |hz: f64| row.levels[(hz / 6.25) as usize];
            let strong = (838..838 + protocol.width() as usize).map(|hz| level(hz as f64));
            assert!(strong.fold(f32::MIN, f32::max) > -80.0);
            assert!(level(3_600.0) < -95.0);
        }
    }
}
