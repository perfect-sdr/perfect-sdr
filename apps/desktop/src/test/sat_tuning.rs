// SPDX-License-Identifier: MPL-2.0

//! Transceivers that work through a satellite. They are made up, speak like a Kenwood on the network and have controls
//! of their own, which a file in the folder of own radio files describes. Several satellites fly where the ISS is.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use super::{Device, Running, iss};
use crate::config;
use crate::orbit::SATELLITES;
use crate::sat::View;
use crate::sat::tuning::{Converter, DOWNLINK, RECEIVER, STEP, Used, WHILE_SENDING};
use crate::station::now;
use crate::transceiver::beside::{SHOWN, UPLINK};
use crate::transceiver::satellite::{MAIN, SECOND, SUB, SWAPS, XIT};
use crate::transceiver::second;
use crate::transceiver::send::ALLOWED;

const RS44: u64 = 44909;
const SO50: u64 = 27607;

/// A radio with everything.
const FULL: &str = r#"
name = "Full"
maker = "Kenwood"
base = "kenwood"
protocol = "text"

[item.satellite]
label = "Satellite mode"
kind = "switch"
ask = "SA;"
answer = "SA{c:1};"
set = "SA{c:1};"

[item.sub]
label = "Sub band"
kind = "frequency"
ask = "FC;"
answer = "FC{n:11};"
set = "FC{n:11};"

[item.b_mode]
label = "Mode of B"
kind = "choice"
options = [["LSB", "1"], ["USB", "2"], ["CW", "3"], ["FM", "4"]]
ask = "BM;"
answer = "BM{c:1};"
set = "BM{c:1};"

[item.tone]
label = "Tone"
kind = "switch"
ask = "TO;"
answer = "TO{c:1};"
set = "TO{c:1};"

[item.tone_hz]
label = "Tone in Hz"
kind = "level"
ask = "TN;"
answer = "TN{n:4};"
set = "TN{n:4};"
range = [60, 260]
scale = 0.1

[item.xit_offset]
label = "XIT offset"
kind = "level"
ask = "XO;"
answer = "XO{s:5};"
set = "XO{s:5};"
range = [-9999, 9999]
"#;

/// What the radio has now, and every command that it was told.
#[derive(Clone, Default)]
struct Made {
    memory: Arc<Mutex<BTreeMap<String, String>>>,
    told: Arc<Mutex<Vec<String>>>,
}

impl Made {
    fn hz(&self, name: &str) -> f64 {
        let memory = self.memory.lock().unwrap();
        memory.get(name).map_or(0.0, |v| v.parse().unwrap())
    }

    fn is(&self, name: &str, value: &str) -> bool {
        self.memory.lock().unwrap().get(name).map(String::as_str) == Some(value)
    }

    fn turn(&self, name: &str, value: &str) {
        let mut memory = self.memory.lock().unwrap();
        memory.insert(name.into(), value.into());
    }

    fn told(&self) -> Vec<String> {
        self.told.lock().unwrap().clone()
    }

    fn sends(&self) -> bool {
        self.is("sends", "1")
    }
}

