// SPDX-License-Identifier: MPL-2.0

//! The antenna at a station, turned from the app: a made-up rotctld, the station beside it, the encrypted line and the
//! engine of the app.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_engine::{Access, AudioReceiver, Engine, Move, Quality, Rotator, Settings};
use perfect_sdr_remote::{About, Link, Message, dial};
use perfect_sdr_rotor::{Aim, Connection, Limits, Protocol, Setup, Status};
use perfect_sdr_station::config::{self, Config};
use perfect_sdr_station::{LentRotator, Station};

const PASSWORD: &str = "abcd-efgh-ijkm";
/// In degrees a second.
const SPEED: f64 = 60.0;

struct Motor {
    from: f64,
    to: f64,
    elevation: f64,
    since: Instant,
    /// The commands other than the question where it is.
    told: Vec<String>,
    /// Does not want to turn.
    stuck: bool,
}

impl Motor {
    fn azimuth(&self) -> f64 {
        let way = self.to - self.from;
        let done = self.since.elapsed().as_secs_f64() * SPEED;
        self.from + way.signum() * done.min(way.abs())
    }

    fn turn(&mut self, to: f64) {
        (self.from, self.to, self.since) = (self.azimuth(), to, Instant::now());
    }

    fn answer(&mut self, line: &str) -> String {
        if line == "p" {
            return format!("{:.6}\n{:.6}\n", self.azimuth(), self.elevation);
        }
        self.told.push(line.into());
        let mut words = line.split(' ');
        match words.next() {
            Some("P") if !self.stuck => {
                let mut number = || words.next().unwrap().parse().unwrap();
                let azimuth = number();
                self.elevation = number();
                self.turn(azimuth);
            }
            Some("S") => self.turn(self.azimuth()),
            Some("K") => self.turn(0.0),
            _ => return "RPRT -1\n".into(),
        }
        "RPRT 0\n".into()
    }
}

/// A rotctld whose rotator stands at 100°.
#[derive(Clone)]
struct Rotctld {
    address: String,
    motor: Arc<Mutex<Motor>>,
}

