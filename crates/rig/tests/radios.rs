// SPDX-License-Identifier: MPL-2.0

//! A made-up radio of each family, behind a serial port that is offered on the network. Nothing here is a real radio.

#[path = "radios/others.rs"]
mod others;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{
    Address, Connection, Definition, Keying, Kind, Line, Mode, Place, Protocol, Rig, Status,
    definition, definitions,
};

/// What a radio answers to a piece of what it was sent. Takes away what it has understood.
type Brain = Box<dyn FnMut(&mut Vec<u8>) -> Vec<u8> + Send>;
type Told = Arc<Mutex<Vec<Vec<u8>>>>;

/// Puts a radio behind a TCP port.
fn serve(id: &str, mut brain: Brain) -> Address {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = server.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream: TcpStream = stream.unwrap();
            let (mut heard, mut buffer) = (Vec::new(), [0; 1024]);
            while let Ok(count @ 1..) = stream.read(&mut buffer) {
                heard.extend(&buffer[..count]);
                let answer = brain(&mut heard);
                if stream.write_all(&answer).is_err() {
                    break;
                }
            }
        }
    });
    at(id, &host)
}

fn at(id: &str, host: &str) -> Address {
    Address::Radio {
        radio: definition(id).unwrap(),
        place: Place::Network {
            host: host.into(),
            user: String::new(),
            password: String::new(),
        },
        civ: None,
    }
}

/// A radio with commands of letters. It knows the commands in `memory`, each with its value at the beginning, and
/// what they are followed by in an answer.
fn letters(memory: &[(&str, &str)], silent: &'static [&'static str]) -> (Brain, Told) {
    let mut memory: BTreeMap<String, String> = memory
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let told = Told::default();
    let shared = told.clone();
    let brain = move |heard: &mut Vec<u8>| {
        let mut out = Vec::new();
        while let Some(end) = heard.iter().position(|b| *b == b';') {
            let command: Vec<u8> = heard.drain(..=end).collect();
            shared.lock().unwrap().push(command.clone());
            let command = String::from_utf8(command).unwrap();
            let command = command.trim_end_matches(';');
            if let Some(value) = memory.get(command) {
                out.extend(format!("{command}{value};").bytes());
                continue;
            }
            // The longest name it begins with.
            let known = memory
                .keys()
                .rev()
                .filter(|k| command.starts_with(k.as_str()))
                .max_by_key(|k| k.len())
                .cloned();
            match (known, command) {
                (_, "TX" | "TX0" | "TX1" | "RX") if memory.contains_key("IF") => {
                    let value = memory.get_mut("IF").unwrap();
                    value.replace_range(26..27, if command == "RX" { "0" } else { "1" });
                }
                (_, "TX" | "RX") if memory.contains_key("TQ") => {
                    memory.insert("TQ".into(), u8::from(command == "TX").to_string());
                }
                (Some(name), _) => {
                    memory.insert(name.clone(), command[name.len()..].into());
                }
                _ if silent.iter().any(|s| command.starts_with(s)) => {}
                _ => out.extend(b"?;"),
            }
        }
        out
    };
    (Box::new(brain), told)
}

