// SPDX-License-Identifier: MPL-2.0

//! The wires of a made-up serial port, with the time of each change. Our own decoders read what they key.

use std::f64::consts::TAU;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::digital::{Mode, Receiver};
use perfect_sdr_dsp::morse::Decoder;
use perfect_sdr_dsp::{AUDIO_RATE, CW_PITCH, Complex32};
use perfect_sdr_rig::{
    Connection, CwLine, Fsk, FskPin, KeyClock, KeyLine, KeyerStatus, Line, LinePort, Lines,
    MorseStyle,
};

type Changes = Arc<Mutex<Vec<(Instant, Line, bool)>>>;

fn lines(cw: CwLine, fsk: Line, ptt: Option<Line>) -> Lines {
    Lines {
        port: LinePort::Own("made up".into()),
        cw,
        fsk: FskPin::Line(fsk),
        ptt,
    }
}

/// A keyer that may send, and what its wires do. Switching a wire on that is on is no change.
fn keyer(lines: Lines) -> (KeyLine, Changes) {
    keyer_with(lines, KeyClock::default())
}

/// What is decoded needs exact times, which a busy computer does not keep.
fn exact_keyer(lines: Lines) -> (KeyLine, Changes) {
    keyer_with(lines, KeyClock::made_up())
}

fn keyer_with(lines: Lines, clock: KeyClock) -> (KeyLine, Changes) {
    let changes = Changes::default();
    let noted = changes.clone();
    let mut now = [false; 2];
    let time = clock.clone();
    let keyer = KeyLine::over_with(
        lines,
        Box::new(move |line, on| {
            let place = &mut now[usize::from(line == Line::Rts)];
            if std::mem::replace(place, on) != on {
                noted.lock().unwrap().push((time.now(), line, on));
            }
            Ok(())
        }),
        clock,
    );
    until(&keyer, |s| s.connection == Connection::Connected);
    keyer.allow_sending(true);
    (keyer, changes)
}