/// A radio that knows these commands and calls all others wrong.
fn made(knows: &[(&str, &str)]) -> (String, Made) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let radio = Made::default();
    for (name, value) in [("ID", "999"), ("FA", "00007100000"), ("MD", "1")] {
        radio.turn(name, value);
    }
    for (name, value) in knows {
        radio.turn(name, value);
    }
    let own = radio.clone();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer) = (String::new(), [0; 1024]);
            while let Ok(count @ 1..) = socket.read(&mut buffer) {
                rest += &String::from_utf8_lossy(&buffer[..count]);
                while let Some(end) = rest.find(';') {
                    let command: String = rest.drain(..=end).collect();
                    let command = command.trim_end_matches(';').to_string();
                    let Some(answer) = own.answer(&command) else {
                        continue;
                    };
                    if socket.write_all(answer.as_bytes()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    (address, radio)
}

impl Made {
    fn answer(&self, command: &str) -> Option<String> {
        let mut memory = self.memory.lock().unwrap();
        if command.len() > 2 || command.starts_with(['T', 'R']) {
            self.told.lock().unwrap().push(command.into());
        }
        if let "TX" | "TX0" | "TX1" | "RX" = command {
            let sends = if command == "RX" { "0" } else { "1" };
            memory.insert("sends".into(), sends.into());
            return None;
        }
        if command == "IF" {
            let sends = memory.get("sends").map_or("0", String::as_str);
            let (hz, mode) = (&memory["FA"], &memory["MD"]);
            return Some(format!("IF{hz}     +0000000000{sends}{mode}000000 ;"));
        }
        let (name, value) = command.split_at(command.len().min(2));
        match (memory.contains_key(name), value) {
            (false, _) => Some("?;".into()),
            (true, "") => Some(format!("{name}{};", memory[name])),
            (true, value) => {
                memory.insert(name.into(), value.into());
                if name == "FR" && memory.contains_key("FT") {
                    memory.insert("FT".into(), value.into());
                }
                None
            }
        }
    }
}

const ALL: [(&str, &str); 10] = [
    ("FB", "00007150000"),
    ("FT", "0"),
    ("FR", "0"),
    ("SA", "0"),
    ("FC", "00144300000"),
    ("BM", "2"),
    ("TO", "0"),
    ("TN", "0885"),
    ("XO", "+0000"),
    ("XT", "0"),
];

/// The orbit of the ISS under another number.
fn on_that_way(number: u64) -> String {
    let lines = iss().replace("25544", &number.to_string());
    let summed = |line: &str| {
        let line = &line[..line.len() - 1];
        let digits = line
            .chars()
            .map(|c| c.to_digit(10).unwrap_or((c == '-').into()));
        format!("{line}{}", digits.sum::<u32>() % 10)
    };
    let mut lines = lines.lines();
    let name = lines.next().unwrap().to_string();
    lines.fold(name, |all, line| format!("{all}\n{}", summed(line)))
}

/// The app without radios of its own, with this satellite above it and a transceiver that knows these commands.
fn with_radio(cx: &mut TestAppContext, satellite: u64, knows: &[(&str, &str)]) -> (Running, Made) {
    let app = Running::start(cx, Device::Computer);
    let folder = config::folder().unwrap();
    for number in [RS44, SO50] {
        std::fs::write(
            folder.join(format!("orbits/{number}.csv")),
            on_that_way(number),
        )
        .unwrap();
    }
    std::fs::create_dir_all(folder.join("radios")).unwrap();
    std::fs::write(folder.join("radios/full.toml"), FULL).unwrap();
    let mut app = app.start_again(cx);
    follow(&mut app, satellite);
    let (address, radio) = made(knows);
    let ways = json!({"values": {
        "Transceiver connection": "Network",
        "Transceiver model": "Kenwood Full",
        "Transceiver address": address,
    }});
    app.call("set", ways);
    app.call("transceiver", json!({"action": "connect"}));
    app.until("connected", |s| s["transceiver"]["frequency_hz"] == 7.1e6);
    (app, radio)
}

/// Follows it from a place that it comes to in a minute.
fn follow(app: &mut Running, number: u64) {
    let grid = app.look(|s| {
        let index = SATELLITES.iter().position(|s| s.number == number).unwrap();
        s.track(index);
        let below = s.sky.at(index, now() + 60.0).unwrap();
        Location {
            latitude: below.latitude,
            longitude: below.longitude,
            height: 0.0,
        }
        .grid()
    });
    app.call("set", json!({"values": {"Grid locator": grid}}));
    app.wait(0.2);
}

fn ways(app: &mut Running, down: &str, up: &str) {
    app.call("set", json!({"values": {DOWNLINK: down, UPLINK: up}}));
}

/// Waits for something that takes time on a real clock.
#[track_caller]
fn until(app: &mut Running, what: &str, done: impl Fn(&mut Running) -> bool) {
    for _ in 0..500 {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.05);
        if done(app) {
            return;
        }
    }
    panic!("{what}: {:#}", app.call("satellite_radio", json!({})));
}

fn state(app: &mut Running) -> Value {
    app.call("satellite_radio", json!({}))
}

fn near(a: f64, b: f64, far: f64) -> bool {
    (a - b).abs() < far
}

#[gpui::test]
fn a_radio_works_through_a_transponder(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, RS44, &ALL);
    app.call("satellite_radio", json!({"action": "suggest"}));
    until(&mut app, "suggested", |app| {
        app.look(|s| s.option(UPLINK)) != SHOWN
    });
    let chosen = app.look(|s| (s.option(DOWNLINK), s.option(UPLINK)));
    assert_eq!(chosen, (MAIN, SUB));
    until(&mut app, "tuned", |_| {
        near(radio.hz("FA"), 435.64e6, 12e3) && near(radio.hz("FC"), 145.965e6, 4e3)
    });
    until(&mut app, "satellite mode and sidebands", |_| {
        radio.is("SA", "1") && radio.is("MD", "2") && radio.is("BM", "1")
    });
    let now = state(&mut app);
    assert_eq!(
        (&now["down_mode"], &now["up_mode"]),
        (&json!("USB"), &json!("LSB"))
    );
    let words = now["now"].as_str().unwrap();
    assert!(words.starts_with("Down 435.6"), "{words}");
    assert!(words.contains("USB on A, up 145.96"), "{words}");
    assert!(words.ends_with("LSB on the sub band"), "{words}");

    // A correction only moves what is sent.
    let (down, up) = (radio.hz("FA"), radio.hz("FC"));
    let correct = json!({"action": "correct", "send_hz": 3000, "receive_hz": 0});
    app.call("satellite_radio", correct);
    until(&mut app, "corrected", |_| {
        near(radio.hz("FC"), up + 3e3, 700.0)
    });
    assert!(near(radio.hz("FA"), down, 700.0));
    app.call(
        "satellite_radio",
        json!({"action": "correct", "send_hz": 0}),
    );
    until(&mut app, "back", |_| near(radio.hz("FC"), up, 700.0));

    // The other way around inside of the transponder.
    app.call("satellite_radio", json!({"action": "move", "hz": 8000}));
    until(&mut app, "moved", |_| {
        near(radio.hz("FA"), down + 8e3, 900.0) && near(radio.hz("FC"), up - 8e3, 900.0)
    });
    // The knob of the radio does the same.
    app.wait(1.0);
    let turned = radio.hz("FA") - 6e3;
    radio.turn("FA", &format!("{turned:011.0}"));
    until(&mut app, "knob", |_| {
        // The app may tune at the very same moment. Whoever turns the knob goes on then.
        if !near(radio.hz("FA"), turned, 900.0) {
            radio.turn("FA", &format!("{turned:011.0}"));
        }
        near(radio.hz("FC"), up - 2e3, 900.0)
    });
    assert!(
        near(radio.hz("FA"), down + 2e3, 900.0),
        "{}",
        radio.hz("FA")
    );

    // Afterwards everything is as it was.
    ways(&mut app, RECEIVER, SHOWN);
    until(&mut app, "put back", |_| {
        radio.is("SA", "0")
            && radio.is("FA", "00007100000")
            && radio.is("FC", "00144300000")
            && radio.is("MD", "1")
            && radio.is("BM", "2")
    });
    assert_eq!(state(&mut app)["with_satellite"], false);
    assert!(!radio.told().iter().any(|t| t.starts_with("TX")));
}