fn wait(rig: &Rig, wanted: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let status = rig.status();
        if wanted(&status) {
            return status;
        }
        assert!(Instant::now() < end, "still {status:?}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn has(told: &Told, command: &[u8]) -> bool {
    told.lock().unwrap().iter().any(|t| t == command)
}

/// Waits for what the app says at the end: a slow computer reads it a little after the connection was closed.
#[track_caller]
fn ends_with(told: &Told, wanted: impl Fn(&[Vec<u8>]) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !wanted(&told.lock().unwrap()) {
        let last = told.lock().unwrap().last().cloned();
        assert!(Instant::now() < end, "the last command was {last:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What every radio must be able to do. Ends connected and allowed to transmit.
fn usual_things(rig: &Rig) {
    let status = wait(rig, |s| s.settled);
    assert_eq!(status.connection, Connection::Connected);
    assert_eq!(status.frequency, Some(7.1e6));
    assert_eq!(status.mode.unwrap().like, Some(Mode::Lsb));
    rig.set_frequency(14_250_000.0);
    rig.set_mode(Mode::Usb);
    let status = wait(rig, |s| s.settled);
    assert_eq!(status.frequency, Some(14.25e6));
    assert_eq!(status.mode.unwrap().like, Some(Mode::Usb));
    assert_eq!(rig.take_rejected(), None);
    assert!(
        rig.key(true, false).is_err(),
        "keyed without being allowed to"
    );
    assert!(!rig.status().sending);
    rig.allow_sending(true);
    rig.key(true, false).unwrap();
    wait(rig, |s| s.sending);
    rig.key(false, false).unwrap();
    wait(rig, |s| !s.sending);
}

const KENWOOD: &[(&str, &str)] = &[
    ("FA", "00007100000"),
    ("FB", "00007150000"),
    ("MD", "1"),
    ("DA", "0"),
    ("IF", "00007100000     +00000000000010000000 "),
    ("FT", "0"),
    ("FR", "0"),
    ("SM0", "0015"),
    ("RM", "10006"),
    ("AG0", "128"),
    ("PC", "050"),
    ("NB", "0"),
    ("KS", "020"),
    ("GC", "1"),
    ("BU", "05"),
];

#[test]
fn a_kenwood() {
    let mut memory = KENWOOD.to_vec();
    memory.push(("ID", "021"));
    // It only has room for the first part of a text after a while.
    let (mut brain, told) = letters(&memory, &["KY", "BU", "VV", "PL"]);
    let mut asked = 0;
    let busy: Brain = Box::new(move |heard| {
        if heard.starts_with(b"KY;") {
            heard.drain(..3);
            asked += 1;
            let answer: &[u8] = if asked % 2 == 1 { b"KY1;" } else { b"KY0;" };
            return [answer, &brain(heard)].concat();
        }
        brain(heard)
    });
    // The one for the whole family finds out which model it is.
    let rig = Rig::connect(serve("kenwood", busy));
    usual_things(&rig);
    let status = wait(&rig, |s| {
        s.values.contains_key("af") && s.values.contains_key("nb")
    });
    assert_eq!(status.name.as_deref(), Some("TS-590S"));
    assert_eq!(status.values["power"], 50.0);
    assert!((status.values["af"] - 50.0).abs() < 0.5);
    // Not known to this radio, so without a value.
    assert!(!status.values.contains_key("rf"));

    rig.set("split", 1.0).unwrap();
    rig.set("b", 14_260_000.0).unwrap();
    rig.set("agc", 2.0).unwrap();
    rig.set("band", 4.0).unwrap();
    wait(&rig, |s| s.settled && s.values.get("split") == Some(&1.0));
    assert!(has(&told, b"FB00014260000;") && has(&told, b"GC2;") && has(&told, b"BU04;"));

    // Data modes need two commands, and the sound comes from the computer.
    rig.set_mode_named("USB-D");
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.mode.unwrap().name, "USB-D");
    rig.key(true, true).unwrap();
    let status = wait(&rig, |s| s.sending && s.values.contains_key("swr"));
    assert_eq!(status.values["swr"], 1.5);
    assert_eq!(status.values["power_out"], 50.0);
    assert!(has(&told, b"TX1;"));
    rig.key(false, false).unwrap();
    wait(&rig, |s| !s.sending);

    rig.send_morse("CQ CQ CQ DE Q0TEST Q0TEST PSE K; TX;")
        .unwrap();
    wait(&rig, |s| s.morse_left == 0);
    let sent: String = told
        .lock()
        .unwrap()
        .iter()
        .filter(|t| t.starts_with(b"KY ") && t.len() == 28)
        .map(|t| String::from_utf8_lossy(&t[3..27]).into_owned())
        .collect();
    // Nothing in a text can end the command early.
    assert_eq!(
        sent.split_whitespace().collect::<Vec<_>>().join(" "),
        "CQ CQ CQ DE Q0TEST Q0TEST PSE K TX"
    );

    assert_eq!(rig.raw("FA").recv().unwrap(), Ok("FA00014250000;".into()));
    assert_eq!(rig.raw("ZZ;").recv().unwrap(), Ok("?;".into()));
    rig.allow_sending(false);
    for command in ["TX;", "tx1", "FA;TX;", " TX", "KY HELLO;", "AC111;"] {
        assert!(rig.raw(command).recv().unwrap().is_err(), "{command}");
    }
}

#[test]
fn an_elecraft() {
    let (brain, told) = letters(
        &[
            ("FA", "00007100000"),
            ("FB", "00007150000"),
            ("MD", "1"),
            ("TQ", "0"),
            ("FT", "0"),
            ("SM", "0013"),
            ("SW", "015"),
            ("BW", "0270"),
            ("RO", "+0000"),
        ],
        &["K31", "KY", "SWT"],
    );
    let rig = Rig::connect(serve("elecraft-k3", brain));
    usual_things(&rig);
    let status = wait(&rig, |s| {
        s.values.contains_key("width") && s.values.contains_key("rit_offset")
    });
    assert_eq!((status.level, status.values["width"]), (Some(20.0), 2700.0));
    rig.set("rit_offset", -120.0).unwrap();
    rig.set("swap", 1.0).unwrap();
    wait(&rig, |s| {
        s.settled && s.values.get("rit_offset") == Some(&-120.0)
    });
    assert!(has(&told, b"RO-0120;") && has(&told, b"SWT11;") && has(&told, b"K31;"));
}

const YAESU: &[(&str, &str)] = &[
    ("FA", "007100000"),
    ("FB", "007150000"),
    ("MD0", "1"),
    ("TX", "0"),
    ("ST", "0"),
    ("SM0", "130"),
    ("RM5", "205000"),
    ("RM6", "050000"),
    ("AC", "000"),
    ("GT0", "6"),
    ("IS0", "0+0000"),
];

#[test]
fn a_newer_yaesu() {
    let mut memory = YAESU.to_vec();
    memory.push(("ID", "0761"));
    let (brain, told) = letters(&memory, &["SV", "AB"]);
    let rig = Rig::connect(serve("yaesu", brain));
    usual_things(&rig);
    let status = wait(&rig, |s| {
        s.values.contains_key("shift") && s.values.contains_key("agc")
    });
    assert_eq!(status.name.as_deref(), Some("FTDX10"));
    // Three different answers mean automatic.
    assert_eq!(status.values["agc"], 4.0);
    rig.set("shift", -400.0).unwrap();
    rig.set("split", 1.0).unwrap();
    wait(&rig, |s| s.settled);
    assert!(has(&told, b"IS00-0400;") && has(&told, b"ST1;"));
    rig.key(true, true).unwrap();
    let status = wait(&rig, |s| s.values.contains_key("swr"));
    assert_eq!(
        (status.values["power_out"], status.values["swr"]),
        (100.0, 1.5)
    );
    rig.close();
    ends_with(&told, |t| {
        let last = t.iter().rfind(|t| t.starts_with(b"TX") && t.len() == 4);
        last.is_some_and(|l| l == b"TX0;")
    });
}

/// Answers like an FT-857, a byte that means nothing after every command included.
fn five_bytes() -> (Brain, Told) {
    let told = Told::default();
    let shared = told.clone();
    let (mut frequency, mut mode, mut keyed) = (vec![0x00, 0x71, 0x00, 0x00], 0u8, false);
    let brain = move |heard: &mut Vec<u8>| {
        let mut out = Vec::new();
        while heard.len() >= 5 {
            let command: Vec<u8> = heard.drain(..5).collect();
            shared.lock().unwrap().push(command.clone());
            match command[4] {
                0x03 => {
                    out.extend(&frequency);
                    out.push(mode);
                }
                0xe7 => out.push(0x89),
                0xf7 => out.push(if keyed { 0x0f } else { 0xff }),
                other => {
                    match other {
                        0x01 => frequency = command[..4].to_vec(),
                        0x07 => mode = command[0],
                        0x08 => keyed = true,
                        0x88 => keyed = false,
                        _ => {}
                    }
                    out.push(0);
                }
            }
        }
        out
    };
    (Box::new(brain), told)
}

#[test]
fn an_older_yaesu() {
    let (brain, told) = five_bytes();
    let rig = Rig::connect(serve("yaesu-ft-857", brain));
    usual_things(&rig);
    assert_eq!(wait(&rig, |s| s.level.is_some()).level, Some(0.0));
    assert!(has(&told, &[0x01, 0x42, 0x50, 0x00, 0x01]));
    // It does not tell, so what was set last counts.
    rig.set("split", 1.0).unwrap();
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.values["split"], 1.0);
    rig.allow_sending(false);
    assert!(rig.raw("00 00 00 00 08").recv().unwrap().is_err());
    assert!(rig.raw("00 00 08").recv().unwrap().is_err());
    assert_eq!(rig.raw("00 00 00 00 E7").recv().unwrap(), Ok("89".into()));
}

/// How a number stands in the records of an older Yaesu.
#[derive(Clone, Copy)]
enum Digits {
    /// Plain bytes, the first one first, which count in steps of so many Hz.
    Plain(usize, f64),
    /// Two decimal digits in a byte, the first ones first, in Hz.
    First,
    /// The last ones first, in steps of 10 Hz.
    Last,
}

/// What the manual of an older Yaesu says about its state, which it sends as one long record.
#[derive(Clone)]
struct Records {
    /// The question for the record, how long that is, and where the frequency and the mode of VFO A are.
    state: ([u8; 5], usize, usize, usize),
    digits: Digits,
    /// The code of USB in the record.
    usb: u8,
    lsb: u8,
    /// The question for the flags, how many there are, and the byte and the bit of the key.
    flags: ([u8; 5], usize, usize, u8),
    /// The numbers of the commands for the frequency and the mode.
    sets: (u8, u8),
    /// It repeats every command and waits for this one.
    confirm: bool,
}

/// None for one that has no such record.
fn records(id: &str) -> Option<Records> {
    const ALL: [u8; 5] = [0, 0, 0, 0, 0x10];
    const FLAGS: [u8; 5] = [0, 0, 0, 0, 0xfa];
    const MORE_FLAGS: [u8; 5] = [0, 0, 0, 1, 0xfa];
    let now = [0, 0, 0, 2, 0x10];
    let both = [0, 0, 0, 3, 0x10];
    let usual = Records {
        state: (now, 19, 2, 7),
        digits: Digits::Plain(3, 10.0),
        usb: 1,
        lsb: 0,
        flags: (FLAGS, 5, 2, 7),
        sets: (0x0a, 0x0c),
        confirm: false,
    };
    Some(match id.strip_prefix("yaesu-").unwrap_or(id) {
        "ft-840" | "ft-600" | "ft-890" | "ft-900" => usual,
        "ft-990" => Records {
            state: (now, 16, 1, 7),
            flags: (FLAGS, 5, 0, 7),
            ..usual
        },
        "ft-1000d" => Records {
            state: (ALL, 1636, 21, 27),
            flags: (FLAGS, 5, 0, 7),
            ..usual
        },
        "ft-1000mp" | "ft-1000mp-mark-v" | "ft-1000mp-mark-v-field" => Records {
            state: (both, 32, 1, 7),
            digits: Digits::Plain(4, 0.625),
            flags: (MORE_FLAGS, 6, 0, 7),
            ..usual
        },
        "ft-920" => Records {
            state: (both, 28, 1, 7),
            digits: Digits::Plain(4, 10.0),
            usb: 0x40,
            flags: (MORE_FLAGS, 8, 0, 7),
            ..usual
        },
        "ft-100" | "ft-100d" => Records {
            state: (ALL, 16, 1, 5),
            digits: Digits::Plain(4, 1.25),
            flags: (MORE_FLAGS, 8, 0, 7),
            ..usual
        },
        "ft-747gx" | "heathkit-sb-1400" => Records {
            state: (ALL, 345, 2, 24),
            digits: Digits::First,
            usb: 0x08,
            lsb: 0x10,
            flags: (ALL, 345, 0, 5),
            ..usual
        },
        "ft-757gxii" => Records {
            state: (ALL, 75, 5, 9),
            digits: Digits::Last,
            flags: (ALL, 75, 0, 5),
            ..usual
        },
        "ft-767gx" => Records {
            state: ([0, 0, 0, 0, 1], 86, 81, 79),
            digits: Digits::Last,
            flags: ([0, 0, 0, 0, 1], 86, 85, 0),
            sets: (0x08, 0x0a),
            confirm: true,
            ..usual
        },
        "ft-980" => Records {
            state: ([0; 5], 148, 143, 142),
            digits: Digits::Last,
            flags: ([0; 5], 148, 147, 0),
            sets: (0x08, 0x0a),
            confirm: true,
            ..usual
        },
        _ => return None,
    })
}

fn two_digits(number: u64) -> u8 {
    ((number / 10 % 10) << 4 | (number % 10)) as u8
}

/// An older Yaesu on 7.1 MHz with this record.
fn with_records(radio: Records) -> (Brain, Told) {
    let told = Told::default();
    let shared = told.clone();
    let write = move |state: &mut Vec<u8>, hz: f64| {
        let bytes: Vec<u8> = match radio.digits {
            Digits::Plain(width, step) => ((hz / step) as u64).to_be_bytes()[8 - width..].to_vec(),
            Digits::First => (0..4)
                .rev()
                .map(|i| two_digits(hz as u64 / 100u64.pow(i)))
                .collect(),
            Digits::Last => (0..4)
                .map(|i| two_digits(hz as u64 / 10 / 100u64.pow(i)))
                .collect(),
        };
        state.splice(radio.state.2..radio.state.2 + bytes.len(), bytes);
    };
    let mut state = vec![0; radio.state.1];
    let mut flags = vec![0; radio.flags.1];
    write(&mut state, 7_100_000.0);
    state[radio.state.3] = radio.lsb;
    let mut waits: Option<Vec<u8>> = None;
    let brain = move |heard: &mut Vec<u8>| {
        let mut out = Vec::new();
        while heard.len() >= 5 {
            let mut command: Vec<u8> = heard.drain(..5).collect();
            if radio.confirm {
                if command != [0, 0, 0, 0, 0x0b] {
                    out.extend(&command);
                    waits = Some(command);
                    continue;
                }
                command = waits.take().expect("nothing to confirm");
            }
            shared.lock().unwrap().push(command.clone());
            let same = radio.state.0 == radio.flags.0;
            if command == radio.state.0 {
                out.extend(&state);
            } else if command == radio.flags.0 {
                out.extend(&flags);
            } else if command[4] == 0xf7 {
                // As many bytes as there may be. Only one of them counts.
                out.extend(vec![
                    120;
                    if radio.state.1 == 16 && radio.usb == 1 {
                        9
                    } else {
                        5
                    }
                ]);
            } else if command[4] == radio.sets.0 {
                let digits = command[..4].iter().rev();
                let tens = digits.fold(0, |n, b| {
                    n * 100 + u64::from(b >> 4) * 10 + u64::from(b & 15)
                });
                write(&mut state, tens as f64 * 10.0);
            } else if command[4] == radio.sets.1 {
                state[radio.state.3] = if command[3] & 15 == 1 {
                    radio.usb
                } else {
                    radio.lsb
                };
            } else if command[4] == 0x0f {
                let place = if same { &mut state } else { &mut flags };
                place[radio.flags.2] = command[3] << radio.flags.3;
            }
            if radio.confirm && command != radio.state.0 {
                // How much of its state follows depends on the command.
                out.extend(&state[state.len() - 5..]);
            }
        }
        out
    };
    (Box::new(brain), told)
}

#[test]
fn older_yaesus_send_long_records() {
    let connect = |id: &str| {
        let (brain, told) = with_records(records(id).unwrap());
        (Rig::connect(serve(id, brain)), told)
    };
    std::thread::scope(|scope| {
        for id in [
            "yaesu-ft-840",
            "yaesu-ft-990",
            "yaesu-ft-1000mp",
            "yaesu-ft-100",
            "yaesu-ft-747gx",
        ] {
            scope.spawn(move || {
                let (rig, told) = connect(id);
                usual_things(&rig);
                // The example in the manuals.
                assert!(has(&told, &[0x00, 0x50, 0x42, 0x01, 0x0a]), "{id}");
                assert!(
                    has(&told, &[0, 0, 0, 1, 0x0f]) && has(&told, &[0, 0, 0, 0, 0x0f]),
                    "{id}"
                );
                rig.set("split", 1.0).unwrap();
                wait(&rig, |_| has(&told, &[0, 0, 0, 1, 1]));
                rig.allow_sending(false);
                assert!(rig.raw("00 00 00 01 0F").recv().unwrap().is_err(), "{id}");
            });
        }
    });

    // Three and a half kHz up, as the manual of the FT-1000MP writes it.
    let (rig, told) = connect("yaesu-ft-1000mp");
    wait(&rig, |s| s.settled);
    rig.set("rit_offset", 3500.0).unwrap();
    wait(&rig, |_| has(&told, &[0x50, 0x03, 0x00, 0x01, 0x09]));
    rig.set("rit_offset", -120.0).unwrap();
    wait(&rig, |_| has(&told, &[0x12, 0x00, 0xff, 0x01, 0x09]));
}

#[test]
fn older_yaesus_that_repeat_a_command() {
    let (brain, told) = with_records(records("yaesu-ft-767gx").unwrap());
    let rig = Rig::connect(serve("yaesu-ft-767gx", brain));
    wait(&rig, |s| s.settled && s.frequency == Some(7.1e6));
    rig.set_frequency(14_250_000.0);
    rig.set_mode(Mode::Usb);
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.frequency, Some(14.25e6));
    assert_eq!(status.mode.unwrap().like, Some(Mode::Usb));
    assert!(has(&told, &[0x00, 0x50, 0x42, 0x01, 0x08]));
    assert!(has(&told, &[0, 0, 0, 0x11, 0x0a]));
    // It only has a command that turns this round.
    rig.set("split", 1.0).unwrap();
    wait(&rig, |_| has(&told, &[0, 0, 0, 0x30, 0x0a]));
    assert!(!rig.status().portrait.keys);
    rig.close();
    ends_with(&told, |t| t.last().is_some_and(|l| *l == [0, 0, 0, 1, 0]));
}

/// The answer to the last command is still on its way when the app says goodbye.
#[test]
fn an_older_yaesu_that_answers_late_hears_the_goodbye() {
    let (mut brain, told) = with_records(records("yaesu-ft-767gx").unwrap());
    let late = move |heard: &mut Vec<u8>| {
        // It repeats a command at once, but takes its time to tell its state.
        let does_it = heard.ends_with(&[0, 0, 0, 0, 0x0b]);
        let answer = brain(heard);
        if does_it {
            std::thread::sleep(Duration::from_millis(80));
        }
        answer
    };
    let rig = Rig::connect(serve("yaesu-ft-767gx", Box::new(late)));
    wait(&rig, |s| s.settled && s.frequency == Some(7.1e6));
    rig.set("split", 1.0).unwrap();
    wait(&rig, |_| has(&told, &[0, 0, 0, 0x30, 0x0a]));
    rig.close();
    ends_with(&told, |t| t.last().is_some_and(|l| *l == [0, 0, 0, 1, 0]));
}

#[test]
fn an_ft_736() {
    let told = Told::default();
    let shared = told.clone();
    let brain: Brain = Box::new(move |heard| {
        let mut out = Vec::new();
        while heard.len() >= 5 {
            let command: Vec<u8> = heard.drain(..5).collect();
            match command[4] {
                0xe7 => out.extend([0x80, 0x80, 0x80, 0x80, 0xe7]),
                0xf7 => out.extend([0xad, 0xad, 0xad, 0xad, 0xf7]),
                _ => {}
            }
            shared.lock().unwrap().push(command);
        }
        out
    });
    let rig = Rig::connect(serve("yaesu-ft-736r", brain));
    let status = wait(&rig, |s| {
        s.connection == Connection::Connected && s.level.is_some()
    });
    // It does not say where it is.
    assert_eq!((status.frequency, status.level), (None, Some(60.0)));
    rig.set_frequency(1_295_000_000.0);
    let status = wait(&rig, |s| s.settled && s.frequency.is_some());
    assert_eq!(status.frequency, Some(1.295e9));
    assert!(has(&told, &[0xc9, 0x50, 0, 0, 1]));
    assert_eq!(told.lock().unwrap()[0], [0, 0, 0, 0, 0]);
}

/// Answers like an Icom or a Xiegu at this address, with its own commands coming back first as on a real bus.
fn civ(address: u8, memory: &[(&[u8], &[u8])]) -> (Brain, Told) {
    let mut memory: BTreeMap<Vec<u8>, Vec<u8>> = memory
        .iter()
        .map(|(k, v)| (k.to_vec(), v.to_vec()))
        .collect();
    let told = Told::default();
    let shared = told.clone();
    let brain = move |heard: &mut Vec<u8>| {
        let mut out = Vec::new();
        while let Some(end) = heard.iter().position(|b| *b == 0xfd) {
            let frame: Vec<u8> = heard.drain(..=end).collect();
            out.extend(&frame);
            let [0xfe, 0xfe, to, from, command @ .., 0xfd] = frame.as_slice() else {
                panic!("{frame:x?}");
            };
            if *to != address {
                continue;
            }
            shared.lock().unwrap().push(command.to_vec());
            let answer = if let Some(value) = memory.get(command) {
                [command, value.as_slice()].concat()
            } else {
                // Setting has another number than reading for these two.
                let (name, value) = match command {
                    [0x05, value @ ..] => (vec![0x03], value),
                    [0x06, value @ ..] => (vec![0x04], value),
                    _ => {
                        let known = memory
                            .keys()
                            .filter(|k| command.starts_with(k))
                            .max_by_key(|k| k.len());
                        known.map_or((Vec::new(), command), |k| (k.clone(), &command[k.len()..]))
                    }
                };
                match (memory.get_mut(&name), command[0]) {
                    (Some(old), _) => {
                        // What follows stays, such as the filter behind the mode.
                        let rest = old.split_off(value.len().min(old.len()));
                        *old = [value, &rest].concat();
                        vec![0xfb]
                    }
                    (None, 0x07 | 0x17 | 0x27) => vec![0xfb],
                    _ => vec![0xfa],
                }
            };
            out.extend([&[0xfe, 0xfe, *from, address], answer.as_slice(), &[0xfd]].concat());
        }
        out
    };
    (Box::new(brain), told)
}

#[test]
fn a_newer_icom() {
    let (brain, told) = civ(
        0x94,
        &[
            (&[0x03], &[0, 0, 0x10, 0x07, 0]),
            (&[0x25, 0x01], &[0, 0, 0x15, 0x07, 0]),
            (&[0x26, 0x00], &[0, 0, 1]),
            (&[0x1c, 0x00], &[0]),
            (&[0x0f], &[0]),
            (&[0x15, 0x02], &[0x01, 0x20]),
            (&[0x15, 0x12], &[0x00, 0x48]),
            (&[0x14, 0x0a], &[0x02, 0x55]),
            (&[0x16, 0x47], &[1]),
        ],
    );
    // Nobody has said which Icom it is, and where it is on the bus.
    let rig = Rig::connect(serve("icom", brain));
    usual_things(&rig);
    let status = wait(&rig, |s| {
        s.values.contains_key("b") && s.values.contains_key("power")
    });
    assert_eq!(status.name.as_deref(), Some("IC-7300"));
    assert_eq!((status.level, status.values["b"]), (Some(0.0), 7.15e6));
    assert_eq!(status.values["power"], 100.0);
    rig.set("power", 50.0).unwrap();
    rig.set("swap", 1.0).unwrap();
    rig.set_mode_named("USB-D");
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.mode.unwrap().name, "USB-D");
    assert!(has(&told, &[0x14, 0x0a, 0x01, 0x28]) && has(&told, &[0x07, 0xb0]));
    rig.key(true, true).unwrap();
    assert_eq!(
        wait(&rig, |s| s.values.contains_key("swr")).values["swr"],
        1.5
    );
    rig.key(false, true).unwrap();
    rig.send_morse("TEST").unwrap();
    wait(&rig, |s| s.morse_left == 0 && s.settled);
    rig.stop_sending();
    wait(&rig, |s| s.settled);
    assert!(has(&told, b"\x17TEST") && has(&told, &[0x17, 0xff]));

    assert_eq!(
        rig.raw("FE FE 94 E0 0F FD").recv().unwrap(),
        Ok("0F 00".into())
    );
    assert_eq!(rig.raw("99").recv().unwrap(), Ok("Not accepted".into()));
    rig.allow_sending(false);
    assert!(rig.raw("1C 00 01").recv().unwrap().is_err());
    assert!(rig.raw("FE FE 94 E0 1C 00 01 FD").recv().unwrap().is_err());
    assert_eq!(rig.raw("1C 00").recv().unwrap(), Ok("1C 00 00".into()));
}

