// SPDX-License-Identifier: MPL-2.0

//! The sound of a made-up (tr)uSDX on the line that also carries its commands.

#[path = "radios/usdx.rs"]
mod usdx;

use std::sync::Arc;
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Cable, Connection, Mode, Place, Rig, Status, definition};
use usdx::{RECEIVES, SENDS, Shared, tone};

fn connect(is_old: bool) -> (Rig, Arc<Cable>, Shared) {
    let (host, radio) = usdx::serve(tone(1_000.0), is_old);
    let rig = Rig::connect(Address::Radio {
        radio: definition("usdx").unwrap(),
        place: Place::Network {
            host,
            user: String::new(),
            password: String::new(),
        },
        civ: None,
    });
    let cable = rig.cable().unwrap();
    (rig, cable, radio)
}

/// Only how long a loop goes on before it gives up. A computer that is busy with other tests may need much of it.
const PATIENCE: Duration = Duration::from_secs(60);

#[track_caller]
fn wait(rig: &Rig, wanted: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + PATIENCE;
    loop {
        let status = rig.status();
        if wanted(&status) {
            return status;
        }
        assert!(Instant::now() < end, "still {status:?}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Listens for so long, while the program goes on as usual.
fn listen(rig: &Rig, cable: &Cable, time: Duration) -> Vec<f32> {
    let (end, mut all) = (Instant::now() + time, Vec::new());
    while Instant::now() < end {
        rig.status();
        all.extend(cable.take().1);
        std::thread::sleep(Duration::from_millis(5));
    }
    all
}

/// Listens until there are so many samples. Also tells the longest time this test itself was away between two looks:
/// sound that nobody fetches for a second is forgotten, which then is no fault of the program.
#[track_caller]
fn gather(rig: &Rig, cable: &Cable, count: usize) -> (Vec<f32>, Duration) {
    let (begin, mut all) = (Instant::now(), Vec::new());
    let (mut last, mut away) = (Instant::now(), Duration::ZERO);
    while all.len() < count {
        assert!(begin.elapsed() < PATIENCE, "only {} samples", all.len());
        rig.status();
        all.extend(cable.take().1);
        (away, last) = (away.max(last.elapsed()), Instant::now());
        std::thread::sleep(Duration::from_millis(5));
    }
    (all, away)
}

/// Waits until nothing is heard any more.
#[track_caller]
fn silence(rig: &Rig, cable: &Cable) {
    let begin = Instant::now();
    while !listen(rig, cable, Duration::from_millis(200)).is_empty() {
        assert!(begin.elapsed() < PATIENCE, "it goes on sending its sound");
    }
}

/// Waits for what the made-up radio is to do.
#[track_caller]
fn until(radio: &Shared, what: &str, done: impl Fn(&usdx::Radio) -> bool) {
    let begin = Instant::now();
    while !done(&radio.lock().unwrap()) {
        assert!(begin.elapsed() < PATIENCE, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ups(sound: &[f32]) -> f64 {
    sound
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count() as f64
}

#[test]
fn sound_and_commands_share_the_cable() {
    let (rig, cable, radio) = connect(false);
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.connection, Connection::Connected);
    assert_eq!(status.frequency, Some(7.074e6));
    assert_eq!(status.mode.unwrap().like, Some(Mode::Usb));
    // Nobody listens, so it was told to be silent.
    silence(&rig, &cable);

    cable.listen(true);
    listen(&rig, &cable, Duration::from_millis(300));
    let (sound, away) = gather(&rig, &cable, 4 * RECEIVES as usize);
    let seconds = sound.len() as f64 / RECEIVES;
    let hz = ups(&sound) / seconds;
    assert!((980.0..1_020.0).contains(&hz), "{hz}");
    let loudest = sound.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!((0.25..0.4).contains(&loudest), "no answer in it: {loudest}");
    // Nothing is lost and nothing comes twice, also where an answer lay in between: each sample follows the one
    // before it as in the tone of the radio.
    let tone = tone(1_000.0);
    let mut pairs = std::collections::HashSet::new();
    for i in 0..tone.len() {
        pairs.insert((tone[i], tone[(i + 1) % tone.len()]));
    }
    let byte = |x: f32| (x * 128.0 + 128.0).round() as u8;
    let breaks = sound
        .windows(2)
        .filter(|w| !pairs.contains(&(byte(w[0]), byte(w[1]))))
        .count();
    if away < Duration::from_millis(500) {
        assert_eq!(breaks, 0, "of {} samples", sound.len());
    }
    assert_eq!(cable.problem(), None);
    // By then it has counted how many samples a second has, which needs three seconds of them.
    let begin = Instant::now();
    while cable.take().0 != RECEIVES {
        assert!(begin.elapsed() < PATIENCE);
        listen(&rig, &cable, Duration::from_millis(50));
    }

    rig.set_frequency(14_074_000.0);
    wait(&rig, |s| s.settled && s.frequency == Some(14.074e6));
    cable.take();
    gather(&rig, &cable, 1_000);

    cable.listen(false);
    silence(&rig, &cable);
    assert_eq!(
        radio
            .lock()
            .unwrap()
            .told
            .iter()
            .filter(|t| *t == "UA1")
            .count(),
        1
    );
}

#[test]
fn it_transmits_what_it_is_given() {
    let (rig, cable, radio) = connect(false);
    wait(&rig, |s| s.settled);
    cable.listen(true);
    listen(&rig, &cable, Duration::from_millis(300));
    cable.prepare(true);
    assert!(rig.key(true, true).is_err(), "keyed without being allowed");
    rig.allow_sending(true);
    rig.key(true, true).unwrap();
    let status = wait(&rig, |s| s.keyed);
    assert!(status.sending && status.frequency == Some(7.074e6));

    // Two seconds, with every loudness there is.
    let tone: Vec<f32> = (0..2 * SENDS as usize)
        .map(|i| (std::f64::consts::TAU * 1_500.0 * i as f64 / SENDS).sin() as f32)
        .collect();
    let mut left = tone.clone();
    while !left.is_empty() {
        let count = cable.room().min(left.len());
        cable.give(&left.drain(..count).collect::<Vec<_>>());
        assert!(rig.status().keyed);
        std::thread::sleep(Duration::from_millis(5));
    }
    while !cable.is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    std::thread::sleep(Duration::from_millis(100));
    cable.prepare(false);
    rig.stop_sending();
    wait(&rig, |s| !s.sending);
    {
        let radio = radio.lock().unwrap();
        // How fast it leaves is measured without a clock of this computer, in `the_pace_is_that_of_the_radio`.
        // Nothing was asked meanwhile, or it would have ended early.
        assert!(radio.sent.starts_with(b"US"));
        // Every sample has arrived, once and in its place. Where this test was late with the next ones there is
        // silence in between, which is a zero, so the zeros of the tone are left out too. How much of it depends on this
        // computer alone. That none comes while sound waits is tested in `the_pace_is_that_of_the_radio`.
        let loud =
            |bytes: &[u8]| -> Vec<u8> { bytes.iter().copied().filter(|b| *b != 128).collect() };
        let given: Vec<u8> = tone
            .iter()
            .map(|x| (x * 127.0 + 128.0).round() as u8)
            .collect();
        assert!(!given.contains(&b';'));
        assert!(
            loud(&radio.sent[2..]) == loud(&given),
            "something is lost or added"
        );
    }
    // It listens again.
    cable.take();
    gather(&rig, &cable, 1_500);

    // Its own microphone needs the sound of the cable to be off.
    rig.key(true, false).unwrap();
    wait(&rig, |s| s.keyed);
    // It stays off until the end, or the microphone would be cut off.
    listen(&rig, &cable, Duration::from_millis(1_500));
    assert!(rig.status().sending);
    {
        let radio = radio.lock().unwrap();
        let last = |what: &str| radio.told.iter().rposition(|t| t == what);
        assert!(last("UA0") < last("TX0") && last("UA1") < last("UA0"));
    }
    rig.stop_sending();
    wait(&rig, |s| !s.sending);
    cable.take();
    gather(&rig, &cable, 1_000);
}

#[test]
fn it_is_let_go_when_the_program_ends() {
    let (rig, cable, radio) = connect(false);
    wait(&rig, |s| s.settled);
    cable.prepare(true);
    rig.allow_sending(true);
    rig.key(true, true).unwrap();
    wait(&rig, |s| s.keyed);
    // It takes sound without anybody listening too.
    until(&radio, "it gets no sound", |r| r.sent.len() > 1_000);
    rig.close();
    until(&radio, "it is not let go", |r| {
        r.released.is_some() && r.told.last().is_some_and(|t| t == "UA0")
    });
    assert!(cable.problem().unwrap().contains("not connected"));
}

#[test]
fn old_firmware_is_named_as_the_reason() {
    let (rig, cable, radio) = connect(true);
    wait(&rig, |s| s.settled);
    cable.listen(true);
    let end = Instant::now() + PATIENCE;
    while cable.problem().is_none() {
        assert!(Instant::now() < end);
        listen(&rig, &cable, Duration::from_millis(50));
    }
    assert!(cable.problem().unwrap().contains("firmware"));
    cable.listen(false);
    // It would take the samples for commands, so it is not even keyed.
    cable.prepare(true);
    assert_eq!(cable.problem(), None);
    rig.allow_sending(true);
    rig.key(true, true).unwrap();
    let end = Instant::now() + PATIENCE;
    while cable.problem().is_none() {
        assert!(Instant::now() < end && !rig.status().sending);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!radio.lock().unwrap().told.iter().any(|t| t == "TX0"));
    // Everything else goes on.
    assert_eq!(rig.status().connection, Connection::Connected);
}
