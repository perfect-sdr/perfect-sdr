// SPDX-License-Identifier: MPL-2.0

//! The connection to rigctld, tried with a server that behaves like that of Hamlib 4.5 and notes what it is told.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Connection, Mode, Rig, Status};

struct Radio {
    frequency: f64,
    mode: String,
    split: bool,
    other: f64,
    keyed: bool,
    power: f64,
    told: Vec<String>,
}

type Shared = Arc<Mutex<Radio>>;

/// Starts a server and returns its address. With `vfo` it wants to know which one is meant in every command.
fn serve(vfo: bool, meter: bool) -> (Address, Shared) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = Address::Rigctld(server.local_addr().unwrap().to_string());
    let radio = Arc::new(Mutex::new(Radio {
        frequency: 7_100_000.0,
        mode: "LSB".into(),
        split: false,
        other: 7_150_000.0,
        keyed: false,
        power: 1.0,
        told: Vec::new(),
    }));
    let shared = radio.clone();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let Ok(line) = line else { break };
                let mut radio = shared.lock().unwrap();
                radio.told.push(line.clone());
                let mut words: Vec<&str> = line.split(' ').collect();
                if vfo && words[0] != "\\chk_vfo" {
                    assert_eq!(words.remove(1), "currVFO", "{line}");
                }
                let answer = match words.as_slice() {
                    ["\\chk_vfo"] => format!("{}\n", u8::from(vfo)),
                    ["f"] => format!("{}\n", radio.frequency),
                    ["m"] => format!("{}\n2400\n", radio.mode),
                    ["l", "STRENGTH"] if meter => "-12\n".into(),
                    // The lists as version 4.5.5 gives them, only shorter.
                    ["l", "?"] => "RFPOWER SWR STRENGTH \n".into(),
                    ["L", "?"] => "RFPOWER \nRPRT 0\n".into(),
                    ["U", "?"] => "NB VOX \nRPRT 0\n".into(),
                    ["G", "?"] => "CPY TUNE \nRPRT 0\n".into(),
                    ["M", "?"] => "AM CW USB LSB PKTUSB \nRPRT 0\n".into(),
                    ["s"] => format!("{}\nVFOB\n", u8::from(radio.split)),
                    ["S", on, _] => {
                        radio.split = *on == "1";
                        "RPRT 0\n".into()
                    }
                    ["i"] => format!("{}\n", radio.other),
                    ["I", hz] => {
                        radio.other = hz.parse().unwrap();
                        "RPRT 0\n".into()
                    }
                    ["l", "RFPOWER"] => format!("{:.6}\n", radio.power),
                    ["L", "RFPOWER", value] => {
                        radio.power = value.parse().unwrap();
                        "RPRT 0\n".into()
                    }
                    ["l", "SWR"] => "1.500000\n".into(),
                    ["t"] => format!("{}\n", u8::from(radio.keyed)),
                    // Like most, it does not know the data socket.
                    ["T", on @ ("0" | "1")] => {
                        radio.keyed = *on == "1";
                        "RPRT 0\n".into()
                    }
                    ["b", ..] | ["\\stop_morse"] | ["U", ..] | ["G", ..] => "RPRT 0\n".into(),
                    ["F", hz] if hz.parse::<f64>().unwrap() < 60e6 => {
                        // This one only tunes in steps of 10 Hz.
                        radio.frequency = (hz.parse::<f64>().unwrap() / 10.0).round() * 10.0;
                        "RPRT 0\n".into()
                    }
                    ["M", mode, "-1"] => {
                        radio.mode = mode.to_string();
                        "RPRT 0\n".into()
                    }
                    _ => "RPRT -1\n".into(),
                };
                drop(radio);
                if stream.write_all(answer.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    (address, radio)
}