#[test]
fn an_older_icom_at_another_address() {
    let (brain, _) = civ(
        0x3e,
        &[
            (&[0x03], &[0, 0, 0x10, 0x07, 0]),
            (&[0x04], &[0, 1]),
            (&[0x1c, 0x00], &[0]),
        ],
    );
    let mut address = serve("icom-ic-7200", brain);
    if let Address::Radio { civ, .. } = &mut address {
        *civ = Some(0x3e);
    }
    let rig = Rig::connect(address);
    usual_things(&rig);
    assert_eq!(rig.status().name.as_deref(), Some("Icom IC-7200"));
}

#[test]
fn a_xiegu() {
    let (brain, _) = civ(
        0xa4,
        &[
            (&[0x03], &[0, 0, 0x10, 0x07, 0]),
            (&[0x26, 0x00], &[0, 0, 1]),
            (&[0x1c, 0x00], &[0]),
            (&[0x15, 0x02], &[0x00, 0x60]),
        ],
    );
    let rig = Rig::connect(serve("xiegu-x6200", brain));
    usual_things(&rig);
    assert_eq!(wait(&rig, |s| s.level.is_some()).level, Some(-27.0));
}

/// Answers like an Orion or an Omni-VII. A question is a command with another first character.
fn ten_tec(
    memory: &[(&str, &[u8])],
    answer: &'static str,
    silent: &'static [&'static str],
) -> (Brain, Told) {
    let mut memory: BTreeMap<String, Vec<u8>> = memory
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect();
    let told = Told::default();
    let shared = told.clone();
    let brain = move |heard: &mut Vec<u8>| {
        let mut out = Vec::new();
        // Plain numbers may contain the character that ends a command.
        let is_binary =
            |h: &[u8]| answer.is_empty() && h.len() > 1 && h[0] == b'*' && b"AB".contains(&h[1]);
        loop {
            let least = if is_binary(heard) { 6 } else { 0 };
            let Some(end) = heard.iter().skip(least).position(|b| *b == b'\r') else {
                break;
            };
            let command: Vec<u8> = heard.drain(..=least + end).collect();
            shared.lock().unwrap().push(command.clone());
            let content = &command[1..command.len() - 1];
            let known = memory
                .keys()
                .filter(|k| content.starts_with(k.as_bytes()))
                .max_by_key(|k| k.len())
                .cloned();
            match (command[0], known) {
                (b'?', Some(name)) if name.len() == content.len() => {
                    let shown = if name == "V" { "VER 1.0" } else { &name };
                    out.extend(
                        [answer.as_bytes(), shown.as_bytes(), &memory[&name], b"\r"].concat(),
                    );
                }
                (b'*', Some(name)) => {
                    memory.insert(name.clone(), content[name.len()..].to_vec());
                }
                (b'*', None) if silent.iter().any(|s| content.starts_with(s.as_bytes())) => {}
                _ => out.extend(b"Z!\r"),
            }
        }
        out
    };
    (Box::new(brain), told)
}

