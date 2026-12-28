// SPDX-License-Identifier: MPL-2.0

//! Several channels of one radio, each heard and recorded for itself.

mod spy;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use perfect_sdr_engine::{
    Channel, ChannelRecording, ChannelState, Engine, Format, Listening, Mode, Processing, Settings,
};

const STATION: f64 = 145.5e6;

fn radio() -> Engine {
    let server = spy::Server {
        station: STATION,
        rate: 2_400_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    let (engine, _) = Engine::start(Settings::default());
    engine.only_channels(true);
    engine.set_mode(Mode::Nfm);
    engine.set_sample_rate(2_400_000, false);
    engine.set_center(STATION + 200e3);
    engine.set_frequency(STATION);
    engine.connect(&server.start().0);
    engine
}

fn nfm(frequency: f64) -> Listening {
    Listening {
        frequency,
        shift: 0.0,
        mode: Mode::Nfm,
        squelch_db: None,
        processing: Processing::default(),
    }
}

fn wait(channel: &Channel, what: &str, done: impl Fn(&ChannelState) -> bool) -> ChannelState {
    let start = Instant::now();
    loop {
        let state = channel.state();
        if done(&state) {
            return state;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{what}: {state:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("psdr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn files(folder: &std::path::Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .map(|e| e.file_name().into_string().unwrap())
        .collect()
}

fn recording(folder: &PathBuf, only_signals: bool) -> Option<ChannelRecording> {
    Some(ChannelRecording {
        folder: folder.clone(),
        label: "Plan/1".into(),
        format: Format::Wav,
        only_signals,
    })
}

#[test]
fn channels_hear_different_things_at_the_same_time() {
    let engine = radio();
    let mut station = engine.open_channel(nfm(STATION));
    let nothing = engine.open_channel(nfm(STATION + 400e3));
    let outside = engine.open_channel(nfm(435e6));
    wait(&station, "the whistle", |s| s.level_db > -40.0);
    let state = wait(&nothing, "noise", |s| s.received);
    assert!(state.level_db < -50.0, "{state:?}");
    assert!(!outside.state().received);
    // Shortly after tuning there is silence.
    std::thread::sleep(Duration::from_millis(400));
    station.hear();
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(400));
    let sound = station.hear();
    let seconds = sound.len() as f64 / 48e3;
    let passed = start.elapsed().as_secs_f64();
    assert!((0.2..passed + 0.2).contains(&seconds), "{seconds} s");
    // A tone of 1000 Hz crosses zero upwards so often.
    let ups = sound
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    assert!(
        (ups as f64 / seconds - 1000.0).abs() < 60.0,
        "{ups} in {seconds} s"
    );

    // One of them moves without the others noticing, and the band can move away from it.
    nothing.listen(nfm(STATION));
    wait(&nothing, "the whistle too", |s| s.level_db > -40.0);
    engine.set_center(435e6);
    wait(&outside, "the other band", |s| s.received);
    wait(&station, "the station is gone", |s| !s.received);
}

#[test]
fn follows_a_signal_that_moves() {
    let engine = radio();
    let channel = engine.open_channel(nfm(STATION - 60e3));
    let state = wait(&channel, "noise", |s| s.received);
    assert!(state.level_db < -50.0, "{state:?}");
    channel.listen(Listening {
        shift: 60e3,
        ..nfm(STATION - 60e3)
    });
    wait(&channel, "the whistle", |s| s.level_db > -40.0);
}

#[test]
fn records_several_channels_and_leaves_out_silence() {
    let engine = radio();
    let folder = folder("channels");
    let (station, silence) = (
        engine.open_channel(nfm(STATION)),
        engine.open_channel(nfm(STATION + 400e3)),
    );
    let always = engine.open_channel(nfm(STATION - 400e3));
    let moving = engine.open_channel(nfm(STATION - 200e3));
    wait(&station, "the whistle", |s| s.level_db > -40.0);
    wait(&moving, "noise", |s| s.received);
    let squelch = Listening {
        squelch_db: Some(-45.0),
        ..nfm(STATION)
    };
    station.listen(squelch);
    for (channel, only_signals) in [
        (&station, true),
        (&silence, true),
        (&always, false),
        (&moving, true),
    ] {
        channel.record(recording(&folder, only_signals));
    }
    let long = |s: &ChannelState| s.file.as_ref().is_some_and(|f| f.seconds > 1.5);
    wait(&station, "a recording", long);
    wait(&always, "a recording of noise", long);
    assert!(silence.state().file.is_none());
    assert!(moving.state().file.is_none());
    // The noise is known by now, so that a signal opens it.
    moving.listen(nfm(STATION));
    wait(&moving, "a signal", |s| s.file.is_some());
    // Another frequency is another file.
    moving.listen(nfm(STATION + 300.0));
    wait(&moving, "the second file", |s| {
        s.files == 1 && s.file.is_some()
    });

    station.record(None);
    wait(&station, "the end", |s| s.file.is_none());
    drop((station, silence, always, moving));
    let start = Instant::now();
    while files(&folder).len() < 4 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(20));
    }
    let names = files(&folder);
    assert_eq!(names.len(), 4, "{names:?}");
    let named = |part: &str| names.iter().filter(|n| n.contains(part)).count();
    assert_eq!(
        (named("_145500000Hz_NFM_Plan1"), named("_145100000Hz_")),
        (2, 1),
        "{names:?}"
    );
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn says_why_it_cannot_record() {
    let engine = radio();
    let channel = engine.open_channel(nfm(STATION));
    wait(&channel, "the whistle", |s| s.level_db > -40.0);
    let file = folder("no-folder");
    std::fs::write(&file, "in the way").unwrap();
    channel.record(recording(&file, false));
    let state = wait(&channel, "the problem", |s| s.problem.is_some());
    assert!(state.file.is_none());
    std::fs::remove_file(file).unwrap();
}

#[test]
fn a_channel_goes_back_in_time_alone() {
    let engine = radio();
    engine.set_history(Duration::from_secs(30), Duration::ZERO);
    let station = engine.open_channel(nfm(STATION));
    let other = engine.open_channel(nfm(435e6));
    wait(&station, "the whistle", |s| s.level_db > -40.0);
    let heard = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    engine.set_center(435e6);
    wait(&station, "the station is gone", |s| !s.received);

    // One second after it was heard first, the band was still there.
    station.rewind(Some(heard.elapsed() - Duration::from_millis(500)));
    let state = wait(&station, "the whistle again", |s| s.level_db > -40.0);
    assert!(state.ago.is_some_and(|ago| ago > Duration::from_secs(1)));
    let other = wait(&other, "the other band", |s| s.received);
    assert_eq!(other.ago, None);
    station.rewind(None);
    wait(&station, "the present", |s| !s.received && s.ago.is_none());
    // What is recorded stays in the present.
    let folder = folder("rewound");
    station.record(recording(&folder, false));
    station.rewind(Some(Duration::from_secs(2)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(station.state().ago, None);
    drop((station, engine));
    let _ = std::fs::remove_dir_all(&folder);
}
