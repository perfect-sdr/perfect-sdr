// SPDX-License-Identifier: MPL-2.0

//! Everything that reads signals, with the sound of a transceiver instead of a receiver.

use std::f64::consts::TAU;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_dsp::digital::Sender;
use perfect_sdr_dsp::ft8::{self, Message, Protocol};
use perfect_sdr_dsp::morse;
use perfect_sdr_dsp::packet::{self, Packet};
use perfect_sdr_dsp::sstv::test_signal;
use perfect_sdr_engine::sound_card::{self, Dial, Setting, Side, Way};
use perfect_sdr_engine::{
    AudioReceiver, Connection, Digital, DigitalMode, DigitalWork, Engine, Mode, PacketWay,
    PictureMode, Settings, SlotChannel, Status, plug_in, unplug, use_no_devices,
};

const DIAL: f64 = 14_070_000.0;

fn stereo(sound: &[f32]) -> Vec<[f32; 2]> {
    sound.iter().map(|x| [x * 0.5; 2]).collect()
}

/// An engine that listens to a made-up sound card which plays this again and again.
fn listening(name: &str, sound: Vec<[f32; 2]>, dial: Dial, mode: Mode) -> (Engine, AudioReceiver) {
    use_no_devices();
    plug_in(name, name, sound);
    sound_card::set(
        name,
        Setting {
            dial,
            ..Default::default()
        },
    );
    let (engine, audio) = Engine::start(Settings {
        mode,
        volume: 1.0,
        ..Default::default()
    });
    engine.set_frequency(DIAL);
    engine.connect(&sound_card::address(name));
    (engine, audio)
}