#[test]
fn an_orion() {
    let (brain, told) = ten_tec(
        &[
            ("AF", b"7100000"),
            ("BF", b"7150000"),
            ("RMM", b"1"),
            ("KV", b"AAA"),
            ("S", b"RM9S5"),
            ("RMG", b"100"),
            ("RMR", b"-200"),
        ],
        "@",
        &["TK", "TU"],
    );
    let rig = Rig::connect(serve("ten-tec-orion", brain));
    usual_things(&rig);
    let status = wait(&rig, |s| {
        s.values.contains_key("rit_offset") && s.level.is_some()
    });
    assert_eq!(
        (status.values["rit_offset"], status.level),
        (-200.0, Some(0.0))
    );
    // It counts this one the other way round.
    assert_eq!(status.values["rf"], 0.0);
    rig.set("rf", 100.0).unwrap();
    rig.set("split", 1.0).unwrap();
    wait(&rig, |s| s.settled);
    assert!(has(&told, b"*RMG0\r") && has(&told, b"*KVAAB\r") && has(&told, b"*TK\r"));
}

#[test]
fn an_omni_vii() {
    let (brain, told) = ten_tec(
        &[
            ("A", &7_100_000u32.to_be_bytes()),
            // With the character that ends a command inside.
            ("B", &0x006b_0d00u32.to_be_bytes()),
            ("M", b"22"),
            ("N", &[0]),
            ("S", b"0900"),
            ("U", &[127]),
            ("V", b""),
        ],
        "",
        &["T"],
    );
    let rig = Rig::connect(serve("ten-tec-omni-vii", brain));
    usual_things(&rig);
    let status = wait(&rig, |s| s.values.contains_key("af"));
    assert_eq!(
        (status.values["b"], status.values["af"]),
        (f64::from(0x006b_0d00), 100.0)
    );
    assert!(has(&told, b"*M11\r"));
    // It would stop by itself after five seconds.
    let count = || {
        told.lock()
            .unwrap()
            .iter()
            .filter(|t| *t == b"*T\x04\x00\r")
            .count()
    };
    let before = count();
    rig.key(true, false).unwrap();
    wait(&rig, |_| count() >= before + 3);
    rig.key(false, false).unwrap();
    wait(&rig, |s| !s.sending);
}

