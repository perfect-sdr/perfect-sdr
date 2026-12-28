// SPDX-License-Identifier: MPL-2.0

//! The tools for a transceiver, with made-up radios and an amplifier that is made up too.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_rig::Connection;
use perfect_sdr_rig::shack::devices;
use serde_json::{Value, json};

use super::transceiver::allow;
use super::{Device, Running, web};
use crate::config;
use crate::mcp;
use crate::transceiver::send::{ALLOWED, SOUND};
use crate::transceiver::tools::{
    devices as beside, dstar, files, if_output, scan, sweep, tune, voice,
};
use perfect_sdr_release::trial::Signer;

/// A radio like the TS-590. What it was told survives a lost connection, as in a real one.
#[derive(Default)]
struct Radio {
    memory: BTreeMap<&'static str, String>,
    told: Vec<String>,
    sends: bool,
    /// Cuts the connection once.
    cut: bool,
}

type Shared = Arc<Mutex<Radio>>;

/// Where there is a signal.
const SIGNAL: &str = "00007105000";

fn answer(radio: &mut Radio, command: &str) -> Option<String> {
    radio.told.push(command.into());
    if matches!(command, "TX" | "TX0" | "TX1" | "RX") {
        radio.sends = command != "RX";
        return None;
    }
    let memory = &mut radio.memory;
    let known = memory.keys().copied().find(|k| command.starts_with(k));
    let sends = u8::from(radio.sends);
    match (command, known) {
        ("IF", _) => {
            let (hz, mode) = (&memory["FA"], &memory["MD"]);
            Some(format!("IF{hz}     +0000000000{sends}{mode}000000 ;"))
        }
        ("SM0", _) => {
            let level = if memory["FA"] == SIGNAL { 20 } else { 3 };
            Some(format!("SM0{level:04};"))
        }
        (_, Some(name)) if name == command => Some(format!("{name}{};", memory[name])),
        (_, Some(name)) => {
            memory.insert(name, command[name.len()..].into());
            None
        }
        _ => Some("?;".into()),
    }
}

fn kenwood() -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let memory = [
        ("ID", "021"),
        ("FA", "00007100000"),
        ("FB", "00007150000"),
        ("MD", "1"),
        ("DA", "0"),
        ("FT", "0"),
        ("FR", "0"),
        ("SM0", "0003"),
        ("PC", "050"),
    ];
    let radio = Radio {
        memory: memory.map(|(k, v)| (k, v.to_string())).into(),
        ..Default::default()
    };
    let shared = Arc::new(Mutex::new(radio));
    let radio = shared.clone();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer) = (String::new(), [0; 1024]);
            while let Ok(count @ 1..) = socket.read(&mut buffer) {
                if std::mem::take(&mut radio.lock().unwrap().cut) {
                    break;
                }
                rest += &String::from_utf8_lossy(&buffer[..count]);
                let mut out = String::new();
                while let Some(end) = rest.find(';') {
                    let command: String = rest.drain(..=end).collect();
                    let command = command.trim_end_matches(';');
                    out += &answer(&mut radio.lock().unwrap(), command).unwrap_or_default();
                }
                if socket.write_all(out.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    (address, shared)
}

fn connect(app: &mut Running, model: &str, address: &str) {
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Network", "Transceiver model": model,
            "Transceiver address": address}}),
    );
    app.call("transceiver", json!({"action": "connect"}));
    app.until("connected", |s| {
        s["transceiver"]["connected"] == true && !s["transceiver"]["frequency_hz"].is_null()
    });
}

fn start(cx: &mut TestAppContext) -> (Running, Shared) {
    let (address, radio) = kenwood();
    let mut app = Running::start(cx, Device::Computer);
    connect(&mut app, "Kenwood TS-590S", &address);
    (app, radio)
}

fn tool(app: &mut Running, wish: Value) -> Value {
    app.call("transceiver_tools", wish)
}