fn wait(engine: &Engine, what: &str, seconds: u64, done: impl Fn(&Status) -> bool) -> Status {
    let start = Instant::now();
    loop {
        let status = engine.status();
        if done(&status) {
            return status;
        }
        let waited = start.elapsed();
        assert!(waited < Duration::from_secs(seconds), "{what}: {status:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn upper() -> Dial {
    Dial {
        hz: DIAL,
        way: Way::Upper,
    }
}

fn lower() -> Dial {
    Dial {
        hz: DIAL,
        way: Way::Lower,
    }
}

/// Reads a text in both sidebands. LSB turns the signal around once more.
fn reads_text(mode: DigitalMode) {
    let text = "CQ CQ DE Q1ABC Q1ABC PSE K ";
    for (side, dial, offset) in [
        (Mode::Usb, upper(), 1_300.0),
        (Mode::Lsb, lower(), -1_300.0),
    ] {
        let mut sender = Sender::new(mode, 1_300.0, side == Mode::Lsb);
        assert!(sender.push(text));
        sender.finish();
        let sound = sender.take(usize::MAX);
        let name = format!("{} {side:?}", mode.label());
        let (engine, _audio) = listening(&name, stereo(&sound), dial, side);
        engine.set_digital(Some(Digital::new(DigitalWork::Text(mode), offset)));
        wait(&engine, "a text", 40, |_| {
            engine.digital().text.text.contains("DE Q1ABC")
        });
        let found = engine.digital().text.found.unwrap();
        assert!((found - DIAL - offset).abs() < 5.0, "{name}: {found}");
        let status = engine.status();
        assert_eq!(status.settings.frequency, DIAL);
        assert_eq!(status.settings.received(), 4_000.0);
        assert_eq!(status.settings.center, dial.center());
        let picture = engine.take_spectra().pop().unwrap();
        assert!(picture.sample_rate <= 4_100, "{}", picture.sample_rate);
    }
}

#[test]
fn reads_psk31() {
    reads_text(DigitalMode::from_label("PSK31").unwrap());
}

#[test]
fn reads_rtty() {
    let label = DigitalMode::all()
        .map(|m| m.label())
        .find(|l| l.starts_with("RTTY") && l.contains("45"));
    reads_text(DigitalMode::from_label(label.unwrap()).unwrap());
}

#[test]
fn reads_morse_code_at_the_pitch_of_the_radio() {
    for (way, tone) in [(Way::Upper, 600.0), (Way::Lower, 600.0)] {
        let key = morse::key("CQ CQ DE Q1ABC Q1ABC K  ", 20.0);
        let sound: Vec<f32> = key
            .iter()
            .enumerate()
            .map(|(i, x)| x * (TAU * tone * i as f64 / 48_000.0).sin() as f32)
            .collect();
        // The dial of the radio shows where the other station is. Its tone comes out with 600 Hz.
        let hz = match way {
            Way::Lower => DIAL + tone,
            _ => DIAL - tone,
        };
        let name = format!("morse {way:?}");
        let dial = Dial { hz, way };
        let (engine, _audio) = listening(&name, stereo(&sound), dial, Mode::Cw);
        wait(&engine, "Morse code", 40, |_| {
            engine.morse().text.contains("DE Q1ABC")
        });
        assert_eq!(engine.status().settings.frequency, DIAL);
    }
}

#[test]
fn receives_pictures() {
    let mode = PictureMode::Robot36;
    let sent = test_signal::picture(mode);
    let sound = test_signal::sound(mode, &sent, 0.0, 0.0);
    let fm = Dial {
        hz: DIAL,
        way: Way::Fm,
    };
    for (receiver, dial) in [(Mode::Usb, upper()), (Mode::Lsb, lower()), (Mode::Nfm, fm)] {
        let mut played = vec![0.0; 48_000];
        played.extend(&sound);
        let name = format!("picture {receiver:?}");
        let (engine, _audio) = listening(&name, stereo(&played), dial, receiver);
        wait(&engine, "a picture", 30, |_| {
            engine.picture().is_some_and(|p| p.picture.rows >= 20)
        });
        let received = engine.picture().unwrap();
        assert_eq!((received.picture.mode, received.frequency), (mode, DIAL));
        let count = 19 * received.picture.width * 3;
        let pairs = received.picture.pixels[..count].iter().zip(&sent);
        let sum: u32 = pairs.map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
        let error = sum / count as u32;
        assert!(error < 14, "{name}: {error}");
    }
}

#[test]
fn reads_packets_of_an_fm_radio() {
    let from = "Q1ABC-9".parse().unwrap();
    let packet = Packet::broadcast(from, "APZPSD".parse().unwrap(), Vec::new(), ">Hello");
    let mut sound = packet::sound(packet::Way::Afsk1200, &packet, 1_700.0);
    sound.extend(vec![0.0; 24_000]);
    let dial = Dial {
        hz: 144.8e6,
        way: Way::Fm,
    };
    let (engine, _audio) = listening("packets", stereo(&sound), dial, Mode::Nfm);
    engine.set_frequency(144.8e6);
    engine.set_digital(Some(Digital::new(
        DigitalWork::Packets(PacketWay::Afsk1200),
        0.0,
    )));
    wait(&engine, "a packet", 20, |_| {
        !engine.digital().packets.is_empty()
    });
    let heard = engine.digital().packets[0].clone();
    assert_eq!(heard.packet.from.to_string(), "Q1ABC-9");
    assert_eq!(heard.frequency, 144.8e6);
}

/// FT8 is always sent in USB. A radio in LSB hears it turned around, and here it is turned back.
#[test]
fn reads_ft8() {
    let message = Message::parse("CQ Q1ABC JO62").unwrap();
    let tone = 1_200.0;
    let sound = ft8::sound(Protocol::Ft8, &message, tone, 48_000).unwrap();
    let mut slot = vec![0.0; 24_000];
    slot.extend(&sound);
    slot.resize(15 * 48_000, 0.0);
    let mut engines = Vec::new();
    for (side, way, above) in [
        (Mode::Usb, Way::Upper, 0.0),
        (Mode::Lsb, Way::Lower, 3_000.0),
    ] {
        let mut slot = slot.clone();
        if way == Way::Lower {
            // What was 1200 Hz above the usual dial is 1800 Hz below this one.
            for (i, x) in slot.iter_mut().enumerate() {
                *x *= 2.0 * (TAU * above * i as f64 / 48_000.0).cos() as f32;
            }
        }
        let dial = Dial {
            hz: DIAL + above,
            way,
        };
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let now = (since.as_secs_f64() % 15.0 * 48_000.0) as usize;
        slot.rotate_left(now);
        let (engine, audio) = listening(&format!("ft8 {side:?}"), stereo(&slot), dial, side);
        engine.read_slots(Some(SlotChannel {
            frequency: DIAL,
            protocol: Protocol::Ft8,
            own: String::new(),
            wspr: false,
        }));
        engines.push((side, engine, audio));
    }
    for (side, engine, _audio) in engines {
        let start = Instant::now();
        let decode = loop {
            let slots = engine.take_slots();
            if let Some(decode) = slots.into_iter().flat_map(|s| s.decodes).next() {
                break decode;
            }
            let waited = start.elapsed();
            assert!(waited < Duration::from_secs(50), "{side:?}: nothing");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(decode.message.to_string(), "CQ Q1ABC JO62");
        assert!(
            (decode.hz - tone as f32).abs() < 4.0,
            "{side:?}: {decode:?}"
        );
        assert!(decode.late.abs() < 0.5, "{decode:?}");
    }
}

#[test]
fn follows_the_dial_and_comes_back_with_the_sound_card() {
    let tone: Vec<f32> = (0..48_000)
        .map(|i| (TAU * 1_000.0 * f64::from(i) / 48_000.0).sin() as f32)
        .collect();
    let name = "follows";
    let (engine, _audio) = listening(name, stereo(&tone), upper(), Mode::Usb);
    wait(&engine, "the start", 8, |s| {
        s.connection == Connection::Connected && s.settings.center == DIAL + 2_000.0
    });
    let (peak, too_loud) = sound_card::level(name).unwrap();
    assert!((0.45..0.55).contains(&peak) && !too_loud, "{peak}");
    // Inside of the sound only the receiver moves.
    engine.set_frequency(DIAL + 700.0);
    engine.set_center(DIAL + 100_000.0);
    let status = wait(&engine, "the receiver", 8, |s| {
        s.settings.frequency == DIAL + 700.0
    });
    assert_eq!(status.settings.center, DIAL + 2_000.0);
    // The dial takes the band along.
    let dial = Dial {
        hz: 7_040_000.0,
        way: Way::Lower,
    };
    sound_card::set(
        name,
        Setting {
            dial,
            ..Default::default()
        },
    );
    engine.set_frequency(7_039_000.0);
    let status = wait(&engine, "the dial", 8, |s| s.settings.center == 7_038_000.0);
    assert_eq!(status.settings.frequency, 7_039_000.0);

    unplug(name);
    wait(
        &engine,
        "the end",
        8,
        |s| matches!(&s.connection, Connection::Retrying(why) if why.contains("sound card")),
    );
    assert_eq!(sound_card::level(name), None);
    // Now the radio is on the right side only, and too loud.
    let sides = tone.iter().map(|x| [0.0, *x]).collect();
    plug_in(name, name, sides);
    wait(&engine, "it is back", 10, |s| {
        s.connection == Connection::Connected
    });
    for (side, loud) in [(Side::Left, false), (Side::Right, true)] {
        sound_card::set(
            name,
            Setting {
                dial,
                side,
                ..Default::default()
            },
        );
        let start = Instant::now();
        loop {
            let (peak, too_loud) = sound_card::level(name).unwrap_or_default();
            if (peak > 0.9) == loud && too_loud == loud {
                break;
            }
            let waited = start.elapsed();
            assert!(waited < Duration::from_secs(8), "{side:?}: {peak}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