fn a_ts_590() -> (Address, Told) {
    let mut memory = KENWOOD.to_vec();
    memory.push(("ID", "021"));
    let (brain, told) = letters(&memory, &["KY"]);
    (serve("kenwood-ts-590s", brain), told)
}

/// The last word about the key.
fn is_keyed(told: &Told) -> bool {
    was_keyed(&told.lock().unwrap())
}

fn was_keyed(told: &[Vec<u8>]) -> bool {
    let last = told
        .iter()
        .rfind(|t| [&b"TX;"[..], b"TX0;", b"TX1;", b"RX;"].contains(&t.as_slice()));
    last.is_some_and(|t| t.starts_with(b"TX"))
}

#[test]
fn stops_after_the_longest_time() {
    let (address, told) = a_ts_590();
    let rig = Rig::connect(address);
    wait(&rig, |s| s.settled);
    rig.allow_sending(true);
    rig.set_longest(Duration::from_millis(400));
    rig.key(true, false).unwrap();
    wait(&rig, |s| s.keyed);
    wait(&rig, |s| !s.sending);
    assert!(!is_keyed(&told));
    assert!(rig.take_rejected().unwrap().contains("longest"));
}

#[test]
fn stops_when_the_program_hangs_or_ends() {
    let (address, told) = a_ts_590();
    let rig = Rig::connect(address);
    wait(&rig, |s| s.settled);
    rig.allow_sending(true);
    rig.key(true, false).unwrap();
    wait(&rig, |s| s.keyed);
    // Nobody looks at it any more.
    let end = Instant::now() + Duration::from_secs(8);
    while is_keyed(&told) {
        assert!(Instant::now() < end, "it still transmits");
        std::thread::sleep(Duration::from_millis(20));
    }
    rig.key(true, false).unwrap();
    wait(&rig, |s| s.keyed);
    rig.close();
    ends_with(&told, |t| !was_keyed(t));
}

