// SPDX-License-Identifier: MPL-2.0

//! The app with the other kinds of radios on the network. Small servers here play a KiwiSDR, a Hermes Lite 2 and a
//! program with TCI, and make up a carrier.

use std::f64::consts::TAU;
use std::net::{TcpListener, UdpSocket};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_wait::{Patient, arrives};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

use super::{Device, Running};

/// Here is a carrier.
const STATION: f64 = 7.1e6;

/// The carrier as seen from the middle of the band, with a little noise.
struct Air {
    rate: f64,
    center: f64,
    turn: f64,
    seed: u32,
    time: Instant,
}

impl Air {
    fn new(rate: f64) -> Self {
        Self {
            rate,
            center: 0.0,
            turn: 0.0,
            seed: 1,
            time: Instant::now(),
        }
    }

    fn sample(&mut self) -> [f64; 2] {
        let away = STATION - self.center;
        self.turn = (self.turn + away / self.rate).fract();
        let (sin, cos) = (self.turn * TAU).sin_cos();
        let heard = if away.abs() < self.rate / 2.0 {
            0.2
        } else {
            0.0
        };
        [cos, sin].map(|part| {
            self.seed = (self.seed.wrapping_mul(1_664_525)).wrapping_add(1_013_904_223);
            part * heard + ((self.seed >> 16) as f64 / 65_536.0 - 0.5) * 0.002
        })
    }

    /// Whether so many samples are due.
    fn is_due(&mut self, count: usize) -> bool {
        let long = Duration::from_secs_f64(count as f64 / self.rate);
        let due = self.time.elapsed() >= long;
        if due {
            self.time += long;
        }
        due
    }
}

/// Serves one client. `told` gets each command, and `block` makes data to send.
fn web_radio(
    welcome: &'static [&'static str],
    count: usize,
    rate: f64,
    told: fn(&str, &mut Air),
    block: fn(&mut Air) -> Vec<u8>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let wait = Duration::from_secs(10);
            let stream = Patient { stream, wait };
            let Ok(mut socket): Result<WebSocket<Patient>, _> = tungstenite::accept(stream) else {
                continue;
            };
            for text in welcome {
                let message = match text.starts_with("MSG") {
                    true => Message::binary(*text),
                    false => Message::text(*text),
                };
                socket.send(message).unwrap();
            }
            socket.get_mut().wait = Duration::from_millis(1);
            let mut air = Air::new(rate);
            loop {
                match socket.read() {
                    Ok(Message::Text(text)) => told(&text, &mut air),
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => break,
                }
                while air.center > 0.0 && air.is_due(count) {
                    if socket.send(Message::binary(block(&mut air))).is_err() {
                        break;
                    }
                }
            }
        }
    });
    address
}

pub(super) fn kiwi() -> String {
    let address = web_radio(
        &["MSG badp=0", "MSG audio_rate=12000 sample_rate=12001.1"],
        512,
        12e3,
        |text, air| {
            if let Some((_, khz)) = text.split_once("freq=") {
                air.center = khz.parse::<f64>().unwrap() * 1e3;
            }
        },
        |air| {
            let mut block = vec![b'S', b'N', b'D', 8];
            block.resize(20, 0);
            for _ in 0..512 {
                let level = |x: f64| ((x * 32_768.0) as i16).to_be_bytes();
                block.extend(air.sample().map(level).concat());
            }
            block
        },
    );
    format!("kiwi://{address}")
}

fn tci() -> String {
    let address = web_radio(
        &[
            "device:SunSDR2 DX;",
            "vfo_limits:10000,160000000;",
            "ready;",
        ],
        2048,
        384e3,
        |text, air| {
            assert!(!text.contains("trx") && !text.contains("tune"), "{text}");
            if let Some(hz) = text.strip_prefix("dds:0,") {
                air.center = hz.trim_end_matches(';').parse().unwrap();
            }
        },
        |air| {
            let header = [0u32, 384_000, 3, 0, 0, 4096, 0, 2];
            let mut block: Vec<u8> = header.iter().flat_map(|n| n.to_le_bytes()).collect();
            block.resize(64, 0);
            for _ in 0..2048 {
                block.extend(air.sample().map(|x| (x as f32).to_le_bytes()).concat());
            }
            block
        },
    );
    format!("tci://{address}")
}

