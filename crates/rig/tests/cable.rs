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

#[track_caller]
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
    assert!(listen(&rig, &cable, Duration::from_millis(200)).is_empty());

    cable.listen(true);
    listen(&rig, &cable, Duration::from_millis(300));
    let sound = listen(&rig, &cable, Duration::from_secs(4));
    let seconds = sound.len() as f64 / RECEIVES;
    assert!((3.5..4.5).contains(&seconds), "{seconds}");
    let hz = ups(&sound) / seconds;
    assert!((980.0..1_020.0).contains(&hz), "{hz}");
    let loudest = sound.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!((0.25..0.4).contains(&loudest), "no answer in it: {loudest}");
    assert_eq!((cable.take().0, cable.problem()), (RECEIVES, None));

    rig.set_frequency(14_074_000.0);
    wait(&rig, |s| s.settled && s.frequency == Some(14.074e6));
    assert!(!listen(&rig, &cable, Duration::from_millis(200)).is_empty());

    cable.listen(false);
    listen(&rig, &cable, Duration::from_millis(500));
    assert!(listen(&rig, &cable, Duration::from_millis(200)).is_empty());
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
        let time = radio.released.unwrap() - radio.keyed.unwrap();
        let rate = radio.sent.len() as f64 / time.as_secs_f64();
        // Never faster than the radio plays it. How exact the pace is, is measured where the breaks of a busy
        // computer can be told from it, in `the_pace_is_that_of_the_radio`: such a break is not made up for, so here
        // it only shows as fewer samples a second.
        assert!(
            (0.5..1.1).contains(&(rate / SENDS)),
            "{rate} samples a second"
        );
        // Nothing was asked meanwhile, or it would have ended early.
        assert!(radio.sent.starts_with(b"US"));
        // Every sample has arrived, once and in its place. Where this test was late with the next ones there is
        // silence in between, which is a zero, so the zeros of the tone are left out too.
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
        // Hardly any silence at that: all of it would be about 3 % of two seconds here.
        let silence = radio.sent.len() - 2 - given.len();
        assert!(silence < 4_000, "{silence} samples of silence");
    }
    // It listens again.
    listen(&rig, &cable, Duration::from_millis(600));
    assert!(listen(&rig, &cable, Duration::from_millis(300)).len() > 1_500);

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
    listen(&rig, &cable, Duration::from_millis(600));
    assert!(!listen(&rig, &cable, Duration::from_millis(200)).is_empty());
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
    listen(&rig, &cable, Duration::from_millis(200));
    assert!(radio.lock().unwrap().sent.len() > 1_000);
    rig.close();
    std::thread::sleep(Duration::from_millis(300));
    let radio = radio.lock().unwrap();
    assert!(radio.released.is_some());
    assert_eq!(radio.told.last().unwrap(), "UA0");
    assert!(cable.problem().unwrap().contains("not connected"));
}

#[test]
fn old_firmware_is_named_as_the_reason() {
    let (rig, cable, radio) = connect(true);
    wait(&rig, |s| s.settled);
    cable.listen(true);
    let end = Instant::now() + Duration::from_secs(9);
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
    let end = Instant::now() + Duration::from_secs(3);
    while cable.problem().is_none() {
        assert!(Instant::now() < end && !rig.status().sending);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!radio.lock().unwrap().told.iter().any(|t| t == "TX0"));
    // Everything else goes on.
    assert_eq!(rig.status().connection, Connection::Connected);
}