/// Waits for the thing itself. The longest that anything here takes is ten seconds.
#[track_caller]
fn wait_for(app: &mut Running, what: &str, mut done: impl FnMut(&mut Running) -> bool) {
    for _ in 0..1500 {
        std::thread::sleep(Duration::from_millis(10));
        app.wait(0.025);
        if done(app) {
            return;
        }
    }
    let state = tool(app, json!({}));
    let notice = app.look(|s| s.notice.as_ref().map(|n| n.0.clone()));
    panic!("{what}: {notice:?} {state:#}");
}

fn set(app: &mut Running, values: &[(&str, &str)]) {
    let values: serde_json::Map<_, _> = values
        .iter()
        .map(|(k, v)| (k.to_string(), json!(v)))
        .collect();
    app.call("set", json!({"values": values}));
}

fn is(radio: &Shared, name: &str, value: &str) -> bool {
    radio.lock().unwrap().memory[name] == value
}

fn has_keyed(radio: &Shared) -> bool {
    radio
        .lock()
        .unwrap()
        .told
        .iter()
        .any(|t| t.starts_with("TX"))
}

/// Power, mode and frequency as at the start, and silent.
fn is_as_before(radio: &Shared) -> bool {
    is(radio, "PC", "050")
        && is(radio, "MD", "1")
        && is(radio, "FA", "00007100000")
        && !radio.lock().unwrap().sends
}

#[gpui::test]
fn tuning_puts_everything_back(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    wait_for(&mut app, "power", |a| {
        a.look(|s| s.transceiver.status.values.contains_key("power"))
    });
    let error = app
        .try_call("transceiver_tools", json!({"action": "tune"}))
        .unwrap_err();
    assert!(error.contains(ALLOWED), "{error}");
    app.wait(0.5);
    assert!(!has_keyed(&radio) && is_as_before(&radio));

    allow(&mut app);
    set(&mut app, &[(tune::TIME, "5 s")]);
    radio.lock().unwrap().told.clear();
    tool(&mut app, json!({"action": "tune"}));
    wait_for(&mut app, "carrier", |_| radio.lock().unwrap().sends);
    {
        // It was weak, and in a mode with a carrier, before it was keyed.
        let radio = radio.lock().unwrap();
        let place = |c: &str| radio.told.iter().position(|t| t == c);
        let keyed = radio.told.iter().position(|t| t.starts_with("TX"));
        assert!(place("PC010") < place("MD4") && place("PC010").is_some());
        assert!(place("MD4") < keyed, "{:?}", radio.told);
    }
    // Nothing else moves the radio now.
    assert!(app.look(|s| s.start_sweep()).is_err());
    // It ends by itself.
    wait_for(&mut app, "restored", |_| is_as_before(&radio));
    wait_for(&mut app, "known", |a| {
        tool(a, json!({}))["tune"]["puts_back"] == false
    });

    // By hand.
    tool(&mut app, json!({"action": "tune"}));
    wait_for(&mut app, "second", |_| radio.lock().unwrap().sends);
    tool(&mut app, json!({"action": "stop"}));
    wait_for(&mut app, "stopped", |_| is_as_before(&radio));
    wait_for(&mut app, "known", |a| {
        a.look(|s| s.text(tune::BEFORE).is_empty())
    });

    // Without the permission it ends too.
    tool(&mut app, json!({"action": "tune"}));
    wait_for(&mut app, "third", |_| radio.lock().unwrap().sends);
    app.look(|s| s.toggle(ALLOWED));
    wait_for(&mut app, "let go", |_| is_as_before(&radio));
}

#[gpui::test]
fn a_lost_connection_does_not_keep_the_power(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    allow(&mut app);
    wait_for(&mut app, "power", |a| {
        a.look(|s| s.transceiver.status.values.contains_key("power"))
    });
    set(&mut app, &[(tune::TIME, "60 s")]);
    tool(&mut app, json!({"action": "tune"}));
    wait_for(&mut app, "carrier", |_| radio.lock().unwrap().sends);
    radio.lock().unwrap().cut = true;
    wait_for(&mut app, "gone", |a| {
        a.look(|s| s.transceiver.status.connection != Connection::Connected)
    });
    // It is noted, so that even a new start of the app would find it.
    let noted = app.look(|s| s.text(tune::BEFORE).to_string());
    assert!(noted.contains("50"), "{noted}");
    wait_for(&mut app, "restored", |_| is_as_before(&radio));
    assert!(!app.look(|s| s.tunes_up()));
}

