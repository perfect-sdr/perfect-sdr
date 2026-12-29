// SPDX-License-Identifier: MPL-2.0

//! The app with a made-up (tr)uSDX and one cable, which carries its commands and its sound.

#[path = "../../../../crates/rig/tests/radios/usdx.rs"]
mod usdx;

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_dsp::digital::Sender;
use perfect_sdr_engine::{DigitalMode, Voice};
use serde_json::json;

use super::transceiver::allow;
use super::{Device, Running};
use crate::sound_card::INPUT;
use crate::station::Mode;
use crate::transceiver::cable::{ID, NAME};
use crate::transceiver::send::SOUND;
use crate::transceiver::setup::{KEYING, VOX};

/// What the radio hears: a text in PSK31, 1300 Hz above its dial.
fn text() -> Vec<u8> {
    let mut sender = Sender::new(DigitalMode::from_label("PSK31").unwrap(), 1_300.0, false);
    assert!(sender.push("CQ DE Q1ABC Q1ABC PSE K "));
    sender.finish();
    let sound = sender.take(usize::MAX);
    let count = (sound.len() as f64 * usdx::RECEIVES / 48e3) as usize;
    let at = |i: usize| sound[(i as f64 * 48e3 / usdx::RECEIVES) as usize];
    (0..count).map(|i| (128.0 + 40.0 * at(i)) as u8).collect()
}

#[gpui::test]
fn one_cable_is_enough(cx: &mut TestAppContext) {
    let (address, radio) = usdx::serve(text(), false);
    let mut app = Running::start_new(cx, Device::Computer);
    let names = |app: &mut Running, kind| -> Vec<String> {
        app.look(|s| s.device_choices(kind).into_iter().map(|d| d.1).collect())
    };
    assert!(!names(&mut app, INPUT).contains(&NAME.to_string()));
    app.call(
        "set",
        json!({"values": {"Transceiver connection": "Network", "Transceiver model": "(tr)uSDX and uSDX",
            "Transceiver address": address}}),
    );
    for kind in [INPUT, SOUND] {
        assert!(names(&mut app, kind).contains(&NAME.to_string()), "{kind}");
    }
    app.call("transceiver", json!({"action": "connect"}));
    app.until("connected", |s| s["transceiver"]["frequency_hz"] == 7.074e6);

    // Nobody has to choose anything, and a program may do it, because it is no microphone.
    app.call("transceiver", json!({"action": "use_sound_card"}));
    app.until("sound", |s| {
        s["transceiver"]["sound_card"]["input_percent"]
            .as_f64()
            .is_some_and(|p| (10.0..45.0).contains(&p))
    });
    assert_eq!(app.look(|s| s.text(INPUT).to_string()), ID);
    let place = app.look(|s| s.receiver().map(|r| (r.frequency, r.mode)).unwrap());
    assert_eq!(place, (7.074e6, Mode::Usb));

    // The app hears the loudspeaker of the radio already, and tunes it.
    assert!(app.look(|s| s.receivers.iter().all(|r| r.muted)));
    app.look(|s| s.jump_with(14.074e6, Mode::Usb));
    app.until("tuned", |s| {
        s["transceiver"]["sound_card"]["dial_hz"] == 14.074e6
    });

    // It can be read, although the app asks for the frequency in between.
    app.call(
        "digital",
        json!({"on": true, "mode": "PSK31", "signal_hz": 14.0753e6}),
    );
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.1);
        let state = app.call("digital", json!({}));
        if (state["text"].as_str()).is_some_and(|t| t.contains("DE Q1ABC")) {
            break;
        }
        assert!(Instant::now() < limit, "a text: {state:#}");
    }

    // Its key belongs to the sound, even if somebody has chosen VOX.
    app.call("set", json!({"values": {KEYING: VOX}}));
    app.until("connected again", |s| {
        s["transceiver"]["frequency_hz"] == 14.074e6
    });
    allow(&mut app);
    let tone =
        (0..48_000).map(|i| (std::f64::consts::TAU * 1_200.0 * i as f64 / 48e3).sin() as f32);
    let tone = tone.collect();
    app.look(|s| s.send_over("Test", Voice::Samples(tone), None))
        .unwrap();
    app.until("on the air", |s| s["transceiver"]["transmitting"] == true);
    app.until("finished", |s| s["transceiver"]["transmitting"] == false);
    app.until("let go", |_| radio.lock().unwrap().released.is_some());
    {
        let radio = radio.lock().unwrap();
        let sound: Vec<i16> = radio.sent[2..]
            .iter()
            .map(|b| i16::from(*b) - 128)
            .collect();
        let ups = sound.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        // The whole second has arrived.
        assert!((1_195..=1_205).contains(&ups), "{ups}");
        assert!(sound.iter().any(|x| x.abs() > 20));
    }
    app.until("sound again", |s| {
        s["transceiver"]["sound_card"]["input_percent"]
            .as_f64()
            .is_some_and(|p| p > 10.0)
    });
}
