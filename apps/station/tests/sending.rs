// SPDX-License-Identifier: MPL-2.0

//! Sending through a station, whose radio is a made-up Pluto. Whatever goes wrong, the power has to go off.

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup};
use perfect_sdr_engine::{
    Access, AudioReceiver, Engine, Message, Mode, Quality, SendPlan, SendState, Settings,
    SoundFeed, Transmission, Way,
};
use perfect_sdr_station::Station;
use perfect_sdr_station::config::Config;

const PASSWORD: &str = "abcd-efgh-ijkm";
const PLACE: f64 = 145.05e6;
/// The power has to be off after so long at most. The line itself needs five seconds to notice, this must not wait for it.
const SOON: Duration = Duration::from_secs(3);

struct Chain {
    radio: MadeUp,
    station: Station,
    engine: Engine,
    _audio: AudioReceiver,
}

fn app(address: &str) -> (Engine, AudioReceiver) {
    let (engine, audio) = Engine::start(Settings::default());
    engine.set_access(Access {
        password: PASSWORD.into(),
        quality: Quality::Normal,
        name: "Test".into(),
        ..Default::default()
    });
    engine.set_mode(Mode::Usb);
    engine.set_center(PLACE + 200e3);
    engine.set_frequency(PLACE);
    engine.connect(address);
    (engine, audio)
}

fn until(what: &str, mut done: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
    start.elapsed()
}

fn send(engine: &Engine, message: Message, mode: Mode) -> Result<Transmission, String> {
    let plan = SendPlan {
        way: Way::Air {
            aerial: engine.aerial().ok_or("no way to send")?,
            power_db: -20.0,
            correction_ppm: 0.0,
        },
        frequency: PLACE,
        mode,
        width: 2700.0,
        message,
        longest: Duration::from_secs(60),
    };
    Transmission::start(plan, 1.0)
}

/// Sends a tone without an end, and waits until the radio does.
impl Chain {
    /// `way` is what lies between the app and the station.
    fn new(way: impl Fn(String) -> String) -> Self {
        let radio = MadeUp::start(Setup::default()).unwrap();
        let station = Station::start(&Config {
            password: PASSWORD.into(),
            listen: Ipv4Addr::LOCALHOST.into(),
            port: 0,
            findable: false,
            radios: vec![radio.address()],
            ..Config::default()
        })
        .unwrap();
        let address = way(station.address().to_string());
        let (engine, audio) = app(&format!("station://{address}"));
        until("no way to send", || engine.aerial().is_some());
        Self {
            radio,
            station,
            engine,
            _audio: audio,
        }
    }

    fn allowed(self) -> Self {
        self.station.allow_sending(true);
        until("it is not allowed", || {
            self.engine.aerial().is_some_and(|a| a.problem().is_none())
        });
        self
    }

    fn send(&self, message: Message, mode: Mode) -> Result<Transmission, String> {
        send(&self.engine, message, mode)
    }

    fn sending(&self) -> Transmission {
        // What is left of the last time.
        let _ = self.loudest();
        let sent = self.send(whistle(60.0), Mode::Usb).unwrap();
        until("nothing is on the air", || self.loudest() > 0.02);
        assert!(!self.radio.is_silent());
        sent
    }

    fn loudest(&self) -> f32 {
        let aired = self.radio.take_aired();
        aired.iter().map(|x| x.norm()).fold(0.0, f32::max)
    }

    fn falls_silent(&self, what: &str) {
        let took = until(what, || self.radio.is_silent());
        assert!(took < SOON, "{what}: {took:?}");
    }
}

fn whistle(seconds: f32) -> Message {
    let step = 1000.0 / 48_000.0 * std::f32::consts::TAU;
    let count = (seconds * 48_000.0) as usize;
    Message::Sound((0..count).map(|i| (i as f32 * step).sin() * 0.5).collect())
}

fn over(sent: &Transmission) -> SendState {
    until("it does not end", || sent.state().done.is_some());
    sent.state()
}

#[test]
fn tones_voice_and_morse_reach_the_antenna() {
    let chain = Chain::new(|a| a).allowed();
    assert!(chain.radio.is_silent());
    assert_eq!(chain.engine.aerial().unwrap().info().range.0, 70e6);

    // A long tone first: on a computer that is busy, a short one is over before any of it has reached the station.
    let sent = chain.sending();
    assert!(chain.send(whistle(1.0), Mode::Usb).is_err(), "two at once");
    let gain = "ad9361-phy OUTPUT voltage0 hardwaregain";
    assert_eq!(chain.radio.value(gain).unwrap(), "-20.000000 dB");
    sent.set_power(-30.0);
    until("the power stays", || {
        chain.radio.value(gain).unwrap() == "-30.000000 dB"
    });
    sent.stop();
    over(&sent);
    chain.falls_silent("after the long tone");

    // A short one ends by itself, after its own length.
    let sent = chain.send(whistle(1.5), Mode::Usb).unwrap();
    let state = over(&sent);
    assert_eq!(state.done, Some(Ok(None)));
    assert!((1.4..1.7).contains(&state.seconds), "{state:?}");
    chain.falls_silent("after the tones");

    let sent = chain.send(Message::Morse("EE E".into(), 20.0.into()), Mode::Cw);
    let sent = sent.unwrap();
    until("no Morse code", || chain.loudest() > 0.02);
    assert_eq!(over(&sent).done, Some(Ok(None)));
    chain.falls_silent("after the Morse code");

    let feed = SoundFeed::voice();
    let sent = chain
        .send(Message::Stream(feed.clone()), Mode::Usb)
        .unwrap();
    let Message::Sound(tone) = whistle(0.02) else {
        unreachable!()
    };
    until("no voice", || {
        feed.push(&tone);
        std::thread::sleep(Duration::from_millis(8));
        chain.loudest() > 0.02
    });
    feed.end();
    assert_eq!(over(&sent).done, Some(Ok(None)));
    chain.falls_silent("after the voice");
}