fn wait(rig: &Rig, wanted: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let status = rig.status();
        if wanted(&status) {
            return status;
        }
        assert!(Instant::now() < end, "still {status:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn reads_and_sets() {
    for vfo in [false, true] {
        let (address, radio) = serve(vfo, true);
        let rig = Rig::connect(address);
        let status = wait(&rig, |s| s.settled);
        assert_eq!(status.connection, Connection::Connected);
        assert_eq!(status.frequency, Some(7.1e6));
        assert_eq!(status.mode.unwrap().like, Some(Mode::Lsb));
        assert_eq!(status.level, Some(-12.0));

        rig.set_frequency(14_074_004.0);
        rig.set_mode(Mode::Usb);
        assert!(!rig.status().settled);
        let status = wait(&rig, |s| s.settled);
        assert_eq!(status.frequency, Some(14_074_000.0));
        assert_eq!(status.mode.unwrap().name, "USB");
        assert_eq!(rig.take_rejected(), None);

        // Somebody turns the knob, and data modes sound like the usual ones.
        radio.lock().unwrap().frequency = 14_076_500.0;
        radio.lock().unwrap().mode = "PKTUSB".into();
        let status = wait(&rig, |s| s.frequency == Some(14_076_500.0));
        let status = match status.mode.as_ref().unwrap().name.as_str() {
            "PKTUSB" => status,
            _ => wait(&rig, |s| s.mode.as_ref().unwrap().name == "PKTUSB"),
        };
        assert_eq!(status.mode.unwrap().like, Some(Mode::Usb));

        rig.set_frequency(145e6);
        wait(&rig, |s| s.settled);
        assert!(rig.take_rejected().unwrap().contains("145 MHz"));
        assert_eq!(rig.status().connection, Connection::Connected);
    }
}

/// Whether a command makes the radio transmit.
fn sends(line: &str) -> bool {
    let line = line.replace(" currVFO", "");
    ["T 1", "T 2", "T 3", "b", "w", "W", "G TUNE", "U VOX 1"]
        .iter()
        .any(|s| line.starts_with(s) && line != "\\chk_vfo")
}

#[test]
fn is_never_told_to_transmit_without_being_allowed_to() {
    let (address, radio) = serve(false, false);
    let rig = Rig::connect(address);
    wait(&rig, |s| s.settled);
    for mode in [Mode::Lsb, Mode::Cw, Mode::Am, Mode::Fm, Mode::Wfm] {
        rig.set_mode(mode);
        rig.set_frequency(7e6);
        wait(&rig, |s| s.settled);
    }
    assert!(rig.key(true, false).is_err());
    assert!(rig.send_morse("CQ").is_err());
    rig.set("tune", 1.0).unwrap();
    wait(&rig, |s| s.settled);
    assert!(rig.take_rejected().unwrap().contains("not switched on"));
    rig.set("vox", 1.0).unwrap();
    wait(&rig, |s| s.settled);
    assert!(rig.raw("w TX;").recv().unwrap().is_err());
    assert_eq!(rig.raw("l SWR").recv().unwrap().unwrap(), "1.500000");
    rig.close();
    let told = &radio.lock().unwrap().told;
    assert!(!told.iter().any(|l| sends(l)), "{told:?}");
    // Without a meter it is asked for only once in a while.
    assert_eq!(told.iter().filter(|l| *l == "l STRENGTH").count(), 1);
}

#[test]
fn does_everything_hamlib_offers() {
    for vfo in [false, true] {
        let (address, radio) = serve(vfo, true);
        let rig = Rig::connect(address);
        let status = wait(&rig, |s| s.values.contains_key("power"));
        assert_eq!(status.values["power"], 100.0);
        assert!(!status.values.contains_key("swr"), "while it receives");
        let names: Vec<&str> = status
            .portrait
            .controls
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["b", "split", "swr", "power", "nb", "vox", "equal", "tune"]
        );
        rig.set("split", 1.0).unwrap();
        rig.set("b", 7_200_000.0).unwrap();
        rig.set("power", 25.0).unwrap();
        wait(&rig, |s| s.settled);
        assert!(rig.set("power", 101.0).is_err() && rig.set("af", 1.0).is_err());
        rig.set_mode_named("USB-D");
        wait(&rig, |s| {
            s.settled && s.mode.as_ref().unwrap().name == "PKTUSB"
        });

        rig.allow_sending(true);
        rig.key(true, true).unwrap();
        let status = wait(&rig, |s| s.keyed && s.values.contains_key("swr"));
        assert!(status.sending);
        rig.key(false, false).unwrap();
        wait(&rig, |s| !s.sending);
        rig.send_morse("cq de ta1abc").unwrap();
        wait(&rig, |s| s.morse_left == 0 && s.settled);
        rig.close();
        let radio = radio.lock().unwrap();
        assert!(radio.split && !radio.keyed);
        assert_eq!((radio.other, radio.power), (7_200_000.0, 0.25));
        let word = if vfo { "b currVFO" } else { "b" };
        assert!(radio.told.contains(&format!("{word} CQ DE TA1ABC")));
    }
}

#[test]
fn tells_what_is_wrong() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let rig = Rig::connect(Address::Rigctld(format!("127.0.0.1:{port}")));
    let status = wait(&rig, |s| s.connection != Connection::Connecting);
    assert!(matches!(status.connection, Connection::Retrying(r) if r.contains("does not run")));
    // Nothing waits for a radio that comes back one day.
    rig.set_frequency(7e6);
    assert_eq!(rig.status().frequency, None);

    let rig = Rig::connect(Address::Rigctld("not an address".into()));
    let status = wait(&rig, |s| s.connection != Connection::Connecting);
    assert!(matches!(status.connection, Connection::Refused(_)));
}