#[gpui::test]
fn split_and_xit_reach_the_uplink(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, RS44, &ALL);
    app.call(
        "set",
        json!({"values": {"Satellite mode of the radio": false, STEP: "10 Hz"}}),
    );
    ways(&mut app, MAIN, SECOND);
    until(&mut app, "split", |_| {
        near(radio.hz("FB"), 145.965e6, 4e3) && radio.is("FT", "1")
    });
    assert!(radio.is("SA", "0"));
    ways(&mut app, MAIN, XIT);
    until(&mut app, "xit", |_| {
        radio.is("XT", "1") && radio.is("FT", "1")
    });
    assert!(near(radio.hz("FB") + radio.hz("XO"), 145.965e6, 4e3));
    ways(&mut app, RECEIVER, SHOWN);
    until(&mut app, "put back", |_| {
        radio.is("XT", "0") && radio.is("FT", "0") && radio.is("FB", "00007150000")
    });
}

#[gpui::test]
fn one_frequency_goes_up_before_it_sends(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, RS44, &[]);
    app.look(|s| s.suggest_ways());
    until(&mut app, "suggested", |app| {
        app.look(|s| s.way_up()) == SWAPS
    });
    until(&mut app, "receives", |_| {
        near(radio.hz("FA"), 435.64e6, 12e3)
    });
    // Nobody has allowed it.
    assert!(
        app.try_call("transceiver", json!({"action": "transmit"}))
            .is_err()
    );
    app.look(|s| s.toggle(ALLOWED));
    app.wait(0.5);
    app.call("transceiver", json!({"action": "transmit"}));
    until(&mut app, "sends", |_| radio.sends());
    assert!(near(radio.hz("FA"), 145.965e6, 4e3), "{}", radio.hz("FA"));
    assert!(radio.is("MD", "1"));
    // Doppler stands still there.
    let there = radio.hz("FA");
    app.wait(1.0);
    std::thread::sleep(Duration::from_millis(1200));
    app.wait(1.0);
    assert_eq!(radio.hz("FA"), there);
    app.call("transceiver", json!({"action": "stop"}));
    until(&mut app, "receives again", |_| {
        !radio.sends() && near(radio.hz("FA"), 435.64e6, 12e3) && radio.is("MD", "2")
    });
    let told = radio.told();
    let keyed = told.iter().position(|t| t.starts_with("TX")).unwrap();
    let tuned = told.iter().position(|t| t.starts_with("FA00145")).unwrap();
    assert!(tuned < keyed, "{told:?}");
    let last = told[..keyed].iter().rev().find(|t| t.starts_with("FA0"));
    assert!(last.unwrap().starts_with("FA00145"), "{told:?}");
}