#[track_caller]
fn until(keyer: &KeyLine, done: impl Fn(&KeyerStatus) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done(&keyer.status()) {
        assert!(Instant::now() < end, "{:?}", keyer.status());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether the wire was on, for every sample of the sound and half a second more on both sides.
fn levels(changes: &Changes, line: Line) -> Vec<bool> {
    let changes = changes.lock().unwrap();
    let begin = changes[0].0 - Duration::from_millis(500);
    let end = changes[changes.len() - 1].0 + Duration::from_millis(1500);
    let place = |at: Instant| (at - begin).as_secs_f64() * f64::from(AUDIO_RATE);
    let (mut levels, mut on) = (Vec::new(), false);
    for (at, _, now) in changes.iter().filter(|c| c.1 == line) {
        levels.resize(place(*at) as usize, on);
        on = *now;
    }
    levels.resize(place(end) as usize, on);
    levels
}

fn read_morse(changes: &Changes, line: Line) -> String {
    let mut phase = 0.0f64;
    let sound = levels(changes, line).into_iter().map(|on| {
        phase += TAU * CW_PITCH / f64::from(AUDIO_RATE);
        if on { 0.5 * phase.sin() as f32 } else { 0.0 }
    });
    let sound: Vec<f32> = sound.collect();
    let mut decoder = Decoder::new();
    sound.chunks(960).for_each(|part| decoder.process(part));
    decoder.process(&vec![0.0; 3 * AUDIO_RATE as usize]);
    decoder.reading().text.clone()
}

fn read_teletype(changes: &Changes, line: Line, name: &str, is_reversed: bool) -> String {
    let mut phase = 0.0f64;
    let sound = levels(changes, line).into_iter().map(|on| {
        // Mark, the wire without a voltage, is the higher tone in the upper sideband.
        let hz = if on != is_reversed { 1_415.0 } else { 1_585.0 };
        phase += TAU * hz / f64::from(AUDIO_RATE);
        Complex32::new(phase.cos() as f32, phase.sin() as f32)
    });
    let sound: Vec<Complex32> = sound.collect();
    let mode = Mode::from_label(name).unwrap();
    let mut receiver = Receiver::new(mode, 1_500.0, false);
    sound.chunks(960).for_each(|part| receiver.process(part));
    receiver.reading().text.clone()
}

fn is_off(changes: &Changes) -> bool {
    let changes = changes.lock().unwrap();
    [Line::Dtr, Line::Rts].iter().all(|line| {
        let last = changes.iter().rev().find(|c| c.1 == *line);
        last.is_none_or(|c| !c.2)
    })
}

/// Waits until a wire is on. A fixed time would end before a busy computer has begun, or in a pause of the code.
#[track_caller]
fn key_down(changes: &Changes, what: &str) {
    let end = Instant::now() + Duration::from_secs(30);
    while is_off(changes) {
        assert!(Instant::now() < end, "{what}: never keyed");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn morse_code_on_a_wire_can_be_read() {
    let (keyer, changes) = exact_keyer(lines(CwLine::Dtr, Line::Dtr, Some(Line::Rts)));
    keyer.set_times(Duration::from_millis(60), Duration::from_millis(90));
    keyer.set_style(MorseStyle {
        speed: 30.0,
        ..Default::default()
    });
    keyer.send_morse("CQ CQ DE Q1ABC").unwrap();
    // More of it while it sends.
    keyer.send_morse(" Q1ABC 599").unwrap();
    assert!(keyer.status().sending);
    until(&keyer, |s| !s.sending);
    assert_eq!(keyer.status().echo, "CQ CQ DE Q1ABC Q1ABC 599");
    assert!(is_off(&changes));
    let text = read_morse(&changes, Line::Dtr);
    assert!(text.contains("DE Q1ABC Q1ABC 599"), "{text}");

    // The radio is keyed before the first sign and until after the last one.
    let changes = changes.lock().unwrap();
    let (first, last) = (changes[0], changes[changes.len() - 1]);
    assert_eq!((first.1, first.2), (Line::Rts, true));
    assert_eq!((last.1, last.2), (Line::Rts, false));
    assert_eq!(changes.iter().filter(|c| c.1 == Line::Rts).count(), 2);
    assert!(changes[1].0 - first.0 >= Duration::from_millis(60));
    let tail = last.0 - changes[changes.len() - 2].0;
    assert!(tail >= Duration::from_millis(90), "{tail:?}");
}

#[test]
fn the_time_of_a_word_is_kept() {
    // PARIS with the pause after it is 50 dots, also with other weights, and slower with faster letters.
    let dot = Duration::from_millis(48);
    for style in [
        MorseStyle {
            speed: 25.0,
            ..Default::default()
        },
        MorseStyle {
            speed: 25.0,
            weight: 65.0,
            compensation_ms: 5.0,
            ..Default::default()
        },
        MorseStyle {
            speed: 25.0,
            letters: Some(40.0),
            ..Default::default()
        },
    ] {
        let (keyer, changes) = keyer(lines(CwLine::Rts, Line::Rts, None));
        keyer.set_style(style);
        keyer.send_morse("PARIS E").unwrap();
        until(&keyer, |s| !s.sending);
        let changes = changes.lock().unwrap();
        let time = changes[changes.len() - 2].0 - changes[0].0;
        let wrong = time.abs_diff(dot * 50);
        assert!(wrong < Duration::from_millis(60), "{style:?}: {time:?}");
    }
}

#[test]
fn teletype_on_a_wire_can_be_read() {
    for (name, baud, is_reversed) in [
        ("RTTY 45", 45.45, false),
        ("RTTY 50", 50.0, true),
        ("RTTY 75", 75.0, false),
    ] {
        let (keyer, changes) = exact_keyer(lines(CwLine::Dtr, Line::Dtr, Some(Line::Rts)));
        keyer.set_times(Duration::from_millis(50), Duration::from_millis(50));
        keyer.set_fsk(Fsk {
            baud,
            idles: true,
            is_reversed,
        });
        keyer.stay(true);
        keyer.send_fsk("CQ DE Q1ABC 599").unwrap();
        until(&keyer, |s| s.left == 0);
        // The sign for letters goes on until there is more.
        std::thread::sleep(Duration::from_millis(400));
        assert!(keyer.status().sending);
        keyer.send_fsk(" 73 k\nok").unwrap();
        keyer.stay(false);
        until(&keyer, |s| !s.sending);
        assert!(is_off(&changes));
        let text = read_teletype(&changes, Line::Dtr, name, is_reversed);
        assert!(text.contains("CQ DE Q1ABC 599 73 K"), "{name}: {text}");
        assert!(text.contains("\nOK"), "{name}: {text}");
    }
}

#[test]
fn everything_ends_the_key() {
    let ends: [(&str, fn(&KeyLine)); 3] = [
        ("stop", |k| k.stop()),
        ("not allowed", |k| k.allow_sending(false)),
        ("too long", |k| k.set_longest(Duration::from_millis(1))),
    ];
    for (what, end) in ends {
        let (keyer, changes) = keyer(lines(CwLine::Both, Line::Dtr, None));
        keyer.send_morse("00000000").unwrap();
        key_down(&changes, what);
        end(&keyer);
        until(&keyer, |s| !s.sending);
        assert!(is_off(&changes), "{what}");
        // It was this that ended it and not the end of the text, which has forty dashes. No clock can tell that on a
        // computer that is busy with other tests, the dashes can.
        let dashes = || {
            let changes = changes.lock().unwrap();
            changes.iter().filter(|c| c.1 == Line::Dtr && c.2).count()
        };
        let sent = dashes();
        assert!(sent < 40, "{what}: {sent} dashes");
        // And nothing follows.
        std::thread::sleep(Duration::from_millis(400));
        assert!(is_off(&changes) && dashes() == sent, "{what}");
        assert_eq!(keyer.take_problem().is_some(), what == "too long");
    }
    // Closing it as well.
    let (keyer, changes) = keyer(lines(CwLine::Dtr, Line::Dtr, Some(Line::Rts)));
    keyer.send_morse("00000000").unwrap();
    key_down(&changes, "closing");
    drop(keyer);
    assert!(is_off(&changes));
}

#[test]
fn a_program_that_hangs_does_not_key_for_ever() {
    let (keyer, changes) = keyer(lines(CwLine::Dtr, Line::Dtr, Some(Line::Rts)));
    keyer.stay(true);
    keyer.send_morse("E").unwrap();
    // Nobody asks how it is.
    std::thread::sleep(Duration::from_secs(6));
    assert!(is_off(&changes));
}

#[test]
fn nothing_is_keyed_without_permission_or_with_one_wire_for_two_things() {
    let (keyer, changes) = keyer(lines(CwLine::Rts, Line::Dtr, Some(Line::Rts)));
    assert!(keyer.send_morse("E").is_err());
    keyer.allow_sending(false);
    assert!(keyer.send_fsk("E").is_err());
    std::thread::sleep(Duration::from_millis(100));
    assert!(changes.lock().unwrap().is_empty());
}

#[test]
fn an_error_of_the_port_ends_it() {
    let mut count = 0;
    let keyer = KeyLine::over(
        lines(CwLine::Dtr, Line::Dtr, None),
        Box::new(move |_, on| {
            count += u32::from(on);
            if count > 2 {
                return Err("the cable was pulled out".into());
            }
            Ok(())
        }),
    );
    until(&keyer, |s| s.connection == Connection::Connected);
    keyer.allow_sending(true);
    keyer.send_morse("PARIS").unwrap();
    until(&keyer, |s| s.connection != Connection::Connected);
    let status = keyer.status();
    assert!(!status.sending && status.left == 0);
    assert_eq!(
        status.connection,
        Connection::Retrying("the cable was pulled out".into())
    );
}
