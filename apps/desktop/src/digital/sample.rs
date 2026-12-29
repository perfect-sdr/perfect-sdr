// SPDX-License-Identifier: MPL-2.0

//! Made-up stations, for a look at the Digital screen without a radio. All callsigns begin with Q, which nobody has.

use std::collections::BTreeMap;

use std::time::{Duration, SystemTime};

use perfect_sdr_dsp::packet::Packet;
use perfect_sdr_engine::{DigitalReading, DigitalStation, HeardPacket, SpectrumFrame};

use super::tabs::{REACH, WHOLE};
use super::*;

/// Hz above the frequency at which PSK31 is usual, the mode, dB above the noise, letters in a second, and the text.
type Sent = (f64, &'static str, f32, f64, &'static str);

const STATIONS: [Sent; 9] = [
    (-3_200.0, CW, 24.0, 2.0, "CQ CQ DE Q6CW Q6CW K "),
    (
        -1_900.0,
        CW,
        16.0,
        2.4,
        "Q1ABC DE Q8MOR = UR RST 579 579 = NAME TOM = KN ",
    ),
    (
        420.0,
        "PSK31",
        14.0,
        4.5,
        "Q2XYZ de Q3AAA = name is Ada Ada, QTH Bern Bern, loc JN46 = ur rst 599 599 = btu Q2XYZ de Q3AAA kn\n",
    ),
    (
        960.0,
        "PSK31",
        21.0,
        4.0,
        "cq cq cq de Q9NEW Q9NEW Q9NEW pse k\n",
    ),
    (
        1_500.0,
        "PSK31",
        27.0,
        4.5,
        "CQ CQ CQ de Q1ABC Q1ABC Q1ABC\nCQ CQ CQ de Q1ABC Q1ABC Q1ABC pse k\n",
    ),
    (1_985.0, "PSK31", 18.0, 4.2, "CQ TEST Q5TST Q5TST TEST\n"),
    (
        2_520.0,
        "PSK31",
        11.0,
        4.7,
        "Q7DX de Q4GHI tnx fer info, 50 W into a dipole, more at https://example.com/q4ghi = 73 Q7DX de Q4GHI sk\n",
    ),
    (
        12_210.0,
        "RTTY 45",
        25.0,
        6.0,
        "CQ CQ CQ DE Q1RTY Q1RTY Q1RTY K\r\n",
    ),
    (
        13_400.0,
        "RTTY 45",
        19.0,
        6.0,
        "Q3TTY DE Q5RTT UR 599 599 001 001 KN\r\n",
    ),
];
/// Who sends a packet, the seconds between two of them, and what is in it. `OWN` stands for the own callsign.
const PACKETS: [(&str, f64, &str); 5] = [
    (
        "Q1CAR-9",
        75.0,
        "!5230.60N/01322.10E>088/036Testing in the car",
    ),
    (
        "Q2WX",
        240.0,
        "!5227.40N/01318.20E_225/004g009t041h71b10132",
    ),
    ("Q5DIG", 420.0, "!5231.20N/01327.90E#Digipeater, 45 m high"),
    (
        "Q4PORT-7",
        150.0,
        "!5226.10N/01314.00E[Portable at the lake",
    ),
    (
        "Q4PORT-7",
        600.0,
        ":OWN      :Hello, are you on 2 m tonight?",
    ),
];
/// Packets go back so many seconds.
const PAST: f64 = 1_200.0;
/// Seconds between two overs.
const PAUSE: f64 = 9.0;
/// Overs that a text goes back.
const OVERS: u64 = 5;

/// The place from which the stations are counted, for a dial.
fn base(hz: f64) -> f64 {
    let all = places::usual("PSK", None);
    let near = |a: &&(&str, f64), b: &&(&str, f64)| (a.1 - hz).abs().total_cmp(&(b.1 - hz).abs());
    all.iter().min_by(near).map_or(14.07e6, |p| p.1)
}

