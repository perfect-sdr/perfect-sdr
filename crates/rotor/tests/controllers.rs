// SPDX-License-Identifier: MPL-2.0

//! Every way to a rotator, tried with a made-up one that turns and notes what it is told.

#[path = "controllers/makers.rs"]
mod makers;
#[path = "controllers/setups.rs"]
mod setups;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rotor::{Aim, Connection, Limits, Protocol, Rotor, Setup, Status};

const BOTH: Limits = Limits {
    left: 0.0,
    right: 450.0,
    elevation: Some((0.0, 180.0)),
};
const FLAT: Limits = Limits {
    left: 0.0,
    right: 360.0,
    elevation: None,
};

/// The motors. They are much faster than real ones.
struct Motors {
    now: [f64; 2],
    goal: [f64; 2],
    since: Instant,
    told: Vec<String>,
    broken: bool,
    /// Degrees a second.
    pace: f64,
}

type Shared = Arc<Mutex<Motors>>;

impl Motors {
    fn new() -> Shared {
        Arc::new(Mutex::new(Self {
            now: [100.0, 10.0],
            goal: [100.0, 10.0],
            since: Instant::now(),
            told: Vec::new(),
            broken: false,
            pace: 60.0,
        }))
    }

    fn look(&mut self) -> [f64; 2] {
        let step = self.since.elapsed().as_secs_f64() * self.pace;
        self.since = Instant::now();
        for (now, goal) in self.now.iter_mut().zip(self.goal) {
            *now += (goal - *now).clamp(-step, step);
        }
        self.now
    }

    fn turn(&mut self, azimuth: f64, elevation: Option<f64>) {
        self.look();
        self.goal = [azimuth, elevation.unwrap_or(self.goal[1])];
    }

    fn stop(&mut self) {
        self.goal = self.look();
    }
}

/// How a made-up controller answers: takes what is complete out of the bytes and returns what it says.
type Brain = fn(&mut Vec<u8>, &mut Motors) -> Vec<u8>;

fn talk(mut wire: impl Read + Write, brain: Brain, motors: &Shared) {
    let mut heard = Vec::new();
    let mut part = [0; 64];
    loop {
        match wire.read(&mut part) {
            Ok(0) => return,
            Ok(n) => heard.extend(&part[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                if Arc::strong_count(motors) < 2 {
                    return;
                }
                continue;
            }
            Err(_) => return,
        }
        let answer = brain(&mut heard, &mut motors.lock().unwrap());
        if wire.write_all(&answer).is_err() {
            return;
        }
    }
}

/// A controller in the network.
fn serve(brain: Brain) -> (String, Shared) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let motors = Motors::new();
    let shared = motors.clone();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            talk(stream.unwrap(), brain, &shared);
        }
    });
    (address, motors)
}

/// Takes one line, whichever way it ends.
fn next_line(heard: &mut Vec<u8>) -> Option<String> {
    let end = heard.iter().position(|b| b"\r\n".contains(b))?;
    let line = String::from_utf8(heard.drain(..=end).collect()).unwrap();
    Some(line.trim().to_string())
}

fn yaesu(heard: &mut Vec<u8>, motors: &mut Motors, new: bool) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(line) = next_line(heard) {
        let [a, e] = motors.look().map(|n| n.round() as i32);
        answer += &match line.as_str() {
            "C2" if new => format!("AZ={a:03}EL={e:03}\r\n"),
            "C2" => format!("+0{a:03}+0{e:03}\r\n"),
            "C" if new => format!("AZ={a:03}\r\n"),
            "C" => format!("+0{a:03}\r\n"),
            command => {
                motors.told.push(command.into());
                let angle = |text: &str| {
                    assert_eq!(text.len(), 3, "{command}");
                    text.parse::<f64>().unwrap()
                };
                match command.split_at(1) {
                    ("W", rest) => {
                        let (a, e) = rest.split_once(' ').unwrap();
                        motors.turn(angle(a), Some(angle(e)));
                        "\r".into()
                    }
                    // This one refuses the west.
                    ("M", rest) if angle(rest) == 270.0 => "?>\r\n".into(),
                    ("M", rest) => {
                        motors.turn(angle(rest), None);
                        "\r".into()
                    }
                    ("S", "") => {
                        motors.stop();
                        "\r".into()
                    }
                    _ => "?>\r\n".into(),
                }
            }
        };
    }
    answer.into_bytes()
}

fn yaesu_a(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    yaesu(heard, motors, false)
}

fn yaesu_b(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    yaesu(heard, motors, true)
}

