// SPDX-License-Identifier: MPL-2.0

//! Pictures between the text of MFSK, received and sent.

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_dsp::digital::{Picture, picture};
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup};
use perfect_sdr_engine::{DigitalMode, plug_in, unplug};
use serde_json::json;

use super::on_air;
use super::transceiver::connected;
use crate::digital::pictures::SIZE;
use crate::sound_card::INPUT;
use crate::station::Mode;

const DIAL: f64 = 14.07e6;

#[gpui::test]
fn a_picture_arrives_with_the_text(cx: &mut TestAppContext) {
    let id = "test:picture";
    // White on the left and black on the right.
    let points: Vec<[u8; 3]> = (0..60 * 40)
        .map(|i| if i % 60 < 30 { [255; 3] } else { [0; 3] })
        .collect();
    let sent = Picture::new(60, &points, false).unwrap();
    let mode = DigitalMode::from_label("MFSK32").unwrap();
    let mut sound = picture(mode, sent, 1_500.0);
    sound.extend(vec![0.0; 48_000]);
    plug_in(id, "Radio", sound.iter().map(|x| [x * 0.5; 2]).collect());
    let (mut app, _) = connected(cx);
    app.look(|s| {
        s.choose_device(INPUT, id.into());
        s.press_sound_card();
    });
    app.call("show", json!({"screen": "Digital"}));
    app.call("digital", json!({"mode": "MFSK32"}));
    app.look(|s| s.jump_with(DIAL, Mode::Usb));
    app.until("the dial", |s| {
        let sound = &s["transceiver"]["sound_card"];
        sound["dial_hz"] == DIAL && sound["mode"] == "USB"
    });
    app.call("digital", json!({"signal_hz": DIAL + 1_500.0}));
    let limit = Instant::now() + Duration::from_secs(40);
    let state = loop {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.1);
        let state = app.call("digital", json!({}));
        if state["picture_between"]["file"].is_string() {
            break state["picture_between"].clone();
        }
        assert!(Instant::now() < limit, "no picture: {state:#}");
    };
    assert_eq!(
        (&state["width"], &state["height"]),
        (&json!(60), &json!(40))
    );
    let file = state["file"].as_str().unwrap();
    assert!(file.contains("MFSK32"), "{file}");
    let saved = image::open(file).unwrap().to_rgb8();
    let mean = |from: u32| {
        let part = (10..30).flat_map(|y| (from..from + 20).map(move |x| (x, y)));
        part.map(|(x, y)| u32::from(saved.get_pixel(x, y)[0]))
            .sum::<u32>()
            / 400
    };
    assert!(mean(5) > 200 && mean(35) < 55, "{} {}", mean(5), mean(35));
    app.listen();
    app.wait(0.1);
    assert!(app.heard().iter().any(|n| n.name == "Close the picture"));
    unplug(id);
}

#[gpui::test]
fn a_picture_is_sent_like_a_text(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = on_air::connected(cx, &radio);
    let path = app.home.join("sunset.png");
    let sunset = image::RgbImage::from_fn(300, 200, |x, _| image::Rgb([x as u8, 80, 10]));
    sunset.save(&path).unwrap();
    app.call("receiver", json!({"frequency_hz": 145.05e6, "mode": "USB"}));
    let file = path.to_str().unwrap();
    app.call(
        "digital",
        json!({"on": true, "mode": "PSK31", "signal_hz": 145.0515e6}),
    );
    let error = app
        .try_call("digital", json!({"send_picture": file}))
        .unwrap_err();
    assert!(error.contains("MFSK16, MFSK32 and MFSK64"), "{error}");
    app.call("digital", json!({"mode": "MFSK16"}));
    app.call("set", json!({"values": {SIZE: "320 x 240, color"}}));
    let error = app
        .try_call("digital", json!({"send_picture": file}))
        .unwrap_err();
    assert!(error.contains("Longest transmission"), "{error}");
    app.call("set", json!({"values": {SIZE: "160 x 120, gray"}}));
    let state = app.call("digital", json!({"send_picture": file}));
    assert_eq!(state["sending"]["running"], true, "{state}");
    assert_eq!(state["sending"]["what"], "Picture in MFSK16", "{state}");
    app.call("digital", json!({"stop": true}));
    app.until("it does not stop", |s| {
        s["sending_text"]["running"] == false
    });
    // The radio still ends what it was given.
    let limit = Instant::now() + Duration::from_secs(60);
    while app.look(|s| s.is_transmitting()) {
        assert!(Instant::now() < limit, "the radio does not end");
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.1);
    }
    // The macro does the same.
    app.call(
        "macros",
        json!({"action": "save", "place": 2, "title": "Look", "text": "{picture}"}),
    );
    app.call("macros", json!({"action": "press", "title": "Look"}));
    app.until("the macro sends nothing", |s| {
        s["sending_text"]["what"] == "Picture in MFSK16"
    });
    app.call("digital", json!({"stop": true}));
}