/// Everything that a station has sent, and whether it is sending.
fn sent(number: usize, time: f64) -> (String, bool) {
    let (.., speed, text) = STATIONS[number];
    let over = text.len() as f64 / speed;
    // They do not all begin at once.
    let time = time + number as f64 * 5.3;
    let turn = (time / (over + PAUSE)) as u64;
    let now = time % (over + PAUSE);
    let count = ((now * speed) as usize).min(text.len());
    // The start of the text goes in larger pieces, as with a real decoder.
    let first = turn.saturating_sub(OVERS) / OVERS * OVERS;
    let mut all = text.repeat((turn - first).min(2 * OVERS) as usize);
    all.push_str(&text[..count]);
    (all.replace('\r', ""), now < over)
}

/// The packets of the last minutes.
fn packets(own: &str, hz: f64, time: f64) -> Vec<HeardPacket> {
    let mut all = Vec::new();
    for (i, (from, every, content)) in PACKETS.iter().enumerate() {
        let begin = i as f64 * 31.0;
        let last = ((time - begin) / every) as u64;
        for turn in last.saturating_sub((PAST / every) as u64)..=last {
            let content = content.replace("OWN      ", &format!("{own:<9}"));
            let (Ok(from), Ok(to)) = (from.parse(), "APZPSD".parse()) else {
                continue;
            };
            let packet = Packet::broadcast(from, to, Vec::new(), &content);
            let at = begin + turn as f64 * every;
            all.push(HeardPacket {
                number: 0,
                time: SystemTime::UNIX_EPOCH + Duration::from_secs_f64(at),
                frequency: hz,
                report: packet.report(),
                packet,
            });
        }
    }
    all.sort_by_key(|p| p.time);
    // The numbers go on, whoever asks.
    for (packet, number) in all.iter_mut().zip(time as u64..) {
        packet.number = number;
    }
    all
}

/// The width that a signal has in the waterfall.
fn width(mode: &str) -> f64 {
    match mode {
        CW => 20.0,
        _ => DigitalMode::from_label(mode).map_or(31.0, |m| m.width()),
    }
}

fn random(n: u64) -> f32 {
    let n = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let n = (n ^ n >> 31).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (n >> 40) as f32 / (1 << 24) as f32
}

/// One row of the waterfall for the 48 kHz around the dial.
pub fn row(dial: f64, number: u64) -> SpectrumFrame {
    const BINS: usize = 8_192;
    const RATE: u32 = 48_000;
    let bin = f64::from(RATE) / BINS as f64;
    let seed = number.wrapping_mul(BINS as u64);
    let mut levels: Vec<f32> = (0..BINS as u64)
        .map(|i| -112.0 + 5.0 * (random(seed + i) + random(seed + i + 77) - 1.0))
        .collect();
    let time = number as f64 * perfect_sdr_engine::CLOSE_ROW.as_secs_f64();
    let base = base(dial);
    for (i, (beside, mode, strength, ..)) in STATIONS.iter().enumerate() {
        let is_keyed = *mode != CW || random(number / 2 + i as u64) > 0.4;
        if !sent(i, time).1 || !is_keyed {
            continue;
        }
        let (middle, half) = (base + beside - dial, width(mode) / 2.0);
        // RTTY has two tones, the others are filled.
        let tones: &[f64] = if mode.starts_with("RTTY") {
            &[-85.0, 85.0]
        } else {
            &[0.0]
        };
        for tone in tones {
            let half = if tones.len() > 1 { 25.0 } else { half };
            let place = (middle + tone) / bin + BINS as f64 / 2.0;
            let reach = half / bin + 2.0;
            for at in (place - reach) as i64..=(place + reach) as i64 {
                let Some(level) = usize::try_from(at).ok().and_then(|i| levels.get_mut(i)) else {
                    continue;
                };
                let far = ((at as f64 - place).abs() * bin / half - 0.8).max(0.0) as f32;
                let now = -112.0 + strength - 18.0 * far + 4.0 * random(seed + at as u64 + 5);
                *level = level.max(now);
            }
        }
    }
    SpectrumFrame {
        center: dial,
        sample_rate: RATE,
        levels,
    }
}

