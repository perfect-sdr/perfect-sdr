// SPDX-License-Identifier: MPL-2.0

//! The whole way: a made-up radio, the station beside it, and the engine of the app that uses it over the network.

#[path = "../../../crates/engine/tests/spy/mod.rs"]
mod spy;

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use perfect_sdr_engine::{
    Access, AudioReceiver, Connection, Engine, Gain, HEARD_STEP, Mode, Quality, Settings, Status,
};
use perfect_sdr_station::Station;
use perfect_sdr_station::config::Config;

const STATION: f64 = 145.5e6;
const PASSWORD: &str = "abcd-efgh-ijkm";

fn radio() -> String {
    let server = spy::Server {
        station: STATION,
        rate: 2_400_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    server.start().0
}

fn station(radio: &str) -> (Station, String) {
    let station = Station::start(&Config {
        name: "Shack".into(),
        password: PASSWORD.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radio: radio.into(),
        transceiver: None,
        tailnet: None,
    })
    .unwrap();
    let address = format!("station://{}", station.address());
    (station, address)
}

fn app(address: &str, password: &str, quality: Quality) -> (Engine, AudioReceiver) {
    let (engine, audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        volume: 1.0,
        ..Default::default()
    });
    engine.set_access(Access {
        password: password.into(),
        quality,
        name: "Test".into(),
        way: None,
    });
    engine.set_frequency(STATION);
    engine.connect(address);
    (engine, audio)
}