/// The connection breaks while it transmits. Letting it go comes first when it is back.
#[test]
fn is_let_go_when_the_connection_is_back() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = server.local_addr().unwrap().to_string();
    let mut memory = KENWOOD.to_vec();
    memory.push(("ID", "021"));
    let (mut brain, told) = letters(&memory, &[]);
    let shared = told.clone();
    std::thread::spawn(move || {
        for (number, stream) in server.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let (mut heard, mut buffer) = (Vec::new(), [0; 1024]);
            while let Ok(count @ 1..) = stream.read(&mut buffer) {
                heard.extend(&buffer[..count]);
                let answer = brain(&mut heard);
                let is_keying = number == 0
                    && shared.lock().unwrap().iter().any(|t| t == b"TX0;")
                    && is_keyed(&shared);
                if is_keying || stream.write_all(&answer).is_err() {
                    break;
                }
            }
        }
    });
    let rig = Rig::connect(at("kenwood-ts-590s", &host));
    wait(&rig, |s| s.settled);
    rig.allow_sending(true);
    rig.key(true, false).unwrap();
    wait(&rig, |s| matches!(s.connection, Connection::Retrying(_)));
    assert!(is_keyed(&told));
    // Not even a fresh permission is needed for that.
    rig.allow_sending(false);
    wait(&rig, |s| s.connection == Connection::Connected);
    assert!(!is_keyed(&told));
}