#[gpui::test]
fn a_sweep_draws_the_band_and_goes_back(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    // Even with the permission it only listens.
    allow(&mut app);
    set(
        &mut app,
        &[
            (sweep::FROM, "7.1"),
            (sweep::TO, "7.11"),
            (sweep::STEP, "1 kHz"),
        ],
    );
    app.call(
        "set",
        json!({"values": {"Follow transceiver": "Both ways"}}),
    );
    tool(&mut app, json!({"action": "sweep"}));
    assert!(
        app.try_call("transceiver_tools", json!({"action": "search"}))
            .is_err()
    );
    wait_for(&mut app, "done", |a| !a.look(|s| s.is_sweeping()));
    let state = tool(&mut app, json!({"action": "mark"}));
    let state = &state["sweep"];
    assert_eq!((&state["steps"], &state["passes"]), (&json!(11), &json!(1)));
    assert_eq!(state["strongest_hz"], 7.105e6);
    assert_eq!(state["marks_hz"], json!([7.105e6]));
    let levels = state["db_above_s9"].as_array().unwrap();
    assert!(levels.iter().all(Value::is_number), "{levels:?}");
    wait_for(&mut app, "back", |_| is_as_before(&radio));

    // Again and again, until it is stopped.
    set(&mut app, &[(sweep::PASSES, "Again and again")]);
    tool(&mut app, json!({"action": "sweep"}));
    wait_for(&mut app, "passes", |a| {
        tool(a, json!({}))["sweep"]["passes"].as_u64() > Some(2)
    });
    tool(&mut app, json!({"action": "stop"}));
    wait_for(&mut app, "back again", |_| is_as_before(&radio));

    // A click into the picture tunes.
    app.call("show", json!({"screen": "Transceiver"}));
    set(&mut app, &[("Transceiver page", "Tools")]);
    app.wait(0.1);
    app.look(|s| {
        let bounds = s.tools.sweep.bounds.get().expect("the picture is shown");
        let hz = s.tools.sweep.frequency_at(bounds.center());
        assert_eq!(hz, Some(7.105e6));
        s.tune_from_sweep(hz.unwrap());
    });
    wait_for(&mut app, "tuned", |_| is(&radio, "FA", SIGNAL));
    assert!(!has_keyed(&radio));

    // Too many steps are refused.
    set(&mut app, &[(sweep::TO, "30")]);
    let error = app.look(|s| s.start_sweep()).unwrap_err();
    assert!(error.contains("steps"), "{error}");
}

