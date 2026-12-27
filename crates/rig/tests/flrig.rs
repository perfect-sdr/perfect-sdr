// SPDX-License-Identifier: MPL-2.0

//! The connection to flrig, tried with a small server that answers like it and notes what it is told.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Connection, Rig, Status};

const METHODS: &[&str] = &[
    "system.listMethods",
    "rig.get_xcvr",
    "rig.get_modes",
    "rig.get_mode",
    "rig.set_mode",
    "rig.get_vfo",
    "rig.set_vfo",
    "rig.get_vfoB",
    "rig.set_vfoB",
    "rig.get_split",
    "rig.set_split",
    "rig.get_ptt",
    "rig.set_ptt",
    "rig.get_smeter",
    "rig.get_pwrmeter",
    "rig.get_power",
    "rig.set_power",
    "rig.swap",
];

struct Radio {
    name: &'static str,
    a: String,
    b: String,
    mode: String,
    split: String,
    keyed: String,
    power: String,
    /// Method and value of everything that was changed.
    told: Vec<(String, String)>,
}

type Shared = Arc<Mutex<Radio>>;

fn text(value: &str) -> String {
    format!("<value>{value}</value>")
}

fn list(values: &[&str]) -> String {
    let all: String = values.iter().map(|v| text(v)).collect();
    format!("<value><array><data>{all}</data></array></value>")
}

/// The part of a call between these two marks.
fn between<'a>(call: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let (_, rest) = call.split_once(start)?;
    Some(rest.split_once(end)?.0)
}

fn answer(radio: &mut Radio, method: &str, value: &str) -> Option<String> {
    let read = |v: &str| Some(text(v));
    let place = match method {
        "system.listMethods" => return Some(list(METHODS)),
        "rig.get_modes" => return Some(list(&["LSB", "USB", "CW", "DATA-U"])),
        "rig.get_xcvr" => return read(radio.name),
        "rig.get_smeter" => return read("50"),
        "rig.get_pwrmeter" => return read("0"),
        "rig.get_vfo" => return read(&radio.a),
        "rig.get_vfoB" => return read(&radio.b),
        "rig.get_mode" => return read(&radio.mode),
        "rig.get_split" => return read(&radio.split),
        "rig.get_ptt" => return read(&radio.keyed),
        "rig.get_power" => return read(&radio.power),
        "rig.set_vfo" => &mut radio.a,
        "rig.set_vfoB" => &mut radio.b,
        "rig.set_mode" => &mut radio.mode,
        "rig.set_split" => &mut radio.split,
        "rig.set_ptt" => &mut radio.keyed,
        "rig.set_power" => &mut radio.power,
        "rig.swap" => {
            std::mem::swap(&mut radio.a, &mut radio.b);
            radio.told.push((method.into(), String::new()));
            return read("");
        }
        _ => return None,
    };
    *place = value.trim_end_matches(".0").into();
    radio.told.push((method.into(), value.into()));
    read("")
}

fn serve(name: &'static str) -> (Address, Shared) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = Address::Flrig(server.local_addr().unwrap().to_string());
    let radio = Arc::new(Mutex::new(Radio {
        name,
        a: "7100000".into(),
        b: "7150000".into(),
        mode: "LSB".into(),
        split: "0".into(),
        keyed: "0".into(),
        power: "50".into(),
        told: Vec::new(),
    }));
    let shared = radio.clone();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let (mut call, mut buffer) = (String::new(), [0; 1024]);
            while !call.contains("</methodCall>") {
                match stream.read(&mut buffer) {
                    Ok(count @ 1..) => call += &String::from_utf8_lossy(&buffer[..count]),
                    _ => break,
                }
            }
            let Some(method) = between(&call, "<methodName>", "</methodName>") else {
                continue;
            };
            // The value is between two marks for its type.
            let value = between(&call, "<value>", "</value>")
                .and_then(|v| between(v, ">", "<"))
                .unwrap_or_default();
            let body = match answer(&mut shared.lock().unwrap(), method, value) {
                Some(value) => format!("<params><param>{value}</param></params>"),
                None => format!("<fault>{}</fault>", text("unknown method")),
            };
            let body =
                format!("<?xml version=\"1.0\"?>\r\n<methodResponse>{body}</methodResponse>");
            let length = body.len();
            let _ = stream.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-length: {length}\r\n\r\n{body}")
                    .as_bytes(),
            );
        }
    });
    (address, radio)
}

#[track_caller]
fn wait(rig: &Rig, done: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let status = rig.status();
        if done(&status) {
            return status;
        }
        assert!(Instant::now() < end, "{status:?} {:?}", rig.take_rejected());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn was_told(radio: &Shared, method: &str) -> bool {
    radio.lock().unwrap().told.iter().any(|t| t.0 == method)
}

#[test]
fn a_radio_behind_flrig() {
    let (address, radio) = serve("IC-7300");
    let rig = Rig::connect(address);
    let status = wait(&rig, |s| s.settled && s.values.contains_key("b"));
    assert_eq!(status.connection, Connection::Connected);
    assert_eq!(status.name.as_deref(), Some("IC-7300"));
    assert_eq!(
        (status.frequency, status.values["b"]),
        (Some(7.1e6), 7.15e6)
    );
    assert_eq!(status.portrait.modes, ["LSB", "USB", "CW", "DATA-U"]);

    rig.set_frequency(14.074e6);
    rig.set_mode_named("DATA-U");
    rig.set("split", 1.0).unwrap();
    rig.set("power", 20.0).unwrap();
    wait(&rig, |s| {
        s.settled
            && s.frequency == Some(14.074e6)
            && s.mode.as_ref().is_some_and(|m| m.name == "DATA-U")
            && s.values.get("split") == Some(&1.0)
            && s.values.get("power") == Some(&20.0)
    });
    rig.set("swap", 1.0).unwrap();
    wait(&rig, |s| s.frequency == Some(7.15e6));

    // Nothing goes on the air before it is allowed.
    assert!(rig.key(true, true).is_err());
    assert!(!was_told(&radio, "rig.set_ptt"));
    rig.allow_sending(true);
    rig.key(true, true).unwrap();
    wait(&rig, |s| s.sending);
    drop(rig);
    let end = Instant::now() + Duration::from_secs(5);
    while radio.lock().unwrap().keyed != "0" {
        assert!(Instant::now() < end, "still keyed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn flrig_without_a_radio_says_so() {
    let (address, _) = serve("NONE");
    let status = wait(&Rig::connect(address), |s| {
        !matches!(s.connection, Connection::Connecting | Connection::Connected)
    });
    let words = format!("{:?}", status.connection);
    assert!(words.contains("no radio is connected"), "{words}");
}