#[gpui::test]
fn nothing_is_sent_on_the_downlink(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, RS44, &ALL);
    app.look(|s| s.toggle(ALLOWED));
    ways(&mut app, MAIN, SHOWN);
    until(&mut app, "receives", |_| {
        near(radio.hz("FA"), 435.64e6, 12e3)
    });
    app.wait(0.5);
    let no = app.try_call("transceiver", json!({"action": "transmit"}));
    let no = no.unwrap_err();
    assert!(no.contains("receive frequency"), "{no}");
    // The beacon cannot be answered either.
    ways(&mut app, MAIN, SECOND);
    let beacon = json!({"action": "channel", "channel": "Beacon"});
    app.call("satellite_radio", beacon);
    until(&mut app, "beacon", |_| {
        near(radio.hz("FA"), 435.605e6, 12e3)
    });
    app.wait(0.3);
    let no = app.try_call("transceiver", json!({"action": "transmit"}));
    assert!(no.unwrap_err().contains("does not listen"));
    assert!(!radio.told().iter().any(|t| t.starts_with("TX")));
}

#[gpui::test]
fn a_tone_opens_and_arms_a_repeater(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, SO50, &ALL);
    let arm = json!({"action": "arm"});
    assert!(app.try_call("satellite_radio", arm.clone()).is_err());
    ways(&mut app, MAIN, SUB);
    until(&mut app, "tone", |_| {
        radio.is("TO", "1") && radio.is("TN", "0670") && radio.is("MD", "4")
    });
    let words = state(&mut app)["now"].as_str().unwrap().to_string();
    assert!(words.ends_with("tone 67.0"), "{words}");
    // It transmits, so it needs the permission.
    let no = app.try_call("satellite_radio", arm.clone()).unwrap_err();
    assert!(no.contains("74.4"), "{no}");
    assert!(!radio.sends());
    app.look(|s| s.toggle(ALLOWED));
    app.wait(0.5);
    app.call("satellite_radio", arm);
    until(&mut app, "arms", |_| radio.sends());
    assert!(radio.is("TN", "0744"));
    until(&mut app, "has armed", |_| {
        !radio.sends() && radio.is("TN", "0670")
    });
    assert_eq!(state(&mut app)["arming"], false);
    ways(&mut app, RECEIVER, SHOWN);
    until(&mut app, "put back", |_| {
        radio.is("TO", "0") && radio.is("TN", "0885")
    });
}

#[gpui::test]
fn a_second_radio_sends(cx: &mut TestAppContext) {
    let (mut app, first) = with_radio(cx, RS44, &ALL);
    let (address, second) = made(&ALL);
    let same = app.look(|s| s.text("Transceiver address").to_string());
    let values = |address: &str| {
        json!({"values": {
            second::WAY: "Network", second::MODEL: "Kenwood Full", second::ADDRESS: address, DOWNLINK: MAIN,
        }})
    };
    app.call("set", values(&same));
    app.call("satellite_radio", json!({"action": "connect_second"}));
    app.wait(0.2);
    let words = state(&mut app)["second_radio"]["status"].to_string();
    assert!(words.contains("first radio"), "{words}");
    app.call("set", values(&address));
    until(&mut app, "both", |_| {
        near(first.hz("FA"), 435.64e6, 12e3) && near(second.hz("FA"), 145.965e6, 4e3)
    });
    until(&mut app, "sideband", |_| {
        second.is("MD", "1") && first.is("MD", "2")
    });
    let key = json!({"action": "key_second"});
    assert!(app.try_call("satellite_radio", key.clone()).is_err());
    app.look(|s| s.toggle(ALLOWED));
    app.wait(0.3);
    // The one that receives must not send there.
    assert!(
        app.try_call("transceiver", json!({"action": "transmit"}))
            .is_err()
    );
    app.call("satellite_radio", key);
    until(&mut app, "sends", |_| second.sends());
    app.call("satellite_radio", json!({"action": "release_second"}));
    until(&mut app, "quiet", |_| !second.sends());
    assert!(!first.told().iter().any(|t| t.starts_with("TX")));
    ways(&mut app, RECEIVER, SHOWN);
    until(&mut app, "first is back", |_| first.is("FA", "00007100000"));
    app.call("satellite_radio", json!({"action": "disconnect_second"}));
    app.wait(0.2);
    assert_eq!(state(&mut app)["second_radio"]["on"], false);
}

