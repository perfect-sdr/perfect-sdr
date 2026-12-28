// SPDX-License-Identifier: MPL-2.0

//! The app reads text and packets. An `rtl_tcp` server sends the same signal again and again.

use std::f64::consts::TAU;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_dsp::{Complex32, digital, packet};
use perfect_sdr_wait::arrives;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::digital::{BAND, MODE, SWITCH};

/// Samples per second of the made-up signals.
const AUDIO_RATE: u32 = 48_000;
const PSK: f64 = 145.2015e6;
const APRS: f64 = 144.8e6;

/// The signals with their frequencies, each followed by a pause.
pub fn radio(mut signals: Vec<(f64, Vec<Complex32>)>) -> String {
    for (_, signal) in &mut signals {
        signal.resize(signal.len() + AUDIO_RATE as usize / 2, Complex32::default());
    }
    radio_with(signals, AUDIO_RATE)
}

/// The same without pauses, for signals with so many samples per second.
pub fn radio_with(signals: Vec<(f64, Vec<Complex32>)>, own: u32) -> String {
    let own = f64::from(own);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            if socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").is_err() {
                continue;
            }
            let (mut rate, mut center, mut time) = (2.4e6, 100e6, Instant::now());
            let (mut sent, mut seed) = (0usize, 1u32);
            loop {
                let mut order = [0; 5];
                let come = arrives(&socket, Duration::from_millis(1));
                if come.and_then(|()| socket.read_exact(&mut order)).is_ok() {
                    let value = f64::from(u32::from_be_bytes(order[1..].try_into().unwrap()));
                    match order[0] {
                        1 => center = value,
                        2 => rate = value,
                        _ => {}
                    }
                }
                let count = (time.elapsed().as_secs_f64() * rate) as usize;
                if count < 2000 {
                    continue;
                }
                time += Duration::from_secs_f64(count as f64 / rate);
                let mut block = Vec::with_capacity(count * 2);
                for i in sent..sent + count {
                    let mut sum = Complex32::default();
                    for (hz, signal) in &signals {
                        let beside = hz - center;
                        if beside.abs() > rate / 2.0 {
                            continue;
                        }
                        let place = i as f64 * own / rate;
                        let (before, part) = (place as usize, place.fract() as f32);
                        let at = |k: usize| signal[k % signal.len()];
                        let x = at(before) * (1.0 - part) + at(before + 1) * part;
                        let turn = (beside * i as f64 / rate).fract() * TAU;
                        sum += x * Complex32::from_polar(30.0, turn as f32);
                    }
                    for part in [sum.re, sum.im] {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 24) as f32 / 32.0 - 4.0;
                        block.push((127.5 + part + noise) as u8);
                    }
                }
                sent += count;
                if socket.write_all(&block).is_err() {
                    break;
                }
            }
        }
    });
    address
}

pub fn connected(cx: &mut TestAppContext, device: Device) -> Running {
    let mode = digital::Mode::from_label("PSK125").unwrap();
    let of = |text: &str| text.parse().unwrap();
    let text = "!4930.00N/01000.00E>090/036 on the way";
    let car = packet::Packet::broadcast(of("Q1ABC-9"), of("APRS"), vec![], text);
    let address = radio(vec![
        (PSK, digital::signal(mode, "CQ CQ de Q1ABC Q1ABC k")),
        (
            PSK + 3e3,
            digital::signal(mode, "Q2XYZ de Q3AAA name is Ada"),
        ),
        (APRS, packet::signal(packet::Way::Afsk1200, &car)),
    ]);
    let mut app = Running::start(cx, device);
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.call("radio", json!({"center_hz": 145e6}));
    app
}

/// Asks until the answer is as wanted.
pub fn read(app: &mut Running, wanted: impl Fn(&Value) -> bool) -> Value {
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        std::thread::sleep(Duration::from_millis(100));
        app.wait(0.1);
        let read = app.call("digital", json!({}));
        if wanted(&read) {
            return read;
        }
        assert!(Instant::now() < limit, "{read}");
    }
}

#[gpui::test]
fn reads_text_of_one_signal_and_of_the_band(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = connected(cx, device);
        let dial = PSK - 1_500.0;
        app.call("receiver", json!({"frequency_hz": dial, "mode": "USB"}));
        app.call("digital", json!({"on": true, "mode": "PSK125"}));
        let first = read(&mut app, |r| {
            r["text"].as_str().unwrap().contains("CQ de Q1ABC Q1ABC k")
        });
        assert!((first["found_hz"].as_f64().unwrap() - PSK).abs() < 5.0);
        assert_eq!(first["signal_hz"], PSK);
        app.call("digital", json!({"clear": true}));

        // The other one is not in what is heard, so the dial goes there.
        app.call("digital", json!({"signal_hz": PSK + 3e3}));
        let second = read(&mut app, |r| r["text"].as_str().unwrap().contains("Ada"));
        assert_eq!(second["dial_hz"], dial + 3e3);
        // A click on a signal that is heard leaves the dial where it is.
        app.call("digital", json!({"signal_hz": PSK + 3e3 + 200.0}));
        let third = app.call("digital", json!({}));
        assert_eq!(third["dial_hz"], dial + 3e3);
        assert_eq!(third["signal_hz"], PSK + 3e3 + 200.0);

        app.call("digital", json!({"whole_band": true}));
        let band = read(&mut app, |r| {
            let all = r["signals"].as_array().unwrap();
            let has = |words: &str| {
                let mut all = all.iter();
                all.any(|s| s["text"].as_str().unwrap().contains(words))
            };
            has("Q1ABC k") && has("Ada")
        });
        assert_eq!(band["signals"].as_array().unwrap().len(), 2, "{band}");
        // Reading one of them again ends the list.
        let one = app.call("digital", json!({"signal_hz": PSK}));
        assert!(one["signals"].is_null() && !app.look(|s| s.is_on(BAND)));
        app.call("digital", json!({"on": false}));
        assert!(!app.look(|s| s.is_on(SWITCH)));
    }
}

#[gpui::test]
fn lists_the_stations_that_send_aprs(cx: &mut TestAppContext) {
    let mut app = connected(cx, Device::Computer);
    app.call("digital", json!({"aprs": true}));
    assert!(app.look(|s| s.option(MODE).contains("APRS")));
    let read = read(&mut app, |r| !r["packets"].as_array().unwrap().is_empty());
    let car = &read["packets"][0];
    assert_eq!(car["from"], "Q1ABC-9");
    assert_eq!(car["latitude"], 49.5);
    assert!(
        car["in_words"].as_str().unwrap().contains("67 km/h"),
        "{car}"
    );
    let error = app.try_call("digital", json!({"mode": "nonsense"}));
    assert!(error.is_err());
}