#[gpui::test]
fn the_search_stops_at_signals(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    allow(&mut app);
    set(
        &mut app,
        &[
            (sweep::FROM, "7.1"),
            (sweep::TO, "7.11"),
            (sweep::STEP, "1 kHz"),
        ],
    );
    // This radio says nothing about its squelch.
    set(&mut app, &[(scan::THRESHOLD, scan::SQUELCH)]);
    let error = app
        .try_call("transceiver_tools", json!({"action": "search"}))
        .unwrap_err();
    assert!(error.contains("squelch"), "{error}");
    set(&mut app, &[(scan::THRESHOLD, "S7")]);
    tool(&mut app, json!({"action": "search"}));
    wait_for(&mut app, "signal", |a| a.look(|s| s.is_listening()));
    let state = tool(&mut app, json!({}));
    assert_eq!(state["search"]["found"][0]["frequency_hz"], 7.105e6);
    assert!(is(&radio, "FA", SIGNAL));

    // It leaves it, and comes back to it after a round.
    tool(&mut app, json!({"action": "search_on"}));
    wait_for(&mut app, "again", |a| {
        tool(a, json!({}))["search"]["found"][0]["times"] == 2
    });
    // Once it is left out it is not found any more.
    tool(
        &mut app,
        json!({"action": "leave_out", "frequency_hz": 7.105e6}),
    );
    assert_eq!(app.look(|s| s.text(scan::SKIPPED).to_string()), "7.105");
    wait_for(&mut app, "goes on", |a| !a.look(|s| s.is_listening()));
    app.wait(1.0);
    assert_eq!(tool(&mut app, json!({}))["search"]["found"][0]["times"], 2);
    tool(&mut app, json!({"action": "stop"}));
    wait_for(&mut app, "back", |_| is_as_before(&radio));

    // Through the memories, and it stays there.
    tool(
        &mut app,
        json!({"action": "take_back", "frequency_hz": 7.105e6}),
    );
    set(&mut app, &[(scan::WHERE, "Memories")]);
    app.look(|s| s.memories.clear());
    let error = app.look(|s| s.start_search()).unwrap_err();
    assert!(error.contains("memories"), "{error}");
    for (name, hz) in [("Quiet", 7.12e6), ("Net", 7.105e6)] {
        app.call(
            "memory",
            json!({"action": "add", "name": name, "frequency_hz": hz, "mode": "LSB"}),
        );
    }
    set(&mut app, &[(scan::GO_ON, "Stay there")]);
    app.look(|s| s.tools.scan.found.clear());
    tool(&mut app, json!({"action": "search"}));
    wait_for(&mut app, "stays", |a| !a.look(|s| s.is_searching()));
    let found = tool(&mut app, json!({}))["search"]["found"].clone();
    assert_eq!(
        (found[0]["name"].as_str(), &found[1]),
        (Some("Net"), &Value::Null)
    );
    assert!(is(&radio, "FA", SIGNAL) && !has_keyed(&radio));
}

/// How often the radio was keyed.
fn times_keyed(radio: &Shared) -> usize {
    let radio = radio.lock().unwrap();
    radio.told.iter().filter(|t| t.starts_with("TX")).count()
}

#[gpui::test]
fn voice_messages_are_sent_again_until_somebody_answers(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    let path = app.home.join("cq.wav");
    let sound = mcp::wav(&vec![[0.3, 0.3]; 24_000], 48_000);
    std::fs::write(&path, sound).unwrap();
    tool(
        &mut app,
        json!({"action": "voice_take", "number": 2, "text": path.to_str().unwrap()}),
    );
    app.wait(0.1);
    let state = tool(&mut app, json!({}));
    let message = json!({"number": 2, "name": "cq", "seconds": 0.5});
    assert_eq!(state["voice"]["messages"], json!([message]));

    app.look(|s| s.texts.insert(SOUND, "test:radio".into()));
    let play = json!({"action": "voice_play", "number": 2});
    let error = app.try_call("transceiver_tools", play.clone()).unwrap_err();
    assert!(error.contains(ALLOWED), "{error}");
    app.wait(0.3);
    assert!(!has_keyed(&radio) && app.look(|s| s.played_voice()).is_none());
    allow(&mut app);

    // Once.
    tool(&mut app, play.clone());
    wait_for(&mut app, "sent once", |a| {
        a.look(|s| s.played_voice()).is_none()
    });
    assert_eq!(times_keyed(&radio), 1);
    // Again and again, until a key is pressed.
    set(&mut app, &[(voice::REPEAT, "3 s"), (voice::ENDS, "S9")]);
    tool(&mut app, play.clone());
    wait_for(&mut app, "sent again", |_| times_keyed(&radio) == 3);
    wait_for(&mut app, "ended", |_| !radio.lock().unwrap().sends);
    wait_for(&mut app, "waits", |a| {
        a.look(|s| s.voice_message_words()).contains("again in")
    });
    assert!(!app.look(|s| s.key_ends_voice("a")));
    assert!(app.look(|s| s.played_voice()).is_none());
    // Until somebody answers.
    tool(&mut app, play);
    wait_for(&mut app, "waits", |a| {
        a.look(|s| s.voice_message_words()).contains("again in")
    });
    app.look(|s| s.set_transceiver(Some(7.105e6), None))
        .unwrap();
    wait_for(&mut app, "answered", |a| {
        a.look(|s| s.played_voice()).is_none()
    });
    assert_eq!(times_keyed(&radio), 4);

    tool(
        &mut app,
        json!({"action": "voice_name", "number": 2, "name": "CQ call"}),
    );
    assert_eq!(app.look(|s| s.voice_names()[1].clone()), "CQ call");
    tool(&mut app, json!({"action": "voice_delete", "number": 2}));
    app.wait(0.1);
    assert_eq!(tool(&mut app, json!({}))["voice"]["messages"], json!([]));
}

