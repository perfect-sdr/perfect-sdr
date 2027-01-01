// SPDX-License-Identifier: MPL-2.0

//! The whole way: a made-up radio, the station beside it, and the engine of the app that uses it over the network.

#[path = "../../../crates/engine/tests/spy/mod.rs"]
mod spy;

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use perfect_sdr_engine::{
    Access, AudioReceiver, Connection, Engine, Examination, Gain, HEARD_STEP, Mode, Progress,
    Quality, Settings, Status,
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
        radios: vec![radio.into()],
        ..Config::default()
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
        ..Default::default()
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
fn several_devices_listen_and_one_moves_the_band() {
    let (station, address) = station(&radio());
    let (first, _a) = app(&address, PASSWORD, Quality::Normal);
    wait(&first, "the first", hears);
    let (second, _b) = app(&address, PASSWORD, Quality::High);
    let share = |s: &Status| s.station.clone().and_then(|s| s.share).unwrap_or_default();
    wait(&second, "the second", hears);
    let status = wait(&first, "company", |s| share(s).guests == 2);
    assert!(share(&status).holds && hears(&status));
    assert_eq!(station.guests(), ["Test"], "each name once");
    assert!(!share(&second.status()).holds);

    // Inside of the band each has a frequency of their own.
    second.set_frequency(STATION - 100e3);
    let status = wait(&second, "silence", |s| s.level_db < -50.0);
    assert_eq!(status.settings.frequency, STATION - 100e3);
    std::thread::sleep(Duration::from_millis(300));
    assert!(hears(&first.status()));
    assert_eq!(first.status().settings.frequency, STATION);

    // Outside of it only the one who holds the band can go.
    second.set_frequency(435e6);
    let status = wait(&second, "the refusal", |s| share(s).refused == 1);
    assert_eq!(status.settings.frequency, STATION - 100e3);
    assert!(hears(&first.status()));
    second.take_band();
    wait(&second, "the band", |s| share(s).holds);
    wait(&first, "the loss of it", |s| !share(s).holds);
    second.set_frequency(435e6);
    wait(&second, "the other band", |s| {
        (s.settings.center - 435e6).abs() < 2e6
    });
    wait(&first, "the other band", |s| s.settings.center > 400e6);

    // Who is left gets the band.
    drop(second);
    wait(&first, "the band again", |s| {
        share(s).holds && share(s).guests == 1
    });
    first.set_frequency(STATION);
    wait(&first, "the whistle", hears);
}

#[test]
fn a_station_has_several_radios() {
    let station = Station::start(&Config {
        password: PASSWORD.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec!["127.0.0.1:1".into(), radio()],
        ..Default::default()
    })
    .unwrap();
    let address = format!("station://{}", station.address());
    // The first one does not work. That does not disturb the second.
    let (first, _a) = app(&address, PASSWORD, Quality::Normal);
    let status = wait(&first, "the list", |s| {
        s.station.as_ref().is_some_and(|s| s.radios.len() == 2)
    });
    let known = status.station.unwrap();
    assert_eq!(known.radio, known.radios[0].id);
    let (second, _b) = app(
        &perfect_sdr_engine::with_radio(&address, &known.radios[1].id),
        PASSWORD,
        Quality::Normal,
    );
    wait(&second, "the second radio", hears);
    // Windows takes a few seconds to say that nobody listens at a port.
    wait(&first, "the first radio is missed", |s| {
        matches!(s.connection, Connection::Retrying(_))
    });

    let (third, _c) = app(&format!("{address}?radio=none"), PASSWORD, Quality::Normal);
    let status = wait(&third, "the refusal", |s| {
        matches!(s.connection, Connection::Lost(_) | Connection::Retrying(_))
    });
    let words = format!("{:?}", status.connection);
    assert!(words.contains("does not have this radio"), "{words}");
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

/// On the computer of the station the app gets the raw signal, so that everything works as with a radio of its own.
#[test]
fn on_the_same_computer_all_of_the_band_comes_over() {
    let (_station, address) = station(&radio());
    let (engine, mut audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        volume: 1.0,
        ..Default::default()
    });
    engine.set_access(Access {
        password: PASSWORD.into(),
        // It does not matter for the raw signal.
        quality: Quality::Low,
        is_here: true,
        ..Default::default()
    });
    engine.set_frequency(STATION);
    engine.set_history(Duration::from_secs(5), Duration::ZERO);
    engine.connect(&address);
    wait(&engine, "the whistle", hears);
    std::thread::sleep(Duration::from_millis(1500));
    assert!((900.0..1100.0).contains(&tone(&engine)));
    let picture = engine.take_spectra().pop().unwrap();
    assert!(picture.levels.len() > Quality::Low.picture().0);

    let _ = audio.read_chunk(audio.slots()).map(|c| c.commit_all());
    let past = Instant::now() - Duration::from_secs(1);
    engine.rewind(Some(past));
    let status = wait(&engine, "the past", |s| s.past.is_some());
    assert!(status.past.unwrap().elapsed() > Duration::from_millis(500));
    wait(&engine, "the whistle of the past", |_| {
        audio.slots() > 9_600
    });
    engine.rewind(None);

    engine.examine(Some((STATION - 10e3, STATION + 10e3)));
    let start = Instant::now();
    let is_found = |e: Examination| matches!(e.progress, Progress::Found(_));
    while !engine.examination().is_some_and(is_found) {
        assert!(start.elapsed() < Duration::from_secs(20), "measured");
        std::thread::sleep(Duration::from_millis(50));
    }

    let folder = std::env::temp_dir().join(format!("psdr-here-{}", std::process::id()));
    engine.record_signal(Some(folder.clone()));
    wait(&engine, "a file", |_| {
        let mut files = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        // The folder itself still says 0 on Windows while a file is written.
        files.any(|f| std::fs::metadata(f.path()).is_ok_and(|m| m.len() > 1_000_000))
    });
    engine.record_signal(None);

    // The band moves, and its samples with it.
    engine.set_center(STATION + 300e3);
    engine.set_frequency(STATION);
    std::thread::sleep(Duration::from_millis(500));
    wait(&engine, "the whistle in another band", hears);
    // The whistle is in both bands, so it is heard before the first picture of the new one has come.
    wait(&engine, "the picture of the other band", |_| {
        let pictures = engine.take_spectra();
        pictures.iter().any(|p| p.center > STATION + 100e3)
    });
    let _ = std::fs::remove_dir_all(&folder);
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
        radios: vec![radio],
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

/// A new device asks, the owner says yes on a device that listens, and the new one comes in with a code of its own.
#[test]
fn the_owner_lets_a_new_device_in_without_the_password() {
    use perfect_sdr_engine::knock;
    let (_station, address) = station(&radio());
    let about = |name: &str| perfect_sdr_remote::About {
        name: name.into(),
        ..Default::default()
    };
    // Nobody is there who could say yes.
    assert!(knock(&address, about("Phone"), None).is_err());

    let (owner, _audio) = app(&address, PASSWORD, Quality::Normal);
    wait(&owner, "the whistle", hears);
    let knocks = |s: &Status| s.station.clone().map(|s| s.knocks).unwrap_or_default();
    let asks = |name: &str| {
        let start = Instant::now();
        // The station has to see the owner first.
        loop {
            match knock(&address, about(name), None) {
                Ok(knocking) => return knocking,
                Err(e) => assert!(start.elapsed() < Duration::from_secs(10), "{e}"),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    // Sent away.
    let knocking = asks("Phone");
    let seen = wait(&owner, "nobody asks", |s| !knocks(s).is_empty());
    let seen = knocks(&seen).remove(0);
    assert_eq!(
        (seen.name.as_str(), &seen.code),
        ("Phone", &knocking.code().to_string())
    );
    owner.admit(seen.id, false);
    assert!(
        knocking
            .wait()
            .unwrap_err()
            .to_string()
            .contains("did not let")
    );
    wait(&owner, "it still asks", |s| knocks(s).is_empty());

    // Somebody who was let in by name cannot let others in.
    let anna = perfect_sdr_remote::dial(
        &address,
        PASSWORD,
        perfect_sdr_remote::About {
            office: true,
            ..about("Desk")
        },
    );
    let (mut desk, _) = anna.unwrap();
    desk.say(perfect_sdr_remote::Message::Ask(perfect_sdr_remote::Ask {
        number: 1,
        what: "add_user".into(),
        with: serde_json::json!({"name": "Anna", "rights": {"tunes": true, "records": true, "transmits": true}}),
    }));
    let code = loop {
        if let perfect_sdr_remote::Message::Answer(answer) = desk.hear().unwrap() {
            break answer.result.unwrap()["code"].as_str().unwrap().to_string();
        }
    };
    let (guest, _guest_audio) = app(&address, &code, Quality::Normal);
    wait(&guest, "the whistle for Anna", hears);
    let knocking = asks("Phone");
    let seen = wait(&owner, "nobody asks again", |s| !knocks(s).is_empty());
    let seen = knocks(&seen).remove(0);
    assert!(knocks(&guest.status()).is_empty());
    guest.admit(seen.id, true);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(knocks(&owner.status()).len(), 1);

    // Let in by the owner.
    owner.admit(seen.id, true);
    let own = knocking.wait().unwrap();
    assert!(own.starts_with("Phone/"), "{own}");
    let (phone, _phone_audio) = app(&address, &own, Quality::Low);
    let status = wait(&phone, "the whistle for the phone", hears);
    let info = status.station.unwrap();
    assert_eq!(info.user, "Phone");
    assert!(info.rights.tunes && info.rights.records && info.rights.transmits);
    // The phone is no owner either.
    assert!(info.knocks.is_empty());
}