#[test]
fn nothing_is_sent_without_a_person_at_the_station() {
    let chain = Chain::new(|a| a);
    let Err(refused) = chain.send(whistle(1.0), Mode::Usb) else {
        panic!("it sends");
    };
    assert!(refused.contains("at the remote station"), "{refused}");
    assert!(chain.radio.is_silent() && chain.radio.take_aired().is_empty());

    // Taken back in the middle.
    let chain = chain.allowed();
    let sent = chain.sending();
    chain.station.allow_sending(false);
    chain.falls_silent("not allowed any more");
    let why = over(&sent).done.unwrap().unwrap_err();
    assert!(why.contains("switched off"), "{why}");
}

/// An app that does not look at the permission is refused by the station too.
#[test]
fn the_station_itself_looks_at_the_permission() {
    use perfect_sdr_remote::{About, Message as Say, Order, Steer, Wanted, What, dial};
    let chain = Chain::new(|a| a);
    let about = About {
        name: "Rude".into(),
        version: "1".into(),
        ..Default::default()
    };
    let address = chain.station.address().to_string();
    let (mut link, _) = dial(&address, PASSWORD, about).unwrap();
    let s = Settings::default();
    link.say(Say::Wanted(Wanted {
        number: 1,
        frequency: PLACE,
        center: PLACE + 200e3,
        mode: Mode::Usb,
        gain: s.gain,
        squelch_db: None,
        processing: s.processing,
        correction_ppm: 0.0,
        sample_rate: 960_000,
        adapt: true,
        bins: 1024,
        window: s.window,
        quality: Quality::Low,
        band: false,
    }));
    link.say(Say::Send(Order {
        number: 5,
        what: What::Tones,
        mode: Mode::Usb,
        width: 2700.0,
        steer: Steer {
            frequency: PLACE,
            power_db: 0.0,
        },
        longest: 9.0,
    }));
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        let _ = link.hear();
        assert!(chain.radio.is_silent());
    }
    assert!(chain.radio.take_aired().is_empty());
}

#[test]
fn stopping_takes_the_power_off_and_only_one_device_transmits() {
    let chain = Chain::new(|a| a).allowed();
    let sent = chain.sending();
    sent.cut();
    chain.falls_silent("cut");
    assert_eq!(over(&sent).done, Some(Ok(None)));

    let sent = chain.sending();
    let (second, _audio) = app(&format!("station://{}", chain.station.address()));
    until("the second does not get in", || {
        second.aerial().is_some_and(|a| a.problem().is_none())
    });
    assert!(!chain.radio.is_silent(), "the second only listens");
    let refused = send(&second, whistle(1.0), Mode::Usb);
    let why = refused.map_or_else(Some, |s| over(&s).done.unwrap().err());
    assert!(why.is_some_and(|w| w.contains("Another device")));
    assert!(!chain.radio.is_silent(), "the first goes on");
    sent.cut();
    chain.falls_silent("cut again");
}

/// A network that can be stopped without that either side is told.
fn bad_network(to: String, stopped: Arc<AtomicBool>) -> String {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = door.local_addr().unwrap().to_string();
    let carry = move |mut from: TcpStream, mut to: TcpStream, stopped: Arc<AtomicBool>| {
        use std::io::{Read, Write};
        std::thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut bytes) {
                while stopped.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                if to.write_all(&bytes[..count]).is_err() {
                    break;
                }
            }
        });
    };
    std::thread::spawn(move || {
        for near in door.incoming().flatten() {
            let far = TcpStream::connect(&to).unwrap();
            carry(
                near.try_clone().unwrap(),
                far.try_clone().unwrap(),
                stopped.clone(),
            );
            carry(far, near, stopped.clone());
        }
    });
    address
}

#[test]
fn a_line_that_breaks_takes_the_power_off() {
    let stopped = Arc::<AtomicBool>::default();
    let network = Mutex::new(stopped.clone());
    let chain = Chain::new(|to| bad_network(to, network.lock().unwrap().clone())).allowed();
    let sent = chain.sending();
    stopped.store(true, Ordering::Relaxed);
    chain.falls_silent("the line is dead");
    let why = over(&sent).done.unwrap().unwrap_err();
    assert!(why.contains("line"), "{why}");
}

#[test]
fn an_app_or_a_station_that_is_gone_leaves_nothing_on_the_air() {
    let chain = Chain::new(|a| a).allowed();
    let sent = chain.sending();
    // Like an app that has crashed: nothing says that it is over.
    chain.engine.disconnect();
    chain.falls_silent("the app is gone");
    drop(sent);

    let Chain {
        radio,
        station,
        engine,
        ..
    } = Chain::new(|a| a).allowed();
    let chain = Chain {
        radio,
        station,
        engine,
        _audio: app("").1,
    };
    let _sent = chain.sending();
    let Chain { radio, station, .. } = chain;
    drop(station);
    until("the station is gone", || radio.is_silent());
}
