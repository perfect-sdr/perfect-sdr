// SPDX-License-Identifier: MPL-2.0

//! A made-up (tr)uSDX behind a serial port on the network: commands and sound on one line, as fast as the real one.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Samples per second it sends and takes.
pub const RECEIVES: f64 = 7_812.5;
#[allow(dead_code, reason = "not every test measures it")]
pub const SENDS: f64 = 11_520.0;

/// What has happened to it.
#[derive(Default)]
pub struct Radio {
    /// Every command, without the semicolon.
    pub told: Vec<String>,
    /// The samples of the last transmission, and when it began and ended.
    pub sent: Vec<u8>,
    pub keyed: Option<Instant>,
    pub released: Option<Instant>,
    /// It knows nothing of sound, like one with old firmware.
    pub is_old: bool,
    /// What it hears, one byte for each sample, again and again.
    pub hears: Vec<u8>,
}

pub type Shared = Arc<Mutex<Radio>>;

/// A quiet tone.
#[allow(dead_code, reason = "not every test needs it")]
pub fn tone(hz: f64) -> Vec<u8> {
    let turn = |i: usize| (std::f64::consts::TAU * hz * i as f64 / RECEIVES).sin();
    let all = (0..15_625).map(|i| (128.0 + 40.0 * turn(i)) as u8);
    all.collect()
}

/// `host:port` of it. Another program has left it sending its sound.
pub fn serve(hears: Vec<u8>, is_old: bool) -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let radio = Shared::default();
    (radio.lock().unwrap().hears, radio.lock().unwrap().is_old) = (hears, is_old);
    let shared = radio.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            talk(stream.unwrap(), &shared);
        }
    });
    (address, radio)
}

fn talk(mut stream: TcpStream, radio: &Shared) {
    stream.set_nonblocking(true).unwrap();
    let is_old = radio.lock().unwrap().is_old;
    let (mut sounds, mut keyed, mut frequency, mut mode) = (!is_old, false, 7_074_000u64, '2');
    let (mut command, mut buffer) = (Vec::new(), [0; 4096]);
    let mut takes = false;
    let (mut since, mut given, mut is_open) = (Instant::now(), 0, false);
    loop {
        std::thread::sleep(Duration::from_millis(2));
        let mut out = Vec::new();
        let count = match stream.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => count,
            Err(e) if e.kind() == ErrorKind::WouldBlock => 0,
            Err(_) => return,
        };
        for byte in &buffer[..count] {
            // After its key everything is sound until a semicolon.
            if takes && *byte != b';' {
                radio.lock().unwrap().sent.push(*byte);
                continue;
            }
            if *byte != b';' {
                command.push(*byte);
                continue;
            }
            takes = false;
            let text = String::from_utf8(std::mem::take(&mut command)).unwrap();
            let mut radio = radio.lock().unwrap();
            let answer = match text.as_str() {
                "" => String::new(),
                "ID" => "ID020;".into(),
                "FA" => format!("FA{frequency:011};"),
                "MD" => format!("MD{mode};"),
                "IF" => {
                    // Only the frequency and the mode are true, whether it transmits is not told.
                    format!("IF{frequency:011}     +00000000000{mode}000000 ;")
                }
                "TX0" => {
                    (keyed, takes) = (true, sounds);
                    radio.sent.clear();
                    (radio.keyed, radio.released) = (Some(Instant::now()), None);
                    String::new()
                }
                "RX" => {
                    if keyed {
                        radio.released = Some(Instant::now());
                        (since, given) = (Instant::now(), 0);
                    }
                    keyed = false;
                    String::new()
                }
                "UA0" | "UA1" | "UA2" if !is_old => {
                    sounds = text != "UA0";
                    takes = keyed && sounds;
                    (since, given) = (Instant::now(), 0);
                    String::new()
                }
                text if text.starts_with("FA") => {
                    frequency = text[2..].parse().unwrap();
                    String::new()
                }
                text if text.starts_with("MD") => {
                    mode = text.chars().nth(2).unwrap();
                    String::new()
                }
                _ => "?;".into(),
            };
            radio.told.push(text);
            if is_open && (!answer.is_empty() || !sounds || keyed) {
                out.push(b';');
                is_open = false;
            }
            out.extend(answer.bytes());
        }
        if sounds && !keyed {
            if !is_open {
                out.extend(b";US");
                is_open = true;
            }
            let due = (since.elapsed().as_secs_f64() * RECEIVES) as usize;
            let radio = radio.lock().unwrap();
            let new = (given..due).map(|i| radio.hears[i % radio.hears.len()]);
            out.extend(new.map(|b| if b == b';' { b + 1 } else { b }));
            given = due;
        }
        if !out.is_empty() && stream.write_all(&out).is_err() {
            return;
        }
    }
}