/// Without a transceiver a message goes the way of everything else that is sent.
#[gpui::test]
fn voice_messages_leave_without_a_transceiver(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let path = app.home.join("cq.wav");
    std::fs::write(&path, mcp::wav(&vec![[0.3, 0.3]; 24_000], 48_000)).unwrap();
    let take = json!({"action": "voice_take", "number": 1, "text": path.to_str().unwrap()});
    tool(&mut app, take);
    tool(&mut app, json!({"action": "voice_play", "number": 1}));
    assert!(app.look(|s| s.is_outgoing() || s.is_testing()));
    tool(&mut app, json!({"action": "stop"}));
    wait_for(&mut app, "stopped", |a| {
        !a.look(|s| s.is_outgoing() || s.is_testing())
    });
}

/// An IC-9700 that receives a station while `receives` is on.
fn icom(receives: Arc<Mutex<bool>>) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    let mut memory: BTreeMap<u8, Vec<u8>> = BTreeMap::from([
        (0, b"Q1ABC   IC97".to_vec()),
        (1, b"CQCQCQ  Q0RPT  BQ0RPT  G".to_vec()),
        (2, vec![0xff]),
    ]);
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer) = (Vec::new(), [0; 1024]);
            while let Ok(count @ 1..) = socket.read(&mut buffer) {
                rest.extend(&buffer[..count]);
                while let Some(end) = rest.iter().position(|b| *b == 0xfd) {
                    let frame: Vec<u8> = rest.drain(..=end).collect();
                    let start = frame.iter().rposition(|b| *b == 0xfe).unwrap() + 1;
                    let (to, command) = (frame[start], &frame[start + 2..frame.len() - 1]);
                    heard.lock().unwrap().push(command.to_vec());
                    let known = |more: &[u8]| [command, more].concat();
                    let answer = match command {
                        [0x03] => vec![0x03, 0, 0, 0x50, 0x45, 0x01],
                        [0x04] => vec![0x04, 0x17, 1],
                        [0x26, 0] => vec![0x26, 0, 0x17, 0, 1],
                        [0x1c, 0] => vec![0x1c, 0, 0],
                        [0x1f, what] => known(&memory[what]),
                        [0x1f, what, value @ ..] => {
                            memory.insert(*what, value.to_vec());
                            vec![0xfb]
                        }
                        [0x20, 2, 2] => known(&[u8::from(*receives.lock().unwrap()) << 6]),
                        [0x20, 0, 2] => known(b"\0\0Q2XYZ   HANDCQCQCQ  Q0RPT  GQ0RPT  B"),
                        [0x20, 1, 2] => known(b"Good evening        Q2XYZ   "),
                        [5, ..] => vec![0xfb],
                        _ => vec![0xfa],
                    };
                    let answer = [&[0xfe, 0xfe, 0xe0, to], &answer[..], &[0xfd]].concat();
                    if socket.write_all(&answer).is_err() {
                        break;
                    }
                }
            }
        }
    });
    (address, told)
}

