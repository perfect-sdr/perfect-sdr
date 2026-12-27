// SPDX-License-Identifier: MPL-2.0

//! Radios on the network that send nonsense. Nothing of it may end the app or hold it up.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::Duration;

use tungstenite::Message;

use crate::{Gain, connect};

/// Numbers that look random and are the same in every run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % end.max(1)
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| self.below(256) as u8).collect()
    }

    /// The same with a few mistakes: other bytes, numbers that are far too high or low, a part that is missing or comes
    /// twice, or an end that comes too early.
    fn damage(&mut self, good: &[u8]) -> Vec<u8> {
        let mut bytes = good.to_vec();
        for _ in 0..=self.below(3) {
            let at = self.below(bytes.len());
            let end = (at + 1 + self.below(8)).min(bytes.len());
            match self.below(6) {
                0 => bytes.truncate(at),
                1 => bytes[at..end].fill(0xff),
                2 => bytes[at..end].fill(0),
                3 => drop(bytes.drain(at..end)),
                4 => bytes.extend_from_within(at..end),
                _ => {
                    let new = self.bytes(end - at);
                    bytes[at..end].copy_from_slice(&new);
                }
            }
            if bytes.is_empty() {
                break;
            }
        }
        bytes
    }
}

/// Uses a radio at this address until it gives up, and returns how often there were samples.
fn use_it(address: &str) -> usize {
    let Ok(mut receiver) = connect(address) else {
        return 0;
    };
    // Like the app, which believes what the radio says about itself.
    let rate = receiver.info.rates.last().map_or(960_000, |r| r.rate);
    let _ = receiver.control.set_sample_rate(rate);
    let _ = receiver.control.set_gain(Gain::Step(3));
    let _ = receiver.control.set_frequency(100_000_000);
    let mut samples = Vec::new();
    let mut count = 0;
    while count < 20 && receiver.stream.read(&mut samples).is_ok() {
        count += 1;
        let _ = receiver.control.reach();
    }
    receiver.control.close();
    count
}

/// Uses many radios of this kind, each of which says something else.
fn all_of(kind: &str, serve: impl Fn(&mut Chance, std::net::TcpStream) + Send + 'static) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("{kind}{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut chance = Chance(0x5dee_ce66_d1ce_4e5b);
        for stream in listener.incoming().flatten() {
            serve(&mut chance, stream);
        }
    });
    let (done, wait) = channel();
    let user = std::thread::spawn(move || {
        for _ in 0..300 {
            let _ = done.send(use_it(&address));
        }
    });
    // Longer than any of them is waited for.
    let mut heard = 0;
    while let Ok(count) = wait.recv_timeout(Duration::from_secs(30)) {
        heard += count;
    }
    assert!(user.is_finished() || user.join().is_ok(), "{kind} hangs");
    // Otherwise it would only be tried whether they are turned away.
    assert!(
        heard > 0 || kind.starts_with("pluto"),
        "{kind} is never heard"
    );
}

/// Says it and ends the connection, but takes what comes meanwhile, so that everything arrives.
fn say(mut stream: std::net::TcpStream, bytes: &[u8]) {
    let _ = stream.write_all(bytes);
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut rest = [0; 4096];
    while stream.read(&mut rest).is_ok_and(|n| n > 0) {}
}

fn words(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

#[test]
fn rtl_tcp() {
    all_of("", |chance, stream| {
        let good = [&b"RTL0\0\0\0\x05\0\0\0\x1d"[..], &chance.bytes(100_000)].concat();
        let head = chance.damage(&good[..12]);
        say(stream, &[&head, &good[12..]].concat());
    });
}

#[test]
fn spyserver() {
    all_of("sdr://", |chance, mut stream| {
        let message = |kind: u32, body: &[u8]| {
            let head = words(&[2 << 24 | 1922, kind, 1, 0, body.len() as u32]);
            [&head, body].concat()
        };
        let device = [
            1,
            7,
            10_000_000,
            8_000_000,
            11,
            0,
            21,
            24_000_000,
            1_800_000_000,
            12,
            0,
            0,
        ];
        let state = [1, 5, 0, 0, 0, 24_000_000, 1_800_000_000];
        let mut all = Vec::new();
        for (kind, body) in [(0, words(&device)), (1, words(&state))] {
            // Damaged inside, where nobody notices it at once.
            let mut body = body;
            if chance.below(2) == 0 {
                let at = chance.below(body.len() / 4) * 4;
                let extremes = [0, 1, u32::MAX, 1 << 31, 3];
                let number = extremes[chance.below(extremes.len())];
                body[at..at + 4].copy_from_slice(&number.to_le_bytes());
            }
            all.extend(message(kind, &body));
        }
        for number in 1..=2 {
            all.extend(message(2, &words(&[number])));
        }
        if chance.below(6) == 0 {
            // What comes right after a change is left out.
            let _ = stream.write_all(&all);
            std::thread::sleep(Duration::from_millis(80));
            all.clear();
        }
        for _ in 0..6 {
            let kind = [100, 101, 102, 103, 1, 2, 77][chance.below(7)];
            let count = chance.below(3000);
            let body = chance.bytes(count);
            all.extend(message(kind | (chance.below(3) as u32) << 30, &body));
        }
        let all = match chance.below(3) {
            0 => chance.damage(&all),
            _ => all,
        };
        say(stream, &all);
    });
}

#[test]
fn pluto() {
    all_of("pluto://", |chance, stream| {
        let xml = "<context name=\"local\"><device id=\"iio:device0\" name=\"ad9361-phy\"></device></context>";
        let mut good = format!("{}\n{xml}\n", xml.len()).into_bytes();
        for answer in [
            "2\n1\0\n",
            "0\n",
            "4\nfdd\0\n",
            "-22\n",
            "999999\n",
            "-9223372036854775808\n",
        ] {
            if chance.below(3) > 0 {
                good.extend(answer.as_bytes());
            }
        }
        say(stream, &chance.damage(&good));
    });
}

#[test]
fn kiwi_and_tci() {
    for kind in ["kiwi://", "tci://"] {
        all_of(kind, move |chance, stream| {
            let raw = stream.try_clone().unwrap();
            let Ok(mut socket) = tungstenite::accept(stream) else {
                return;
            };
            let sound = [
                &b"SND\x08\x01\0\0\0\x03\0"[..],
                &[0; 10],
                &chance.bytes(400),
            ]
            .concat();
            let signal = [
                &words(&[0, 384_000, 3, 0, 0, 100, 0, 2])[..],
                &[0; 32],
                &chance.bytes(800),
            ];
            for _ in 0..10 {
                let message = match chance.below(8) {
                    0 => "MSG audio_rate=12000 sample_rate=12001.135".as_bytes(),
                    1 => b"MSG sample_rate=1e999 sample_rate=-1 badp=0 =",
                    2 => b"device:;vfo_limits:nan,inf;vfo_limits:9,1;ready;",
                    3 => b"device:Radio;vfo_limits:10000,160000000;ready;",
                    4 | 5 => &sound,
                    _ => &signal.concat(),
                };
                let message = match chance.below(3) {
                    0 => chance.damage(message),
                    _ => message.to_vec(),
                };
                let sent = match String::from_utf8(message) {
                    Ok(text) if kind == "tci://" => socket.send(Message::text(text)),
                    Ok(text) => socket.send(Message::binary(text.into_bytes())),
                    Err(bytes) => socket.send(Message::binary(bytes.into_bytes())),
                };
                if sent.is_err() {
                    return;
                }
            }
            // And something that is no message at all.
            let end = chance.bytes(50);
            say(raw, &end);
        });
    }
}