fn hermes() -> String {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut air, mut listener, mut number) = (Air::new(384e3), None, 0u32);
        let mut packet = [0; 2000];
        // The end of the test ends this too.
        loop {
            let come = arrives(&socket, Duration::from_millis(1));
            if let Ok((length, from)) = come.and_then(|()| socket.recv_from(&mut packet)) {
                match (packet[2], length) {
                    (2, _) => {
                        let mut answer = [0; 60];
                        answer[..3].copy_from_slice(&[0xef, 0xfe, 2]);
                        answer[10] = 6;
                        let _ = socket.send_to(&answer, from);
                    }
                    (4, _) => {
                        listener = (packet[3] == 1).then_some(from);
                        air.time = Instant::now();
                    }
                    _ => {
                        for frame in packet[8..1032].chunks(512) {
                            assert_eq!(frame[3] & 1, 0, "must never transmit");
                            if frame[3] >> 1 == 2 {
                                let hz = u32::from_be_bytes(frame[4..8].try_into().unwrap());
                                air.center = hz.into();
                            }
                        }
                    }
                }
            }
            let Some(listener) = listener else { continue };
            while air.is_due(126) {
                let mut packet = vec![0xef, 0xfe, 1, 6];
                packet.extend(number.to_be_bytes());
                number = number.wrapping_add(1);
                for _ in 0..2 {
                    packet.extend([0x7f, 0x7f, 0x7f, 0, 0, 0, 0, 0]);
                    for _ in 0..63 {
                        for part in air.sample() {
                            packet.extend(&((part * 8_388_608.0) as i32).to_be_bytes()[1..]);
                        }
                        packet.extend([0; 2]);
                    }
                }
                let _ = socket.send_to(&packet, listener);
            }
        }
    });
    format!("hl2://{address}")
}

/// Connects and waits until the carrier is heard.
fn hears(app: &mut Running, address: &str) -> Value {
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.until("the radio does not connect", |s| {
        let mut radios = s["radios"].as_array().unwrap().iter();
        radios.any(|r| r.to_string().contains(address))
    });
    app.call("receiver", json!({"frequency_hz": STATION, "mode": "CW"}));
    app.until("the carrier is not heard", |s| {
        let mut all = s["receivers"].as_array().unwrap().iter();
        all.any(|r| {
            r["selected"] == true
                && r["frequency_hz"] == STATION
                && r["above_noise_db"].as_f64().is_some_and(|db| db > 15.0)
        })
    })
}

#[gpui::test]
fn hears_a_kiwisdr(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let address = kiwi();
    app.call("radio", json!({"action": "connect", "radio": address}));
    // It is for shortwave only, so the receiver goes there.
    app.until("the receiver stays outside", |s| {
        let mut all = s["receivers"].as_array().unwrap().iter();
        all.any(|r| r["selected"] == true && r["frequency_hz"] == 7.1e6)
    });
    hears(&mut app, &address);
    let elsewhere = app.try_call("receiver", json!({"frequency_hz": 145.5e6}));
    assert!(elsewhere.is_err(), "{elsewhere:?}");
}

#[gpui::test]
fn hears_a_hermes_lite(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let state = hears(&mut app, &hermes());
    assert!(state.to_string().contains("Hermes Lite 2"), "{state:#}");
}

#[gpui::test]
fn hears_a_radio_through_tci(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let state = hears(&mut app, &tci());
    assert!(state.to_string().contains("SunSDR2 DX"), "{state:#}");
}

/// Phones and tablets have only the network.
#[gpui::test]
fn a_phone_takes_every_kind_of_address(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Iphone);
    let address = kiwi();
    app.look(|s| {
        s.edit(crate::phone::NEW);
        s.texts.insert(crate::phone::NEW, address.clone());
        s.connect_typed();
    });
    app.until("the KiwiSDR is not there", |s| {
        let mut radios = s["radios"].as_array().unwrap().iter();
        radios.any(|r| r.to_string().contains(&address))
    });
}