/// A radio with a network port of its own that wants a user and a password.
#[test]
fn a_kenwood_on_the_network() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = server.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let (mut brain, _) = letters(
                &[
                    ("ID", "024"),
                    ("FA", "00007100000"),
                    ("OM0", "1"),
                    ("IF", "00007100000     +00000000000010000000 "),
                    ("SM", "0035"),
                    ("BS4", "4"),
                ],
                &["AI", "DD"],
            );
            let (mut heard, mut buffer) = (Vec::new(), [0; 1024]);
            while let Ok(count @ 1..) = stream.read(&mut buffer) {
                heard.extend(&buffer[..count]);
                let answer = if heard.starts_with(b"##") {
                    let end = heard.iter().position(|b| *b == b';').unwrap();
                    let command: Vec<u8> = heard.drain(..=end).collect();
                    match command.as_slice() {
                        b"##CN;" => b"##CN1;".to_vec(),
                        // The example of the manual, for the second kind of user.
                        b"##ID10705kenwoodadmin;" => b"##ID1;".to_vec(),
                        _ => b"##ID0;".to_vec(),
                    }
                } else {
                    let spectrum = heard.windows(5).any(|w| w == b"DD02;");
                    let mut answer = brain(&mut heard);
                    if spectrum {
                        answer.extend(b"##DD2008C46;".repeat(20));
                    }
                    answer
                };
                if stream.write_all(&answer).is_err() {
                    break;
                }
            }
        }
    });
    let connect = |password: &str| {
        Rig::connect(Address::Radio {
            radio: definition("kenwood-ts-890s").unwrap(),
            place: Place::Network {
                host: host.clone(),
                user: "kenwood".into(),
                password: password.into(),
            },
            civ: None,
        })
    };
    let status = wait(&connect("wrong"), |s| {
        s.connection != Connection::Connecting
    });
    assert!(matches!(status.connection, Connection::Refused(r) if r.contains("password")));
    let rig = connect("admin");
    let status = wait(&rig, |s| s.settled && s.values.contains_key("scope_span"));
    assert_eq!((status.frequency, status.level), (Some(7.1e6), Some(0.0)));
    let end = Instant::now() + Duration::from_secs(8);
    let sweep = loop {
        rig.show_spectrum(true).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        if let Some(sweep) = rig.take_sweep() {
            break sweep;
        }
        assert!(
            Instant::now() < end,
            "no spectrum: {:?}",
            rig.take_rejected()
        );
    };
    assert_eq!((sweep.from, sweep.to), (7.05e6, 7.15e6));
    assert_eq!(sweep.levels, [0.0, -100.0, -50.0]);
}