fn easycomm(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(line) = next_line(heard) {
        let [a, e] = motors.look();
        match line.as_str() {
            "AZ EL" => answer += &format!("AZ{a:.1} EL{e:.1}\n"),
            "AZ" => answer += &format!("AZ{a:.1}\n"),
            "GS" => answer += if motors.broken { "GS8\n" } else { "GS1\n" },
            "GE" => answer += "GE8\n",
            command => {
                motors.told.push(command.into());
                let find = |name| {
                    let mut words = command.split(' ');
                    words.find_map(|w| w.strip_prefix(name)?.parse::<f64>().ok())
                };
                match command {
                    "SA SE" | "SA" => motors.stop(),
                    "PARK" => motors.turn(0.0, Some(0.0)),
                    _ => motors.turn(find("AZ").unwrap(), find("EL")),
                }
            }
        }
    }
    answer.into_bytes()
}

/// Hears everything and says nothing.
fn mute(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    while let Some(line) = next_line(heard) {
        motors.told.push(line);
    }
    Vec::new()
}

/// Half degrees and numbers instead of letters, like the older ones.
fn spid(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = Vec::new();
    while heard.len() >= 13 {
        let bytes: Vec<u8> = heard.drain(..13).collect();
        assert_eq!((bytes[0], bytes[12]), (b'W', b' '));
        let read = |part: &[u8]| {
            let digits = part.iter().map(|b| f64::from(b - b'0'));
            digits.fold(0.0, |sum, d| sum * 10.0 + d) / 2.0 - 360.0
        };
        match bytes[11] {
            0x2f => {
                assert_eq!((bytes[5], bytes[10]), (2, 2), "it said half degrees");
                let (a, e) = (read(&bytes[1..5]), read(&bytes[6..10]));
                motors.told.push(format!("{a} {e}"));
                motors.turn(a, Some(e));
                continue;
            }
            0x0f => {
                motors.told.push("stop".into());
                motors.stop();
            }
            0x1f => {}
            other => panic!("{other:#x}"),
        }
        answer.push(b'W');
        for angle in motors.look() {
            let value = ((angle + 360.0) * 10.0).round() as u32;
            answer.extend([1000, 100, 10, 1].map(|p| (value / p % 10) as u8));
            answer.push(2);
        }
        answer.push(b' ');
    }
    answer
}

fn rotctld(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(line) = next_line(heard) {
        let [a, e] = motors.look();
        if line == "p" {
            answer += &match motors.broken {
                true => "RPRT -5\n".into(),
                false => format!("{a:.6}\n{e:.6}\n"),
            };
            continue;
        }
        motors.told.push(line.clone());
        match line.split(' ').collect::<Vec<_>>().as_slice() {
            ["P", a, e] => motors.turn(a.parse().unwrap(), Some(e.parse().unwrap())),
            ["S"] => motors.stop(),
            ["K"] => motors.turn(0.0, Some(0.0)),
            _ => panic!("{line}"),
        }
        answer += "RPRT 0\n";
    }
    answer.into_bytes()
}

fn setup(protocol: Protocol, address: &str, limits: Limits) -> Setup {
    Setup::new(protocol, address, limits)
}