#[gpui::test]
fn converters_bring_far_bands_to_the_radio(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, RS44, &ALL);
    let add = |link: &str, from: f64, to: f64, offset: f64| {
        json!({
            "action": "add_converter", "link": link, "from_mhz": from, "to_mhz": to, "offset_mhz": offset,
        })
    };
    // 13 cm through a radio on 70 cm, and 10 GHz on 739 MHz.
    app.call("satellite_radio", add("up", 2400.0, 2450.0, 1968.0));
    app.call("satellite_radio", add("down", 10400.0, 10600.0, 9750.0));
    app.look(|s| {
        let radio = Used::Transceiver;
        assert_eq!(2400.25e6 - s.converted(true, radio, 2400.25e6), 432.25e6);
        assert_eq!(
            s.converted(false, radio, 2400.25e6),
            0.0,
            "only for sending"
        );
        assert_eq!(s.at_receiver(10489.75), 739.75e6);
        assert_eq!(
            s.converted_back(739.75e6),
            0.0,
            "this one does not send there"
        );
    });
    // The transceiver hears the followed one through a converter too. The Doppler shift is that on the air.
    app.call("satellite_radio", add("down", 430.0, 440.0, 407.0));
    ways(&mut app, MAIN, SHOWN);
    until(&mut app, "converted", |_| {
        near(radio.hz("FA"), 28.64e6, 12e3)
    });
    let now = state(&mut app);
    let far = now["down_hz"].as_f64().unwrap() - now["radio_down_hz"].as_f64().unwrap();
    assert!(near(far, 407e6, 5.0), "{far}");
    let all = now["converters"].as_array().unwrap();
    assert_eq!(all.len(), 3);
    app.call(
        "satellite_radio",
        json!({"action": "remove_converter", "index": 2}),
    );
    until(&mut app, "direct", |_| near(radio.hz("FA"), 435.64e6, 12e3));
    for wrong in [
        json!({"action": "remove_converter", "index": 9}),
        json!({"action": "add_converter", "link": "up"}),
        add("sideways", 1.0, 2.0, 0.5),
        add("up", 440.0, 430.0, 400.0),
        add("up", 430.0, 440.0, 435.0),
        json!({"action": "correct"}),
        json!({"action": "move"}),
        json!({"action": "channel", "channel": "Nobody"}),
        json!({"action": "dance"}),
    ] {
        assert!(
            app.try_call("satellite_radio", wrong.clone()).is_err(),
            "{wrong}"
        );
    }
    // They are still there the next time.
    app.wait(3.0);
    let mut app = app.start_again(cx);
    assert_eq!(app.look(|s| s.converters().len()), 2);
}

#[gpui::test]
fn a_receiver_hears_through_a_converter(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    follow(&mut app, 25544);
    app.look(|s| {
        s.add_converter(Converter {
            up: false,
            from: 430.0,
            to: 440.0,
            offset: 290.0,
            higher: false,
            used: Used::App,
        })
        .unwrap();
        let repeater = SATELLITES[s.tracked].channels.iter().find(|c| c.tone > 0.0);
        s.listen_to_channel(repeater.unwrap());
    });
    app.wait(0.5);
    app.look(|s| {
        s.at(
            crate::choice::At::On(crate::station::Screen::Satellites),
            |s| {
                let rx = s.receiver().unwrap();
                assert_eq!(rx.frequency, 147.8e6);
                assert!(s.is_at_satellite(s.tracked, rx));
                assert_eq!(s.sat_link().unwrap().sky, 437.8e6);
                // The shift is that of 437.8 MHz, not that of 147.8.
                let shift = s.sky.view(s.tracked, now()).unwrap().doppler(437.8e6);
                assert!(near(rx.shift, shift, 60.0), "{} {shift}", rx.shift);
            },
        );
    });
}