fn wait(engine: &Engine, what: &str, done: impl Fn(&Status) -> bool) -> Status {
    let start = Instant::now();
    loop {
        let status = engine.status();
        if done(&status) {
            return status;
        }
        let waited = start.elapsed();
        assert!(waited < Duration::from_secs(20), "{what}: {status:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn hears(status: &Status) -> bool {
    status.connection == Connection::Connected && (-40.0..-20.0).contains(&status.level_db)
}

/// The loudest tone in Hz.
fn tone(engine: &Engine) -> f32 {
    let heard = engine.heard();
    let loudest = heard.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
    loudest.map_or(0.0, |l| l.0 as f32 * HEARD_STEP)
}

#[test]
fn a_radio_somewhere_else_is_heard_seen_and_tuned() {
    let (_station, address) = station(&radio());
    for quality in Quality::ALL {
        let (engine, mut audio) = app(&address, PASSWORD, quality);
        wait(&engine, "the whistle", hears);
        std::thread::sleep(Duration::from_millis(700));
        assert!(
            (900.0..1100.0).contains(&tone(&engine)),
            "{quality:?}: {}",
            tone(&engine)
        );
        // About as much sound as time has passed.
        let _ = audio.read_chunk(audio.slots()).map(|c| c.commit_all());
        engine.take_spectra();
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(800));
        let seconds = audio.slots() as f32 / 48_000.0;
        let pictures = engine.take_spectra();
        // Busy computers sleep longer. The buffer holds one second.
        let passed = start.elapsed().as_secs_f64();
        assert!(
            (0.55..=passed + 0.2).contains(&f64::from(seconds)),
            "{seconds} s"
        );
        let (most, per_second) = quality.picture();
        // A busy computer comes to fewer.
        assert!(
            pictures.len() as f64 > per_second * passed * 0.2,
            "{}",
            pictures.len()
        );
        assert!(pictures.len() as f64 <= per_second * (passed + 0.4));
        let picture = &pictures[0];
        assert!((most / 3..=most).contains(&picture.levels.len()));
        let (place, _) = picture
            .levels
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let hz = picture.center
            + ((place as f64 + 0.5) / picture.levels.len() as f64 - 0.5)
                * f64::from(picture.sample_rate);
        assert!((hz - STATION).abs() < 8e3, "{hz}");

        engine.set_frequency(435e6);
        let status = wait(&engine, "nothing there", |s| s.level_db < -50.0);
        assert_eq!(status.settings.frequency, 435e6);
        assert_eq!(status.turned, 0, "only this side has tuned");
        let info = status.receiver.unwrap();
        assert_eq!(info.range, (24e6, 1800e6));
        engine.set_gain(Gain::Step(3));
        engine.set_mode(Mode::Usb);
        engine.set_frequency(STATION);
        let status = wait(&engine, "USB", |s| s.level_db > -40.0);
        assert_eq!(status.settings.mode, Mode::Usb);
    }
}

#[test]
fn the_last_device_gets_the_station_and_the_first_stays_away() {
    let (_station, address) = station(&radio());
    let (first, _a) = app(&address, PASSWORD, Quality::Normal);
    wait(&first, "the first", hears);
    let (second, _b) = app(&address, PASSWORD, Quality::Normal);
    let status = wait(&first, "the end of the first", |s| {
        matches!(s.connection, Connection::Lost(_))
    });
    let Connection::Lost(why) = status.connection else {
        panic!()
    };
    assert!(why.contains("Another device"), "{why}");
    wait(&second, "the second", hears);
    std::thread::sleep(Duration::from_millis(2_500));
    assert!(hears(&second.status()));
    assert!(matches!(first.status().connection, Connection::Lost(_)));
}

#[test]
fn a_wrong_password_is_tried_once() {
    let (_station, address) = station(&radio());
    let (engine, _audio) = app(&address, "something else", Quality::Normal);
    let status = wait(&engine, "the refusal", |s| {
        matches!(s.connection, Connection::Lost(_))
    });
    let words = format!("{:?}", status.connection);
    assert!(words.contains("password"), "{words}");
    engine.set_access(Access {
        password: PASSWORD.into(),
        ..Default::default()
    });
    engine.connect(&address);
    wait(&engine, "the right one", hears);
}

#[test]
fn comes_back_after_the_station_was_away() {
    let radio = radio();
    let (first, address) = station(&radio);
    let port = first.address().port();
    let (engine, _audio) = app(&address, PASSWORD, Quality::Low);
    wait(&engine, "the first time", hears);
    engine.set_frequency(STATION + 2_000.0);
    drop(first);
    wait(&engine, "the end", |s| {
        matches!(s.connection, Connection::Retrying(_))
    });
    let _second = Station::start(&Config {
        password: PASSWORD.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port,
        findable: false,
        radio,
        ..Default::default()
    })
    .unwrap();
    let status = wait(&engine, "the second time", hears);
    assert_eq!(status.settings.frequency, STATION + 2_000.0);
}

#[test]
fn says_when_the_station_has_no_radio_and_records_only_sound() {
    let (_station, address) = station("127.0.0.1:1");
    let (engine, _audio) = app(&address, PASSWORD, Quality::Normal);
    let status = wait(&engine, "the reason", |s| {
        matches!(s.connection, Connection::Retrying(_))
    });
    let words = format!("{:?}", status.connection);
    assert!(words.contains("has no radio"), "{words}");
    drop(engine);

    let (_station, address) = station(&radio());
    let (engine, _audio) = app(&address, PASSWORD, Quality::Normal);
    wait(&engine, "the whistle", hears);
    let folder = std::env::temp_dir().join(format!("psdr-remote-{}", std::process::id()));
    engine.record_signal(Some(folder.clone()));
    let start = Instant::now();
    let error = loop {
        if let Some(error) = engine.take_record_error() {
            break error;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(error.contains("Record the sound"), "{error}");
    engine.record_sound(Some((folder.clone(), perfect_sdr_engine::Format::Wav)));
    let status = wait(&engine, "a second of sound", |s| {
        s.sound_file.as_ref().is_some_and(|f| f.seconds > 1.0)
    });
    engine.record_sound(None);
    assert!(status.signal_file.is_none());
    drop(engine);
    std::fs::remove_dir_all(folder).unwrap();
}