#[track_caller]
fn wait(rotor: &Rotor, wanted: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = rotor.status();
        if wanted(&status) {
            return status;
        }
        assert!(Instant::now() < end, "still {status:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[track_caller]
fn connected(rotor: &Rotor) -> Status {
    wait(rotor, |s| s.connection == Connection::Connected)
}

fn is_at(status: &Status, azimuth: f64, elevation: Option<f64>) -> bool {
    let there = Aim { azimuth, elevation };
    status.position.is_some_and(|p| p.is_near(&there, 0.6))
}

#[track_caller]
fn wait_for_word(motors: &Shared, word: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !motors.lock().unwrap().told.iter().any(|t| t == word) {
        let told = motors.lock().unwrap().told.clone();
        assert!(Instant::now() < end, "no {word} in {told:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What every controller with elevation has to do.
#[track_caller]
fn turns_and_stops(rotor: &Rotor, motors: &Shared) {
    let status = connected(rotor);
    assert!(is_at(&status, 100.0, Some(10.0)), "{status:?}");
    assert!(!status.moving && status.target.is_none());
    // Connecting must not move anything.
    assert_eq!(motors.lock().unwrap().told, Vec::<String>::new());

    let aim = rotor.turn(130.0, Some(40.0)).unwrap();
    assert_eq!((aim.azimuth, aim.elevation), (130.0, Some(40.0)));
    wait(rotor, |s| s.moving);
    let status = wait(rotor, |s| !s.moving && is_at(s, 130.0, Some(40.0)));
    assert_eq!(status.target, Some(aim));

    rotor.turn(350.0, Some(40.0)).unwrap();
    wait(rotor, |s| s.position.unwrap().azimuth > 150.0);
    rotor.stop().unwrap();
    let status = wait(rotor, |s| !s.moving);
    assert!(status.position.unwrap().azimuth < 340.0, "{status:?}");
    assert_eq!(status.target, None);
    assert_eq!(rotor.take_rejected(), None);
}

#[test]
fn both_series_of_yaesu() {
    for brain in [yaesu_a as Brain, yaesu_b] {
        let (address, motors) = serve(brain);
        let rotor = Rotor::connect(setup(Protocol::Yaesu, &address, BOTH));
        turns_and_stops(&rotor, &motors);
        let told = motors.lock().unwrap().told.clone();
        assert_eq!(told, ["W130 040", "W350 040", "S"]);
        // It has no place of its own to park.
        rotor.park().unwrap();
        wait(&rotor, |_| rotor.take_rejected().is_some());
    }
}

#[test]
fn a_rotator_without_elevation() {
    let (address, motors) = serve(yaesu_a);
    let rotor = Rotor::connect(setup(Protocol::Yaesu, &address, FLAT));
    assert!(is_at(&connected(&rotor), 100.0, None));
    let aim = rotor.turn(20.0, Some(50.0)).unwrap();
    assert_eq!(aim.elevation, None);
    wait(&rotor, |s| is_at(s, 20.0, None));
    rotor.turn(270.0, None).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let refused = loop {
        if let Some(text) = rotor.take_rejected() {
            break text;
        }
        assert!(Instant::now() < end);
    };
    assert_eq!(refused, "The rotator does not turn to 270°");
    assert_eq!(rotor.status().target, None);
    assert_eq!(motors.lock().unwrap().told, ["M020", "M270"]);
}

#[test]
fn easycomm_2_and_3() {
    for protocol in [Protocol::EasyComm2, Protocol::EasyComm3] {
        let (address, motors) = serve(easycomm);
        let rotor = Rotor::connect(setup(protocol, &address, BOTH));
        turns_and_stops(&rotor, &motors);
        let told = motors.lock().unwrap().told.clone();
        assert_eq!(told, ["AZ130.0 EL40.0", "AZ350.0 EL40.0", "SA SE"]);
        rotor.park().unwrap();
        if protocol == Protocol::EasyComm3 {
            wait_for_word(&motors, "PARK");
            motors.lock().unwrap().broken = true;
            let status = wait(&rotor, |s| s.fault.is_some());
            assert_eq!(status.fault.as_deref(), Some("its motor fails"));
        } else {
            wait(&rotor, |_| rotor.take_rejected().is_some());
        }
    }
}

/// The oldest one never answers, and the second need not.
#[test]
fn turns_a_rotator_that_says_nothing() {
    for (protocol, line) in [
        (Protocol::EasyComm1, "AZ250.0 EL5.0 UP0 FM DN0 FM"),
        (Protocol::EasyComm2, "AZ250.0 EL5.0"),
    ] {
        let (address, motors) = serve(mute);
        let rotor = Rotor::connect(setup(protocol, &address, BOTH));
        assert_eq!(connected(&rotor).position, None);
        rotor.turn(250.0, Some(5.0)).unwrap();
        wait_for_word(&motors, line);
        let status = rotor.status();
        assert!(status.target.is_some() && !status.moving);
    }
}

#[test]
fn spid_with_half_degrees() {
    let (address, motors) = serve(spid);
    let rotor = Rotor::connect(setup(Protocol::Spid, &address, BOTH));
    turns_and_stops(&rotor, &motors);
    assert_eq!(motors.lock().unwrap().told, ["130 40", "350 40", "stop"]);
}

#[test]
fn hamlib() {
    let (address, motors) = serve(rotctld);
    let rotor = Rotor::connect(setup(Protocol::Rotctld, &address, BOTH));
    turns_and_stops(&rotor, &motors);
    rotor.park().unwrap();
    wait(&rotor, |s| is_at(s, 0.0, Some(0.0)));
    let told = motors.lock().unwrap().told.clone();
    assert_eq!(told, ["P 130.0 40.0", "P 350.0 40.0", "S", "K"]);
    // The rotator behind it is switched off, and on again.
    motors.lock().unwrap().broken = true;
    wait(
        &rotor,
        |s| matches!(&s.connection, Connection::Retrying(e) if e.contains("does not answer")),
    );
    assert!(rotor.turn(10.0, None).is_err());
    motors.lock().unwrap().broken = false;
    connected(&rotor);
    assert_eq!(
        motors.lock().unwrap().told.len(),
        4,
        "nothing turns by itself"
    );
}

#[test]
fn pst_rotator() {
    // Two ports beside each other: it answers to the one behind its own.
    let (server, port) = (20_000..60_000)
        .step_by(7)
        .find_map(|port| {
            UdpSocket::bind(("127.0.0.1", port + 1)).ok()?;
            Some((UdpSocket::bind(("127.0.0.1", port)).ok()?, port))
        })
        .unwrap();
    let motors = Motors::new();
    let shared = motors.clone();
    // The answers come from another port than the one that was asked.
    let mouth = UdpSocket::bind("127.0.0.1:0").unwrap();
    std::thread::spawn(move || {
        let mut bytes = [0; 512];
        while let Ok((count, from)) = server.recv_from(&mut bytes) {
            let text = std::str::from_utf8(&bytes[..count]).unwrap();
            let text = text.strip_prefix("<PST>").unwrap();
            let text = text.strip_suffix("</PST>").unwrap();
            let mut motors = shared.lock().unwrap();
            let [a, e] = motors.look();
            let answer = match text {
                "AZ?" => format!("AZ:{a:.1}\r"),
                "EL?" => format!("EL:{e:.1}\r"),
                command => {
                    motors.told.push(command.into());
                    let value = |tag: &str| {
                        let (_, rest) = command.split_once(&format!("<{tag}>"))?;
                        rest.split_once('<')?.0.parse::<f64>().ok()
                    };
                    match command {
                        "<STOP>1</STOP>" => motors.stop(),
                        "<PARK>1</PARK>" => motors.turn(0.0, Some(0.0)),
                        _ => motors.turn(value("AZIMUTH").unwrap(), value("ELEVATION")),
                    }
                    continue;
                }
            };
            mouth
                .send_to(answer.as_bytes(), (from.ip(), port + 1))
                .unwrap();
        }
    });
    let address = format!("127.0.0.1:{port}");
    let rotor = Rotor::connect(setup(Protocol::PstRotator, &address, BOTH));
    turns_and_stops(&rotor, &motors);
    rotor.park().unwrap();
    wait_for_word(&motors, "<PARK>1</PARK>");
    let told = motors.lock().unwrap().told.clone();
    assert_eq!(
        told[0],
        "<TRACK>0</TRACK><AZIMUTH>130.0</AZIMUTH><ELEVATION>40.0</ELEVATION>"
    );
}

#[test]
fn uses_the_overlap() {
    let (address, motors) = serve(rotctld);
    motors.lock().unwrap().now[0] = 350.0;
    motors.lock().unwrap().goal[0] = 350.0;
    let rotor = Rotor::connect(setup(Protocol::Rotctld, &address, BOTH));
    connected(&rotor);
    assert_eq!(rotor.turn(20.0, None).unwrap().azimuth, 380.0);
    wait(&rotor, |s| is_at(s, 380.0, Some(10.0)));
}

#[test]
fn says_why_it_cannot_connect() {
    let refused = |setup| {
        let rotor = Rotor::connect(setup);
        let status = wait(&rotor, |s| s.connection != Connection::Connecting);
        match status.connection {
            Connection::Refused(reason) => reason,
            other => panic!("{other:?}"),
        }
    };
    let text = refused(setup(Protocol::Yaesu, "192.168.1.5", BOTH));
    assert!(text.contains("port is missing"), "{text}");
    assert!(refused(setup(Protocol::Yaesu, "", BOTH)).contains("address is missing"));
    assert!(refused(setup(Protocol::Rotctld, "COM3", BOTH)).contains("not a serial port"));
    let wrong = Limits {
        left: 90.0,
        right: 0.0,
        elevation: None,
    };
    assert!(refused(setup(Protocol::Yaesu, "a:1", wrong)).contains("right end"));

    // Something answers there, but it is no rotator.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream: TcpStream = stream.unwrap();
            let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\n\n");
        }
    });
    let rotor = Rotor::connect(setup(Protocol::Rotctld, &address, BOTH));
    wait(&rotor, |s| matches!(s.connection, Connection::Retrying(_)));
    assert!(rotor.stop().is_err());
    rotor.close();
}

/// The same over a real serial port of the system, of which both ends are here.
#[cfg(target_os = "linux")]
#[test]
fn a_serial_port() {
    use std::os::fd::AsRawFd;
    let (mut far, near) = serial2::SerialPort::pair().unwrap();
    far.set_read_timeout(Duration::from_millis(50)).unwrap();
    let name = std::fs::read_link(format!("/proc/self/fd/{}", near.as_raw_fd())).unwrap();
    let motors = Motors::new();
    let shared = motors.clone();
    std::thread::spawn(move || talk(far, yaesu_b, &shared));
    let rotor = Rotor::connect(setup(Protocol::Yaesu, name.to_str().unwrap(), BOTH));
    turns_and_stops(&rotor, &motors);
    rotor.close();

    let rotor = Rotor::connect(setup(Protocol::Yaesu, "/dev/ttyNONE", BOTH));
    let status = wait(&rotor, |s| s.connection != Connection::Connecting);
    let there = Connection::Retrying("/dev/ttyNONE is not there".into());
    assert_eq!(status.connection, there);
}
