// SPDX-License-Identifier: MPL-2.0

//! The whole chain with a SpyServer.

mod spy;

use std::time::{Duration, Instant};

use perfect_sdr_engine::{Connection, Engine, Gain, Mode, Settings, Status};
use spy::Server;

const STATION: f64 = 145.5e6;

fn wait(engine: &Engine, what: &str, done: impl Fn(&Status) -> bool) -> Status {
    let start = Instant::now();
    loop {
        let status = engine.status();
        if done(&status) {
            return status;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{what}: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn hears(status: &Status) -> bool {
    status.connection == Connection::Connected && (-40.0..-20.0).contains(&status.level_db)
}

#[test]
fn receives_from_a_server_that_can_be_tuned() {
    let server = Server {
        station: STATION,
        rate: 2_400_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    let (address, asked) = server.start();
    let (engine, _audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        ..Default::default()
    });
    engine.set_sample_rate(2_400_000, true);
    engine.set_frequency(STATION);
    engine.connect(&address);
    let status = wait(&engine, "the station", hears);
    // The network of the owner is not used more than needed.
    assert_eq!(status.settings.sample_rate, 720_000);
    assert_eq!(status.settings.width, Some(600_000));
    assert_eq!(status.receiver.unwrap().range, (24e6, 1800e6));
    wait(&engine, "full speed", |s| (0.9..1.1).contains(&s.delivery));

    engine.set_frequency(435e6);
    wait(&engine, "nothing there", |s| s.level_db < -50.0);
    engine.set_sample_rate(2_400_000, false);
    engine.set_frequency(STATION);
    let status = wait(&engine, "again", hears);
    assert_eq!(status.settings.sample_rate, 2_400_000);

    engine.set_gain(Gain::Step(7));
    engine.set_gain(Gain::Auto);
    engine.disconnect();
    let gains = || -> Vec<u32> {
        let asked = asked.lock().unwrap();
        asked.iter().filter(|a| a.0 == 2).map(|a| a.1).collect()
    };
    let start = Instant::now();
    while gains().len() < 2 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(gains(), [7, 5], "the gain is as it was");
}

/// Otherwise the filters and the volume control would keep it, and there would be no sound until the next start.
#[test]
fn hears_again_after_broken_samples() {
    let server = Server {
        station: STATION,
        rate: 2_400_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    let (address, _) = server.start_broken();
    let (engine, mut audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        ..Default::default()
    });
    engine.set_frequency(STATION);
    engine.connect(&address);
    wait(&engine, "the station", hears);
    std::thread::sleep(Duration::from_millis(800));
    while audio.pop().is_ok() {}
    let limit = Instant::now() + Duration::from_secs(10);
    let mut loudest = 0.0f32;
    while loudest < 0.01 {
        assert!(Instant::now() < limit, "it stays silent");
        std::thread::sleep(Duration::from_millis(100));
        while let Ok(x) = audio.pop() {
            assert!(x.is_finite());
            loudest = loudest.max(x.abs());
        }
    }
}

#[test]
fn stays_in_the_band_of_the_owner() {
    let server = Server {
        station: STATION,
        rate: 1_440_000,
        range: (0, 1_700_000_000),
        fixed: Some(145_400_000),
    };
    let (address, asked) = server.start();
    let (engine, _audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        ..Default::default()
    });
    engine.set_sample_rate(2_400_000, true);
    engine.set_frequency(100e6);
    engine.connect(&address);
    let range = |s: &Status| s.receiver.as_ref().map(|r| r.range);
    let status = wait(&engine, "the range", |s| {
        range(s) == Some((144.68e6, 146.12e6)) && s.settings.center == 145.04e6
    });
    assert!(status.receiver.unwrap().gain_is_fixed);
    engine.set_frequency(STATION);
    wait(&engine, "the station", hears);
    // Near the edge the band does not go on.
    engine.set_frequency(146.1e6);
    let status = wait(&engine, "the edge", |s| s.settings.frequency == 146.1e6);
    assert_eq!(status.settings.center, 145.76e6);
    engine.set_gain(Gain::Step(7));
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        asked.lock().unwrap().iter().all(|a| a.0 != 2),
        "the gain belongs to the owner"
    );
}

/// The samples are made faster than the server sends them, but what is empty then is no part of the band.
#[test]
fn shows_only_the_part_of_the_band_that_arrives() {
    let server = Server {
        station: STATION,
        rate: 96_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    let (address, _) = server.start();
    let (engine, _audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        ..Default::default()
    });
    engine.set_frequency(STATION);
    engine.connect(&address);
    let status = wait(&engine, "the station", hears);
    assert!(status.settings.sample_rate > 400_000);
    engine.take_spectra();
    std::thread::sleep(Duration::from_millis(500));
    let frame = engine.take_spectra().pop().expect("a spectrum");
    assert!((95_000..97_500).contains(&frame.sample_rate));
    let mut levels = frame.levels;
    levels.sort_by(f32::total_cmp);
    let (quiet, usual) = (levels[levels.len() / 10], levels[levels.len() / 2]);
    assert!(usual - quiet < 15.0, "{quiet} {usual}");
}