impl Station {
    /// What would be read from the made-up stations.
    pub fn sample_readings(&self) -> BTreeMap<u64, DigitalReading> {
        let mut all = BTreeMap::new();
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let Some(rx) = rx.filter(|r| self.radio(r.device).is_some_and(Radio::is_sample)) else {
            return all;
        };
        let (base, time) = (base(rx.frequency), now());
        if matches!(self.digital_work(), DigitalWork::Packets(_)) {
            let reading = DigitalReading {
                packets: packets(&self.text("Callsign").to_uppercase(), rx.frequency, time).into(),
                ..Default::default()
            };
            all.insert(self.digital.tabs.chosen().id, reading);
            return all;
        }
        if (base - rx.frequency).abs() > REACH {
            return all;
        }
        let signals = |mode: &str| -> Vec<f64> {
            let of_mode = STATIONS.iter().enumerate().filter(|(_, s)| s.1 == mode);
            let sends = of_mode.filter(|(i, _)| sent(*i, time).1);
            sends.map(|(_, s)| base + s.0).collect()
        };
        let tabs = &self.digital.tabs;
        for (number, tab) in tabs.all.iter().enumerate() {
            let (mode, _) = self.mode_of_tab(number);
            for (place, channel) in tab.channels.iter().enumerate() {
                let (Some(channel), Some(hz)) = (channel, self.signal_place(number, place)) else {
                    continue;
                };
                let mut reading = DigitalReading {
                    signals: signals(mode),
                    ..Default::default()
                };
                let is_near = |s: &Sent| (base + s.0 - hz).abs() < 25.0 + width(mode) / 2.0;
                let found = STATIONS.iter().position(|s| s.1 == mode && is_near(s));
                if let Some(found) = found {
                    let (text, sends) = sent(found, time);
                    let strength = STATIONS[found].2;
                    reading.text.text = text;
                    reading.text.is_locked = sends;
                    reading.text.quality = if sends { 0.93 } else { 0.1 };
                    reading.text.found = sends.then_some(base + STATIONS[found].0);
                    reading.text.snr = sends.then_some(strength - 9.0);
                    reading.text.imd = (sends && mode == "PSK31").then_some(-27.0);
                    reading.text.speed = (sends && mode == CW).then_some(22.0);
                }
                all.insert(channel.id, reading);
            }
        }
        let mode = self.option(MODE);
        let stations = STATIONS.iter().enumerate().filter(|(_, s)| s.1 == mode);
        let stations = stations.map(|(i, s)| DigitalStation {
            number: i as u64 + 1,
            hz: base + s.0,
            text: sent(i, time).0,
            quality: 0.9,
            snr: Some(s.2 - 9.0),
            imd: None,
            speed: None,
        });
        if self.reads_band() {
            let band = DigitalReading {
                stations: stations.collect(),
                signals: signals(mode),
                ..Default::default()
            };
            all.insert(WHOLE, band);
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_go_on_with_their_text() {
        let (before, _) = sent(4, 1_000.0);
        let (after, _) = sent(4, 1_001.0);
        assert!(after.starts_with(&before), "{before} {after}");
        assert!(sent(4, 1e6).0.contains("de Q1ABC"));
        assert!(sent(4, 1.8e9).0.len() < 2_000);
    }

    #[test]
    fn packets_are_understood_and_stay() {
        let all = packets("Q0OWN", 144.8e6, 1.8e9);
        assert!(all.len() > 10 && all.iter().all(|p| p.report.is_some()));
        let later = packets("Q0OWN", 144.8e6, 1.8e9 + 1.0);
        assert_eq!(all.last().unwrap().time, later.last().unwrap().time);
    }

    #[test]
    fn signals_stand_where_they_are_sent() {
        let number =
            (0..400).find(|n| sent(4, *n as f64 * perfect_sdr_engine::CLOSE_ROW.as_secs_f64()).1);
        let row = row(14.07e6, number.unwrap());
        let level = |hz: f64| row.levels[(hz / 5.859_375) as usize + 4_096];
        assert!(level(1_500.0) > -90.0);
        assert!(level(1_250.0) < -100.0);
        assert!(level(5_000.0) < -100.0);
    }
}