#[gpui::test]
fn dstar_callsigns_are_read_set_and_heard(cx: &mut TestAppContext) {
    let receives = Arc::<Mutex<bool>>::default();
    let (address, told) = icom(receives.clone());
    let mut app = Running::start(cx, Device::Computer);
    let error = app.try_call("transceiver_tools", json!({"action": "dstar_read"}));
    assert!(error.is_err());
    connect(&mut app, "Icom IC-9700", &address);
    tool(&mut app, json!({"action": "dstar_read"}));
    wait_for(&mut app, "read", |a| {
        a.look(|s| s.text(dstar::FIELDS[3]) == "Q0RPT  G")
    });
    let state = tool(&mut app, json!({}))["dstar"].clone();
    assert_eq!(
        (&state["own"], &state["to"]),
        (&json!("Q1ABC/IC97"), &json!("CQCQCQ"))
    );

    // What is typed before the answer is there stays.
    let asked = || {
        let told = told.lock().unwrap();
        told.iter().filter(|t| **t == [0x1f, 2]).count()
    };
    let before = asked();
    app.look(|s| {
        s.read_dstar().unwrap();
        s.texts.insert(dstar::FIELDS[4], "Typed".into());
    });
    wait_for(&mut app, "asked again", |_| asked() > before);
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.1);
    }
    assert_eq!(app.look(|s| s.text(dstar::FIELDS[4]).to_string()), "Typed");

    tool(&mut app, json!({"action": "repeater_save", "name": "Hill"}));
    set(&mut app, &[(dstar::FIELDS[2], ""), (dstar::FIELDS[3], "")]);
    set(&mut app, &[(dstar::FIELDS[4], "Hello")]);
    tool(&mut app, json!({"action": "repeater_use", "name": "Hill"}));
    let route = [&[0x1f, 1][..], b"CQCQCQ  Q0RPT  BQ0RPT  G"].concat();
    let message = [&[0x1f, 2][..], b"Hello"].concat();
    wait_for(&mut app, "set", |_| {
        let told = told.lock().unwrap();
        told.contains(&route) && told.contains(&message)
    });
    set(&mut app, &[(dstar::FIELDS[4], "Größe")]);
    assert!(app.look(|s| s.write_dstar()).is_err());
    set(&mut app, &[(dstar::FIELDS[4], "")]);

    app.call("set", json!({"values": {dstar::LISTEN: true}}));
    *receives.lock().unwrap() = true;
    wait_for(&mut app, "heard", |a| {
        tool(a, json!({}))["dstar"]["heard"][0]["callsign"] == "Q2XYZ"
    });
    *receives.lock().unwrap() = false;
    wait_for(&mut app, "message", |a| {
        tool(a, json!({}))["dstar"]["heard"][0]["message"] == "Good evening"
    });
    tool(&mut app, json!({"action": "log_heard", "name": "Q2XYZ"}));
    assert!(app.look(|s| s.text(crate::tablet::quick_log::LINE).contains("Q2XYZ")));
    tool(
        &mut app,
        json!({"action": "repeater_delete", "name": "Hill"}),
    );
    assert!(app.look(|s| s.repeaters()).is_empty());
    // Nothing of this keys the radio.
    let told = told.lock().unwrap();
    assert!(!told.iter().any(|t| t.starts_with(&[0x1c, 0, 1])));
}