/// A cable that cannot be opened is no reason to go on without it.
#[test]
fn a_missing_cable_for_the_key_is_told() {
    let (address, _) = a_ts_590();
    let wire = Keying::Wire {
        line: Line::Rts,
        port: Some("/no/such/port".into()),
    };
    let rig = Rig::connect_keyed_by(address, wire);
    let status = wait(&rig, |s| s.connection != Connection::Connecting);
    let reason = match status.connection {
        Connection::Retrying(reason) | Connection::Refused(reason) => reason,
        other => panic!("{other:?}"),
    };
    assert!(reason.contains("port"), "{reason}");
}

/// Goes through all files with a radio that knows exactly what the file says.
#[test]
fn every_radio_connects() {
    let all: Vec<Arc<Definition>> = definitions()
        .iter()
        .filter(|d| d.protocol != Protocol::Nothing)
        .cloned()
        .collect();
    std::thread::scope(|scope| {
        for part in all.chunks(all.len().div_ceil(16)) {
            scope.spawn(move || part.iter().for_each(connects));
        }
    });
}

fn connects(radio: &Arc<Definition>) {
    let id = &radio.id;
    if radio.item("a").is_some_and(|a| a.ask.is_empty()) {
        // One that does not tell where it is has a test of its own.
        return;
    }
    let hears_ssb = radio.mode("LSB").is_some();
    let brain = match (radio.protocol, radio.maker.as_str()) {
        (Protocol::Five, _) => match records(id) {
            Some(radio) => with_records(radio).0,
            None => five_bytes().0,
        },
        // These have tests of their own.
        (Protocol::Text, "Ten-Tec" | "JRC" | "Alinco") => return,
        (Protocol::Civ, _) => {
            // One that answers at the address in its file, with everything newer ones have too.
            let address = if radio.address == 0 {
                0x70
            } else {
                radio.address
            };
            civ(
                address,
                &[
                    (&[0x03], &[0, 0, 0x10, 0x07, 0]),
                    (&[0x04], if hears_ssb { &[0, 1] } else { &[5, 1] }),
                    (&[0x26, 0x00], &[0, 0, 1]),
                    (&[0x1a, 0x34], &[0, 0]),
                    (&[0x1c, 0x00], &[0]),
                ],
            )
            .0
        }
        _ => {
            let a = radio.item("a").unwrap();
            // As many digits as the file says.
            let digits = a.commands(7_100_000.0).unwrap()[0].len() - 3;
            let frequency = format!("{:0digits$}", 7_100_000);
            letters(
                &[
                    ("ID", "999"),
                    ("FA", &frequency),
                    ("MD0", "1"),
                    ("MD", "1"),
                    ("OM0", "1"),
                    ("DA", "0"),
                    ("TX", "0"),
                    ("TQ", "0"),
                    ("IF", "00007100000     +00000000000010000000 "),
                ],
                &["K31"],
            )
            .0
        }
    };
    let rig = Rig::connect(serve(id, brain));
    let end = Instant::now() + Duration::from_secs(20);
    let status = loop {
        let status = rig.status();
        if status.settled || Instant::now() > end {
            break status;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(status.connection, Connection::Connected, "{id}");
    assert_eq!(status.frequency, Some(7.1e6), "{id}");
    assert_eq!(
        status.mode.as_ref().and_then(|m| m.like),
        Some(if hears_ssb { Mode::Lsb } else { Mode::Fm }),
        "{id}: {:?}",
        status.mode
    );
    let can_be_keyed = !radio.receiver && !radio.keyed_by_wire;
    assert_eq!(status.portrait.keys, can_be_keyed, "{id}");
    for control in &status.portrait.controls {
        if let Kind::Choice(all) = &control.kind {
            assert!(all.len() > 1, "{id}: {}", control.label);
        }
    }
}