#[gpui::test]
fn the_logbook_gets_both_links_and_the_direction(cx: &mut TestAppContext) {
    let (mut app, _radio) = with_radio(cx, RS44, &ALL);
    ways(&mut app, MAIN, SUB);
    app.wait(0.3);
    let log = json!({"call": "Q1ABC", "satellite": "RS-44"});
    app.call("log_contact", log);
    let entries = |app: &mut Running, call: &str| {
        app.look(|s| {
            let found = s.records.entries().find(|(_, e)| e.get("CALL") == call);
            found.unwrap().1
        })
    };
    let entry = entries(&mut app, "Q1ABC");
    assert_eq!(entry.get("FREQ_RX"), "435.64");
    assert_eq!(entry.get("FREQ"), "145.965");
    assert_eq!((entry.get("BAND"), entry.get("BAND_RX")), ("2m", "70cm"));
    assert_eq!(entry.get("SAT_MODE"), "V/U");
    let number = |name: &str| entry.get(name).parse::<f64>().unwrap();
    let seen = app.look(|s| s.sky.view(s.tracked, now()).unwrap());
    let turned = (number("ANT_AZ") - seen.azimuth + 540.0).rem_euclid(360.0) - 180.0;
    assert!(turned.abs() < 40.0 && near(number("ANT_EL"), seen.elevation, 15.0));
    // What was given stays, and another satellite has nothing to do with this one.
    app.call(
        "log_contact",
        json!({
            "call": "Q2XYZ", "satellite": "RS-44", "frequency_hz": 435.62e6, "sent_frequency_hz": 145.985e6,
            "fields": {"ant_az": "12"},
        }),
    );
    let entry = entries(&mut app, "Q2XYZ");
    assert_eq!((entry.get("FREQ"), entry.get("ANT_AZ")), ("145.985", "12"));
    assert_eq!(entry.get("ANT_EL"), "");
    app.call("log_contact", json!({"call": "Q3AAA", "satellite": "AO-7"}));
    assert_eq!(entries(&mut app, "Q3AAA").get("FREQ"), "");
    // The line at the bottom of the logbook does it too, without a receiver.
    let saved = app.look(|s| {
        s.show_sat(View::Radio);
        s.start_contact();
        s.quick_place()
    });
    assert_eq!(saved, Ok((435.64e6, "USB".to_string())));
}

#[gpui::test]
fn the_screen_shows_what_the_radio_does(cx: &mut TestAppContext) {
    let (mut app, radio) = with_radio(cx, SO50, &ALL);
    ways(&mut app, MAIN, SUB);
    app.look(|s| s.show_sat(View::Radio));
    app.listen();
    until(&mut app, "tuned", |_| radio.is("TN", "0670"));
    let heard = |app: &mut Running, what: &str| {
        let all = app.heard();
        let found = |n: &super::Node| n.name.contains(what) || n.value.contains(what);
        assert!(all.iter().any(found), "{what}: {all:#?}");
    };
    heard(&mut app, "tone 67.0");
    for name in [
        "Arm",
        "Suggest for this radio",
        "Add converter",
        "Satellite mode",
    ] {
        heard(&mut app, name);
    }
    app.look(|s| {
        for (name, text) in [
            ("Converter from, MHz", "2400"),
            ("Converter to, MHz", "2450,5"),
            ("Converter offset, MHz", "1968"),
        ] {
            s.texts.insert(name, text.into());
        }
        s.add_typed_converter();
        s.correct_link(true, -10.0);
    });
    app.wait(0.1);
    heard(&mut app, "Receive, 2400 to 2450.5 MHz");
    heard(&mut app, "\u{2212}10 Hz");
    // It is said below the map as well, and in the menu.
    app.look(|s| s.show_sat(View::Map));
    app.wait(0.1);
    heard(&mut app, "tone 67.0");
}

#[gpui::test]
fn the_radio_view_fits_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.toggle(second::SWITCH);
            s.set_option(WHILE_SENDING, "Stands still");
            s.show_sat(View::Radio);
        });
        app.wait(0.2);
        app.listen();
        let all = app.heard();
        assert!(all.iter().any(|n| n.name == "Add converter"), "{device:?}");
        assert!(all.iter().all(|n| !n.name.is_empty() || n.role != "Button"));
    }
}