/// A made-up amplifier that understands the KPA500, and an antenna tuner in the same way.
fn amplifier() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            let (mut rest, mut buffer, mut operates) = (String::new(), [0; 1024], '0');
            while let Ok(count @ 1..) = socket.read(&mut buffer) {
                rest += &String::from_utf8_lossy(&buffer[..count]);
                while let Some(end) = rest.find(';') {
                    let command: String = rest.drain(..=end).collect();
                    heard.lock().unwrap().push(command.clone());
                    let answer = match command.as_str() {
                        "^OS;" => format!("^OS{operates};"),
                        "^OS1;" | "^OS0;" => {
                            operates = command.as_bytes()[3] as char;
                            continue;
                        }
                        "^WS;" => "^WS432 014;".into(),
                        "^TM;" => "^TM031;".into(),
                        "^VI;" => "^VI612 104;".into(),
                        "^FL;" => "^FL00;".into(),
                        "^BN;" => "^BN03;".into(),
                        // A tuner.
                        "AN;" => "AN1;".into(),
                        _ => continue,
                    };
                    if socket.write_all(answer.as_bytes()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    (address, told)
}

#[gpui::test]
fn an_amplifier_is_shown_and_switched(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    let (address, told) = amplifier();
    let slot = &beside::SLOTS[1];
    set(
        &mut app,
        &[(slot.model, "Elecraft KPA500"), (slot.address, &address)],
    );
    app.wait(0.2);
    assert!(told.lock().unwrap().is_empty());
    app.call(
        "set",
        json!({"values": {beside::SWITCH: true, beside::TELLS: true}}),
    );
    wait_for(&mut app, "shown", |a| {
        tool(a, json!({}))["devices"][1]["values"]["power"] == "432 W"
    });
    let has = |command: &str| told.lock().unwrap().iter().any(|t| t == command);
    wait_for(&mut app, "band", |_| has("^BN03;"));
    let act = |name: &str| json!({"action": "device", "number": 2, "name": name});
    tool(&mut app, act("operate"));
    wait_for(&mut app, "operates", |a| {
        tool(a, json!({}))["devices"][1]["values"]["operate"] == "Operate"
    });
    assert!(app.try_call("transceiver_tools", act("fly")).is_err());
    // The other band, as soon as the radio is there.
    app.look(|s| s.set_transceiver(Some(14.2e6), None)).unwrap();
    wait_for(&mut app, "next band", |_| has("^BN05;"));
    // Switched off, it is let go.
    app.call("set", json!({"values": {beside::SWITCH: false}}));
    wait_for(&mut app, "off", |a| {
        a.look(|s| s.device_beside(1).is_none())
    });

    // A tuner may key the radio by itself, so it needs the permission.
    let tuner = devices()
        .iter()
        .find(|d| d.id == "elecraft-kat500")
        .unwrap();
    let slot = &beside::SLOTS[0];
    set(
        &mut app,
        &[(slot.model, &tuner.title()), (slot.address, &address)],
    );
    app.call("set", json!({"values": {beside::SWITCH: true}}));
    wait_for(&mut app, "tuner", |a| {
        a.look(|s| s.device_beside(0).is_some())
    });
    let tune = json!({"action": "device", "number": 1, "name": "tune"});
    let error = app.try_call("transceiver_tools", tune).unwrap_err();
    assert!(error.contains(ALLOWED), "{error}");
    assert!(!has_keyed(&radio));
}

#[gpui::test]
fn an_sdr_at_the_if_shows_what_the_radio_hears(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx);
    set(
        &mut app,
        &[
            (if_output::MIDDLE, "8.83"),
            (if_output::OFFSETS, "LSB 1500"),
        ],
    );
    app.call("set", json!({"values": {if_output::SWITCH: true}}));
    let place = |app: &mut Running| app.look(|s| s.receiver().map(|r| r.frequency));
    wait_for(&mut app, "at the IF", |a| place(a) == Some(8.8315e6));
    let shown = |app: &mut Running| app.look(|s| s.receiver().map(|r| s.on_air(r)));
    assert_eq!(shown(&mut app), Some(7.1e6));
    // 3 kHz higher in the picture is 3 kHz higher at the radio, and the receiver goes back to the middle.
    app.look(|s| s.tune(8.8345e6));
    wait_for(&mut app, "tuned", |_| is(&radio, "FA", "00007103000"));
    wait_for(&mut app, "middle", |a| place(a) == Some(8.8315e6));
    assert_eq!(shown(&mut app), Some(7.103e6));
    // The other way round.
    app.call("set", json!({"values": {if_output::TURNED: true}}));
    app.wait(0.5);
    assert!(is(&radio, "FA", "00007103000"));
    app.look(|s| s.tune(8.8345e6));
    wait_for(&mut app, "turned", |_| is(&radio, "FA", "00007100000"));
    // The knob of the radio moves the picture, not the receiver.
    radio
        .lock()
        .unwrap()
        .memory
        .insert("FA", "00007090000".into());
    wait_for(&mut app, "knob", |a| shown(a) == Some(7.09e6));
    assert_eq!(place(&mut app), Some(8.8315e6));
    app.call("set", json!({"values": {if_output::SWITCH: false}}));
    app.wait(0.1);
    assert_eq!(shown(&mut app), Some(8.8315e6));
    assert!(!has_keyed(&radio));
}

#[gpui::test]
fn a_radio_file_is_written_and_tried(cx: &mut TestAppContext) {
    let (mut app, _radio) = start(cx);
    let state = tool(
        &mut app,
        json!({"action": "file_open", "name": "kenwood-ts-590s"}),
    );
    let text = state["files"]["text"].as_str().unwrap().to_string();
    assert!(text.contains("TS-590S") && state["files"]["problem"].is_null());
    // A question goes to the radio that is connected.
    let items = state["files"]["items"].as_array().unwrap().clone();
    assert!(items.contains(&json!("power")), "{items:?}");
    tool(&mut app, json!({"action": "file_try", "name": "power"}));
    wait_for(&mut app, "tried", |a| {
        let trial = tool(a, json!({}))["files"]["trial"]["answer"].clone();
        trial
            .as_str()
            .is_some_and(|t| t.contains("PC050") && t.contains("Understood"))
    });

    // A mistake is shown with its line, and is not saved.
    let wrong = format!("{text}\ncolour = \"red\"\n");
    let state = tool(&mut app, json!({"action": "file_text", "text": wrong}));
    assert!(state["files"]["problem"]["line"].is_number(), "{state}");
    assert!(app.look(|s| s.save_radio_file()).is_err());
    assert!(app.look(|s| s.own_radio_files()).is_empty());

    // A new one, line by line as a person types it.
    tool(&mut app, json!({"action": "file_open", "name": "my-radio"}));
    let line = app.look(|s| {
        s.tools
            .files
            .lines
            .iter()
            .position(|l| l.starts_with("name"))
    });
    app.look(|s| {
        s.choose_radio_line(line.unwrap());
        s.texts.insert(files::LINE, "name = \"Own 1\"".into());
    });
    app.wait(0.1);
    app.look(|s| s.add_radio_line());
    app.look(|s| s.delete_radio_line());
    tool(&mut app, json!({"action": "file_save"}));
    assert_eq!(app.look(|s| s.own_radio_files()), ["my-radio"]);
    set(&mut app, &[("Transceiver model", "Icom Own 1")]);
    tool(&mut app, json!({"action": "file_delete"}));
    assert!(app.look(|s| s.own_radio_files()).is_empty());
}

#[gpui::test]
fn radio_files_come_from_the_website(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    // Without a key in the app nothing is taken, and by itself nobody is asked.
    app.wait(1.0);
    assert_eq!(app.look(|s| s.web_words()), "Not looked yet");
    let text = "base = \"icom-modern\"\nmaker = \"Icom\"\nname = \"Web 1\"\naddress = 0x01\n";
    let sum = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let list = format!("perfect-sdr radios 7\n{sum}  icom-web-1.toml\n");
    let list: &'static str = Signer::new().sign(&list, b"perfect-sdr-update").leak();
    let (place, server) = web(vec![("200 OK", list), ("200 OK", text)]);
    app.look(|s| s.tools.web.test = Some((format!("{place}/"), || Signer::new().signers())));
    tool(&mut app, json!({"action": "files_from_web"}));
    wait_for(&mut app, "come", |a| {
        a.look(|s| s.web_words()).contains("icom-web-1")
    });
    server.join().unwrap();
    set(&mut app, &[("Transceiver model", "Icom Web 1")]);
    let folder = config::folder().unwrap().join("radios-from-web");
    assert!(folder.is_dir());
}

/// The page can be pressed anywhere, on every device.
#[gpui::test]
fn every_tool_can_be_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let (address, _) = kenwood();
        let mut own = TestAppContext::single();
        let mut app = Running::start(&mut own, device);
        connect(&mut app, "Kenwood TS-590S", &address);
        set(
            &mut app,
            &[
                ("Transceiver page", "Tools"),
                (sweep::FROM, "7.1"),
                (sweep::TO, "7.105"),
                (beside::SLOTS[1].model, "Elecraft KPA500"),
            ],
        );
        tool(
            &mut app,
            json!({"action": "file_open", "name": "kenwood-ts-590s"}),
        );
        tool(&mut app, json!({"action": "sweep"}));
        wait_for(&mut app, "sweep", |a| !a.look(|s| s.is_sweeping()));
        app.press(60, |s| {
            s.open_transceiver();
            s.set_option("Transceiver page", "Tools");
        });
        app.look(|s| s.stop_tools());
        own.quit();
    }
    let _ = cx;
}