impl Rotctld {
    fn start() -> Self {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = door.local_addr().unwrap().to_string();
        let motor = Arc::new(Mutex::new(Motor {
            from: 100.0,
            to: 100.0,
            elevation: 0.0,
            since: Instant::now(),
            told: Vec::new(),
            stuck: false,
        }));
        let shared = motor.clone();
        std::thread::spawn(move || {
            for stream in door.incoming().flatten() {
                let motor = shared.clone();
                std::thread::spawn(move || {
                    let mut out = stream.try_clone().unwrap();
                    for line in BufReader::new(stream).lines().map_while(Result::ok) {
                        let answer = motor.lock().unwrap().answer(&line);
                        if out.write_all(answer.as_bytes()).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        Self { address, motor }
    }

    fn azimuth(&self) -> f64 {
        self.motor.lock().unwrap().azimuth()
    }

    fn told(&self) -> Vec<String> {
        self.motor.lock().unwrap().told.clone()
    }
}

const LIMITS: Limits = Limits {
    left: 0.0,
    right: 450.0,
    elevation: Some((0.0, 90.0)),
};

fn station(rotator: Option<config::Rotator>) -> Station {
    Station::start(&Config {
        password: PASSWORD.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        // The antenna can be turned without a radio too.
        radios: vec!["127.0.0.1:1".into()],
        rotator,
        ..Config::default()
    })
    .unwrap()
}

fn on_the_mast(rotctld: &Rotctld, others_may_turn: bool) -> config::Rotator {
    config::Rotator {
        name: "Tower".into(),
        setup: Setup::new(Protocol::Rotctld, rotctld.address.clone(), LIMITS),
        parking: Some((180.0, Some(45.0))),
        others_may_turn,
    }
}

fn app(address: &str) -> (Engine, AudioReceiver) {
    let (engine, audio) = Engine::start(Settings::default());
    engine.set_access(Access {
        password: PASSWORD.into(),
        quality: Quality::Low,
        name: "Test".into(),
        way: None,
        is_here: false,
    });
    engine.connect(&format!("station://{address}"));
    (engine, audio)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn is_there(engine: &Engine) -> bool {
    let rotator = engine.station_rotor();
    rotator.is_some_and(|r| r.status.connection == Connection::Connected)
}

fn turn(azimuth: f64, elevation: Option<f64>) -> Move {
    Move::Turn { azimuth, elevation }
}

fn stands_at(rotator: &Rotator, azimuth: f64, elevation: f64) -> bool {
    let aim = Aim {
        azimuth,
        elevation: Some(elevation),
    };
    !rotator.status.moving
        && rotator
            .status
            .position
            .is_some_and(|p| p.is_near(&aim, 0.6))
}

#[test]
fn the_antenna_at_the_station_is_seen_and_turned() {
    let rotctld = Rotctld::start();
    let station = station(Some(on_the_mast(&rotctld, true)));
    let (engine, _audio) = app(&station.address().to_string());
    until("no rotator", || is_there(&engine));
    let seen = || engine.station_rotor().unwrap();
    until("it is somewhere else", || stands_at(&seen(), 100.0, 0.0));
    assert_eq!((seen().name.as_str(), seen().limits), ("Tower", LIMITS));
    assert!(seen().may_turn);
    assert!(rotctld.told().is_empty(), "it turned by itself");

    engine.tell_station_rotor(turn(190.0, Some(30.0))).unwrap();
    let mut places = Vec::new();
    until("it does not arrive", || {
        let now = seen();
        if now.status.moving {
            assert_eq!(now.status.target.unwrap().azimuth, 190.0);
            places.extend(now.status.position.map(|p| p.azimuth));
        }
        stands_at(&now, 190.0, 30.0)
    });
    places.dedup();
    assert!(places.len() >= 3, "it is not seen on the way: {places:?}");

    // As the rotator counts, in the overlap.
    let aim = Aim {
        azimuth: 380.0,
        elevation: Some(10.0),
    };
    engine.tell_station_rotor(Move::Go(aim)).unwrap();
    until("it does not begin", || rotctld.azimuth() > 200.0);
    engine.tell_station_rotor(Move::Stop).unwrap();
    until("it does not stop", || {
        rotctld.told().last().unwrap() == "S" && !seen().status.moving
    });
    assert!(rotctld.azimuth() < 370.0, "{}", rotctld.azimuth());
    engine.tell_station_rotor(Move::Park).unwrap();
    until("it is not parked", || stands_at(&seen(), 180.0, 45.0));
    assert_eq!(engine.take_rotor_refusal(), None);

    // Said here at once, and what only the rotator knows a moment later.
    let far = engine.tell_station_rotor(turn(10.0, Some(120.0)));
    assert!(far.unwrap_err().contains("does not reach"));
    rotctld.motor.lock().unwrap().stuck = true;
    engine.tell_station_rotor(turn(10.0, None)).unwrap();
    let mut why = None;
    until("nothing is refused", || {
        why = engine.take_rotor_refusal();
        why.is_some()
    });
    assert!(why.unwrap().contains("does not turn to 10°"));
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(engine.take_rotor_refusal(), None, "said twice");
    engine.disconnect();
    until("it is still there", || engine.station_rotor().is_none());
}

/// Like an app of another version, which does not look at anything.
fn rude(station: &Station) -> Link {
    let about = About {
        name: "Rude".into(),
        version: "0.1.0".into(),
        ..Default::default()
    };
    dial(&station.address().to_string(), PASSWORD, about)
        .unwrap()
        .0
}

/// The next thing that is said about the antenna.
fn heard(link: &mut Link, done: impl Fn(&Rotator) -> bool) -> Rotator {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Message::Rotator(Some(rotator)) = link.hear().unwrap()
            && done(&rotator)
        {
            return rotator;
        }
    }
    panic!("nothing is said about the antenna");
}

#[test]
fn several_apps_turn_it() {
    let rotctld = Rotctld::start();
    let station = station(Some(on_the_mast(&rotctld, true)));
    let (mut one, mut other) = (rude(&station), rude(&station));
    heard(&mut other, |r| r.status.position.is_some());
    one.say(Message::Move(1, turn(200.0, None)));
    heard(&mut other, |r| {
        r.status.target.is_some_and(|t| t.azimuth == 200.0)
    });
    other.say(Message::Move(7, turn(10.0, Some(120.0))));
    assert_eq!(
        heard(&mut other, |r| r.refused.is_some())
            .refused
            .unwrap()
            .0,
        7
    );
    let there = heard(&mut one, |r| stands_at(r, 200.0, 0.0));
    assert_eq!(there.refused, None, "that was about the other one");
    assert_eq!(rotctld.told(), ["P 200.0 0.0"]);
}

#[test]
fn nobody_turns_it_without_permission() {
    let rotctld = Rotctld::start();
    let station = station(Some(on_the_mast(&rotctld, false)));
    assert!(!station.allows_turning());
    let (engine, audio) = app(&station.address().to_string());
    until("no rotator", || is_there(&engine));
    let refused = engine.tell_station_rotor(turn(10.0, None)).unwrap_err();
    assert!(
        refused.contains("allowed at the remote station"),
        "{refused}"
    );
    drop((engine, audio));

    // The station itself looks at it too.
    let mut link = rude(&station);
    link.say(Message::Move(1, turn(10.0, None)));
    let told = heard(&mut link, |r| r.refused.is_some());
    assert_eq!(told.refused.unwrap().0, 1);
    assert!(rotctld.told().is_empty());

    // Taken back in the middle, it stops.
    station.allow_turning(true);
    heard(&mut link, |r| r.may_turn);
    link.say(Message::Move(2, turn(350.0, None)));
    heard(&mut link, |r| r.status.moving && r.refused.is_none());
    station.allow_turning(false);
    until("it goes on", || rotctld.told().last().unwrap() == "S");
    assert!(rotctld.azimuth() < 340.0);
    heard(&mut link, |r| !r.may_turn && !r.status.moving);
}

/// A network that can be cut without that either side is told.
fn bad_network(to: String, stopped: Arc<AtomicBool>) -> String {
    use std::io::Read;
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = door.local_addr().unwrap().to_string();
    let carry = |mut from: TcpStream, mut to: TcpStream, stopped: Arc<AtomicBool>| {
        std::thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut bytes) {
                if !stopped.load(Ordering::Relaxed) && to.write_all(&bytes[..count]).is_err() {
                    break;
                }
            }
            let _ = to.shutdown(std::net::Shutdown::Both);
        });
    };
    std::thread::spawn(move || {
        for near in door.incoming().flatten() {
            let Ok(far) = TcpStream::connect(&to) else {
                continue;
            };
            let (near2, far2) = (near.try_clone().unwrap(), far.try_clone().unwrap());
            carry(near, far, stopped.clone());
            carry(far2, near2, stopped.clone());
        }
    });
    address
}

#[test]
fn a_broken_line_starts_nothing_and_lets_a_turn_end() {
    let rotctld = Rotctld::start();
    let station = station(Some(on_the_mast(&rotctld, true)));
    let stopped = Arc::<AtomicBool>::default();
    let way = bad_network(station.address().to_string(), stopped.clone());
    let (engine, _audio) = app(&way);
    until("no rotator", || is_there(&engine));
    engine.tell_station_rotor(turn(300.0, None)).unwrap();
    until("it does not begin", || rotctld.azimuth() > 110.0);
    stopped.store(true, Ordering::Relaxed);
    // Nobody knows yet that this does not arrive.
    engine.tell_station_rotor(turn(20.0, None)).unwrap();
    until("the app does not notice", || {
        let rotator = engine.station_rotor().unwrap();
        matches!(rotator.status.connection, Connection::Retrying(_))
            && rotator.status.position.is_none()
    });
    assert!(engine.tell_station_rotor(turn(30.0, None)).is_err());
    assert!((rotctld.azimuth() - 300.0).abs() < 0.1, "it went on");

    stopped.store(false, Ordering::Relaxed);
    until("it does not come back", || is_there(&engine));
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(rotctld.told(), ["P 300.0 0.0"]);
}

#[test]
fn a_program_lends_its_own_rotator_to_the_station() {
    let station = station(None);
    let (engine, _audio) = app(&station.address().to_string());
    until("no line", || !station.guests().is_empty());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(engine.station_rotor(), None);
    let refused = engine.tell_station_rotor(Move::Stop).unwrap_err();
    assert!(refused.contains("no rotator"));

    let at = |azimuth, moving| LentRotator {
        name: "Mine".into(),
        status: Status {
            connection: Connection::Connected,
            position: Some(Aim {
                azimuth,
                elevation: None,
            }),
            moving,
            ..Default::default()
        },
        limits: Limits {
            left: -180.0,
            right: 180.0,
            elevation: None,
        },
    };
    station.lend_rotator(Some(at(5.0, false)));
    until("no rotator", || is_there(&engine));
    assert!(!engine.station_rotor().unwrap().may_turn);
    station.allow_turning(true);
    until("it is not allowed", || {
        engine.station_rotor().unwrap().may_turn
    });
    engine.tell_station_rotor(turn(270.0, None)).unwrap();
    let mut wish = None;
    until("no order", || {
        wish = station.take_move();
        wish.is_some()
    });
    assert_eq!(wish, Some(turn(270.0, None)));
    station.lend_rotator(Some(at(-20.0, true)));
    until("it is not seen", || {
        engine.station_rotor().unwrap().status.moving
    });
    station.refuse_move("The brake is on".into());
    until("nothing is refused", || {
        engine.take_rotor_refusal().as_deref() == Some("The brake is on")
    });
    station.allow_turning(false);
    until("it does not stop", || {
        station.take_move() == Some(Move::Stop)
    });

    // The app goes before anybody has taken what it wanted.
    station.allow_turning(true);
    until("it is not allowed again", || {
        engine.station_rotor().unwrap().may_turn
    });
    engine.tell_station_rotor(turn(90.0, None)).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    engine.disconnect();
    until("it is still there", || station.guests().is_empty());
    assert_eq!(station.take_move(), None);
    station.lend_rotator(None);
}

/// A station from before there were rotators says nothing about one, and an app from then does not listen to it.
#[test]
fn older_versions_get_along() {
    use perfect_sdr_remote::Door;
    let about = || About {
        name: "Old".into(),
        version: "0.30.0".into(),
        ..Default::default()
    };
    let address = (Ipv4Addr::LOCALHOST, 0).into();
    let door = Door::open(address, PASSWORD, about(), false, Arc::new(|_| None)).unwrap();
    let (engine, _audio) = app(&door.address().to_string());
    let mut link = None;
    until("nobody comes", || {
        link = door.next(Duration::from_millis(100));
        link.is_some()
    });
    let mut link = link.unwrap().0;
    let Message::Wanted(wanted) = link.hear().unwrap() else {
        panic!()
    };
    link.say(Message::State(Box::new(perfect_sdr_remote::State {
        number: wanted.number,
        receiver: None,
        problem: Some("no radio".into()),
        frequency: wanted.frequency,
        center: wanted.center,
        mode: wanted.mode,
        sample_rate: wanted.sample_rate,
        width: None,
        delivery: 1.0,
        sender: None,
        share: None,
        band: false,
        knocks: Vec::new(),
    })));
    until("the state does not arrive", || {
        format!("{:?}", engine.status().connection).contains("no radio")
    });
    assert_eq!(engine.station_rotor(), None);
    assert!(engine.tell_station_rotor(Move::Park).is_err());
}
