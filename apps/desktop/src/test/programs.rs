// SPDX-License-Identifier: MPL-2.0

//! Other programs use the radio through the app: a made-up radio, and clients that speak as real programs do.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_wait::arrives;
use serde_json::{Value, json};

use super::transceiver::{allow, until};
use super::{Device, Running};
use crate::station::Screen;
use crate::transceiver::serve::{
    HRD, KENWOOD, KENWOOD_MADE_UP, OPEN, RIGCTLD, SCRIPTS, SHARED, TRACE, cards,
};
use crate::transceiver::{PAGE, SWITCH};
use crate::words::tests::missed;

const LIMIT: Duration = Duration::from_secs(60);

fn connected(cx: &mut TestAppContext) -> Running {
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Made-up radio", "Transceiver model": "Icom IC-7300"}}),
    );
    app.call("transceiver", json!({"action": "connect"}));
    until(&mut app, "connected", |s| {
        s["connected"] == true && s["frequency_hz"].is_number()
    });
    app
}

fn way(app: &mut Running, name: &str) -> Value {
    let state = app.call("programs", json!({}));
    let ways = state["ways"].as_array().unwrap();
    ways.iter().find(|w| w["way"] == name).unwrap().clone()
}

/// Opens this way in and returns its address.
#[track_caller]
fn open(app: &mut Running, name: &str) -> String {
    app.call("programs", json!({"action": "start", "way": name}));
    let end = Instant::now() + LIMIT;
    loop {
        let state = way(app, name);
        if let Some(address) = state["address"].as_str() {
            return address.into();
        }
        assert!(Instant::now() < end, "{state}");
        app.wait(0.1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Another program, which does not wait for the app, so the app goes on while it speaks.
struct Other(TcpStream);

impl Other {
    fn connect(address: &str) -> Self {
        Self(TcpStream::connect(address).unwrap())
    }

    /// Sends something and returns what comes up to this end.
    #[track_caller]
    fn ask(&mut self, app: &mut Running, question: &[u8], done: impl Fn(&[u8]) -> bool) -> Vec<u8> {
        self.0.write_all(question).unwrap();
        let (mut all, mut buffer) = (Vec::new(), [0; 4096]);
        let end = Instant::now() + LIMIT;
        while !done(&all) {
            assert!(
                Instant::now() < end,
                "{} after {}",
                String::from_utf8_lossy(&all),
                String::from_utf8_lossy(question)
            );
            app.wait(0.025);
            if arrives(&self.0, Duration::from_millis(5)).is_ok() {
                let count = self.0.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "it was closed");
                all.extend(&buffer[..count]);
            }
        }
        all
    }

    #[track_caller]
    fn says(&mut self, app: &mut Running, question: &str, answer: &str) {
        let all = self.ask(app, format!("{question}\n").as_bytes(), |all| {
            all.len() >= answer.len()
        });
        assert_eq!(String::from_utf8_lossy(&all), answer, "{question}");
    }

    /// A line of JSON and its answer.
    #[track_caller]
    fn script(&mut self, app: &mut Running, question: Value) -> Value {
        let all = self.ask(app, format!("{question}\n").as_bytes(), |a| {
            a.ends_with(b"\n")
        });
        serde_json::from_slice(&all).unwrap()
    }
}

#[gpui::test]
fn a_program_tunes_and_keys_the_radio(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let address = open(&mut app, RIGCTLD);
    let mut program = Other::connect(&address);
    program.says(&mut app, "F 7074000.000000", "RPRT 0\n");
    program.says(&mut app, "f", "7074000\n");
    program.says(&mut app, "M PKTUSB -1", "RPRT 0\n");
    until(&mut app, "tuned", |s| {
        s["frequency_hz"] == 7.074e6 && s["mode"] == "USB-D"
    });
    // Nobody allowed it to transmit.
    program.says(&mut app, "T 1", "RPRT -9\n");
    program.says(&mut app, "t", "0\n");
    allow(&mut app);
    program.says(&mut app, "T 1", "RPRT 0\n");
    until(&mut app, "keyed", |s| s["transmitting"] == true);
    let state = way(&mut app, RIGCTLD);
    assert_eq!(state["connected"].as_array().unwrap().len(), 1, "{state}");
    let requests = state["last_requests"].to_string();
    assert!(requests.contains("T 1"), "{state}");
    // It is gone without a word, and the radio does not go on.
    drop(program);
    until(&mut app, "let go", |s| s["transmitting"] == false);
    app.call("programs", json!({"action": "stop", "way": RIGCTLD}));
    assert!(TcpStream::connect(&address).is_err());
}

#[gpui::test]
fn every_way_leads_to_the_same_radio(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let mut rigctl = Other::connect(&open(&mut app, RIGCTLD));
    let mut kenwood = Other::connect(&open(&mut app, KENWOOD));
    let mut script = Other::connect(&open(&mut app, SCRIPTS));
    let mut hrd = Other::connect(&open(&mut app, HRD));
    kenwood.0.write_all(b"FA00018100000;").unwrap();
    let ends = |a: &[u8]| a.ends_with(b";");
    assert_eq!(kenwood.ask(&mut app, b"FA;", ends), b"FA00018100000;");
    rigctl.says(&mut app, "f", "18100000\n");
    let state = script.script(&mut app, json!({"do": "state"}));
    assert_eq!(state["frequency_hz"], 18.1e6, "{state}");
    // Older programs send lines to Ham Radio Deluxe.
    let line = hrd.ask(&mut app, b"get frequency\r", |a| a.ends_with(b"\r"));
    assert!(
        String::from_utf8_lossy(&line).contains("18100000"),
        "{line:?}"
    );
    let done = script.script(
        &mut app,
        json!({"do": "set", "frequency_hz": 21074000, "mode": "USB"}),
    );
    assert_ne!(done["ok"], false, "{done}");
    rigctl.says(&mut app, "f", "21074000\n");
}

#[gpui::test]
fn without_a_radio_programs_get_the_receiver(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    assert!(app.look(|s| !s.is_on(SWITCH)));
    let mut program = Other::connect(&open(&mut app, RIGCTLD));
    let hz = app.look(|s| s.receiver().unwrap().frequency) + 5000.0;
    program.says(&mut app, &format!("F {hz:.6}"), "RPRT 0\n");
    program.says(&mut app, "f", &format!("{hz:.0}\n"));
    program.says(&mut app, "M AM 0", "RPRT 0\n");
    let (there, mode) = app.look(|s| s.receiver().map(|r| (r.frequency, r.mode)).unwrap());
    assert!((there - hz).abs() < 1.0);
    assert_eq!(mode, crate::station::Mode::Am);
    // It cannot transmit, whatever is allowed.
    allow(&mut app);
    program.0.write_all(b"T 1\n").unwrap();
    let refused = program.ask(&mut app, b"", |a| a.ends_with(b"\n"));
    assert!(refused.starts_with(b"RPRT -"), "{refused:?}");
    let state = app.call("programs", json!({}));
    assert_eq!(state["controls"], "Receiver");
}

#[gpui::test]
fn only_a_person_opens_it_to_the_network(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let _ = app.try_call("set", json!({"values": {OPEN: true}}));
    assert!(app.look(|s| !s.is_on(OPEN)));
    app.look(|s| s.toggle(OPEN));
    assert!(app.look(|s| s.is_on(OPEN)));
    // Closing it is always right.
    app.call("set", json!({"values": {OPEN: false}}));
    assert!(app.look(|s| !s.is_on(OPEN)));
}

#[gpui::test]
fn what_is_on_stays_on(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    open(&mut app, RIGCTLD);
    app.call("set", json!({"values": {"Kenwood for programs": "TS-480"}}));
    app.wait(3.0);
    let mut app = app.start_again(cx);
    let state = way(&mut app, RIGCTLD);
    assert_eq!(state["on"], true);
    open(&mut app, RIGCTLD);
    assert_eq!(way(&mut app, KENWOOD)["on"], false);
    assert_eq!(
        app.look(|s| s.option("Kenwood for programs").to_string()),
        "TS-480"
    );
}

/// A made-up port at both ends: the app answers as a Kenwood on it and shares it at the same time.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn a_made_up_port_works_like_a_cable(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let name = open(&mut app, KENWOOD_MADE_UP);
    // Its name is always the same, in the folder of the app.
    assert!(name.ends_with("serial-port"), "{name}");
    app.call("set", json!({"values": {"Shared serial port": name}}));
    app.call(
        "set",
        json!({"values": {"Protocol of the shared port": "Only the bytes"}}),
    );
    let mut program = Other::connect(&open(&mut app, SHARED));
    let all = program.ask(&mut app, b"ID;", |a| a.ends_with(b";"));
    assert_eq!(all, b"ID019;");
    let state = app.call("programs", json!({}));
    let bytes = state["bytes_of_the_shared_port"].to_string();
    assert!(
        bytes.contains("49 44 3B") && bytes.contains("ID019;"),
        "{bytes}"
    );
}

/// The page with everything open, in every language and on every device.
#[gpui::test]
fn the_page_shows_every_way(cx: &mut TestAppContext) {
    for language in ["English", "Deutsch", "Türkçe"] {
        for device in Device::ALL {
            let mut app = Running::start(cx, device);
            let values = json!({"Language": language, "Show info buttons": true});
            app.call("set", json!({"values": values}));
            app.look(|s| {
                s.show(Screen::Rig);
                s.set_option(PAGE, "Programs");
            });
            app.listen();
            missed();
            app.wait(0.2);
            for card in cards() {
                app.look(|s| s.toggle(card.switch));
            }
            app.look(|s| {
                if cards().any(|c| c.switch == SHARED) {
                    s.toggle(TRACE);
                }
            });
            app.wait(0.5);
            let mut program = Other::connect(&open(&mut app, RIGCTLD));
            program.says(&mut app, "\\chk_vfo", "0\n");
            app.wait(0.5);
            let heard = app.heard();
            let copies = heard.iter().filter(|n| n.id.contains("copy ")).count();
            assert!(copies >= 4, "{device:?}: {copies}");
            assert_eq!(app.unnamed(), Vec::<String>::new());
            let mut missed = app.look(|_| missed());
            // Names of this and other programs, and what is the same everywhere.
            missed.retain(|t| {
                t.split(' ')
                    .any(|w| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase()))
            });
            assert!(missed.is_empty(), "{language}, {device:?}: {missed:#?}");
        }
    }
}
