// SPDX-License-Identifier: MPL-2.0

//! The app with a radio that transmits. It is a made-up Pluto, so nothing leaves an antenna.

use std::time::Duration;

use gpui::TestAppContext;
use perfect_sdr_dsp::qo100::test_signal::{Station as Voice, Transponder};
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup, Sky};
use serde_json::{Value, json};

use super::{Device, Running};
use crate::station::{Screen, Slider};
use crate::transmit::ON_AIR;

const TEXT: &str = "CQ CQ DE Q0AAA Q0AAA K";

pub fn sending(state: &Value) -> &Value {
    &state["test_transmission"]
}

/// With a callsign, and the only radio is this one.
pub fn connected(cx: &mut TestAppContext, radio: &MadeUp) -> Running {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Callsign": "Q0AAA"}}));
    connect(&mut app, radio);
    app
}

fn connect(app: &mut Running, radio: &MadeUp) {
    app.call(
        "radio",
        json!({"action": "connect", "radio": radio.address()}),
    );
    app.until("no transmitter", |s| {
        sending(s)["has_transmitter"] == json!(true)
    });
}

/// Like the person in front of the app does.
pub fn allow(app: &mut Running) -> bool {
    app.look(|s| s.toggle(ON_AIR));
    app.wait(0.1);
    app.look(|s| s.sends_on_air())
}

pub fn listen(app: &mut Running, hz: f64, mode: &str) {
    app.call("radio", json!({"center_hz": hz + 200e3}));
    app.call("receiver", json!({"frequency_hz": hz, "mode": mode}));
    app.wait(0.2);
}

fn morse(app: &mut Running, text: &str) -> Result<Value, String> {
    app.try_call(
        "transmit",
        json!({"action": "morse", "text": text, "speed": 30}),
    )
}

#[gpui::test]
fn only_a_person_can_let_it_send(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 145.5e6, "CW");
    assert!(radio.is_silent());

    let switch = json!({"values": {ON_AIR: true}});
    assert!(app.try_call("set", switch).is_err());
    let _ = app.try_call("search", json!({"run": ON_AIR}));
    assert!(!app.look(|s| s.sends_on_air()));

    // Until then it is a test, which goes into a recording.
    morse(&mut app, "E").unwrap();
    app.until("the test does not end", |s| {
        sending(s)["running"] == json!(false)
    });
    assert!(app.look(|s| s.last_test()).is_some());
    assert!(radio.take_aired().is_empty() && radio.is_silent());

    // Nobody sends without a name.
    app.call("set", json!({"values": {"Callsign": ""}}));
    assert!(!allow(&mut app));
    app.call("set", json!({"values": {"Callsign": "Q0AAA"}}));
    assert!(allow(&mut app));

    // It has to be allowed again after every start.
    app.call("transmit", json!({"action": "off"}));
    assert!(!app.look(|s| s.sends_on_air()));
    assert!(allow(&mut app));
    app.wait(3.0);
    let kept = std::fs::read_dir(&app.home).unwrap().flatten();
    for file in kept.filter(|f| f.path().is_file()) {
        let text = std::fs::read_to_string(file.path()).unwrap_or_default();
        assert!(!text.contains(ON_AIR), "{:?}", file.path());
    }
}

#[gpui::test]
fn morse_goes_on_the_air_and_is_heard(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 145.05e6, "CW");
    app.call("transmit", json!({"action": "power", "power_db": -20}));
    assert!(allow(&mut app));

    let state = morse(&mut app, TEXT).unwrap();
    assert_eq!(state["on_the_air"], true, "{state}");
    assert!(morse(&mut app, TEXT).is_err(), "two at once");
    app.until("it does not hear itself", |s| {
        s["receivers"][0]["above_noise_db"]
            .as_f64()
            .is_some_and(|db| db > 15.0)
    });
    let gain = radio.value("ad9361-phy OUTPUT voltage0 hardwaregain");
    assert_eq!(gain.unwrap(), "-20.000000 dB");

    let aired = radio.take_aired();
    let most = aired.iter().map(|x| x.norm()).fold(0.0, f32::max);
    assert!((0.05..=0.101).contains(&most), "{most}");

    // The power can be changed meanwhile.
    app.call("transmit", json!({"action": "power", "power_db": -30}));
    let place = "ad9361-phy OUTPUT voltage0 hardwaregain";
    app.until("the power stays", |_| {
        radio.value(place).unwrap() == "-30.000000 dB"
    });

    app.until("it does not end", |s| sending(s)["running"] == json!(false));
    app.until("it goes on", |_| radio.is_silent());
    // The switch stays on for the next call.
    assert!(app.look(|s| s.sends_on_air()));
}

#[gpui::test]
fn ends_at_once_and_stays_in_the_ham_bands(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup {
        sockets: 2,
        ..Setup::default()
    })
    .unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 145.05e6, "CW");
    assert!(allow(&mut app));

    for outside in [118.1e6, 146.0e6, 446.0e6, 1575.42e6] {
        listen(&mut app, outside, "CW");
        let refused = morse(&mut app, TEXT).unwrap_err();
        assert!(refused.contains("ham bands"), "{refused}");
    }

    let long = TEXT.repeat(20);
    let ends: [fn(&mut Running); 4] = [
        |app| drop(app.call("transmit", json!({"action": "stop"}))),
        |app| listen(app, 146.5e6, "CW"),
        |app| drop(app.call("input", json!({"action": "key", "text": "escape"}))),
        |app| drop(app.call("set", json!({"values": {ON_AIR: false}}))),
    ];
    for (i, end) in ends.into_iter().enumerate() {
        listen(&mut app, 145.05e6, "CW");
        morse(&mut app, &long).unwrap();
        app.until("it does not begin", |_| !radio.is_silent());
        end(&mut app);
        app.until("it goes on", |s| {
            radio.is_silent() && sending(s)["running"] == json!(false)
        });
        assert_eq!(app.look(|s| s.sends_on_air()), i != 3, "{i}");
    }

    // The radio goes away in the middle of it.
    listen(&mut app, 145.05e6, "CW");
    assert!(allow(&mut app));
    morse(&mut app, &long).unwrap();
    app.until("it does not begin", |_| !radio.is_silent());
    app.call("radio", json!({"action": "disconnect"}));
    app.until("it goes on", |s| {
        radio.is_silent() && sending(s)["running"] == json!(false)
    });
    assert!(!app.look(|s| s.sends_on_air()));
}

/// The beacon behind a converter that is 40 kHz off.
fn sky(voice: Option<Voice>, shown: impl Fn() -> bool + Send + 'static) -> Sky {
    let mut made: Option<Transponder> = None;
    Box::new(move |rate, center, count| {
        let offset = 739.75e6 + 40e3 - center;
        let made = match &mut made {
            Some(t) if t.rate() == f64::from(rate) => t,
            made => made.insert(Transponder::new(rate, offset, 60.0)),
        };
        made.offset = offset;
        made.beacon = shown();
        made.station = voice;
        made.block(count)
    })
}

/// On the part for Morse code of QO-100, with the beacon held.
fn on_qo100(cx: &mut TestAppContext, radio: &MadeUp) -> Running {
    let mut app = connected(cx, radio);
    app.call(
        "satellite",
        json!({"satellite": "QO-100", "listen": "Transponder"}),
    );
    app.call("satellite", json!({"go": "CW"}));
    app
}

fn locked(app: &mut Running) {
    // Until the picture is in its place, the beacon jumps.
    let mut held = 0;
    while held < 30 {
        let state = app.until("no beacon", |s| s["qo100"]["beacon"] == "locked");
        let kept = state["qo100"]["beacon"] == app.state()["qo100"]["beacon"];
        held = if kept { held + 1 } else { 0 };
    }
}

fn through(echo: f32, sky: Sky) -> MadeUp {
    MadeUp::start(Setup {
        shift: 8_089.5e6 - 9_750e6 + 40e3,
        echo,
        sky: Some(sky),
        ..Setup::default()
    })
    .unwrap()
}

#[gpui::test]
fn talks_through_qo_100_and_becomes_weaker_than_the_beacon(cx: &mut TestAppContext) {
    let shown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let seen = shown.clone();
    let on = std::sync::atomic::Ordering::Relaxed;
    let radio = through(3.0, sky(None, move || seen.load(on)));
    let mut app = on_qo100(cx, &radio);
    assert!(allow(&mut app));
    if app.state()["qo100"]["beacon"] != "locked" {
        let refused = app.try_call(
            "transmit",
            json!({"action": "morse", "text": TEXT, "screen": "Satellites"}),
        );
        assert!(refused.unwrap_err().contains("beacon"));
    }
    locked(&mut app);
    app.call("transmit", json!({"action": "power", "power_db": -20}));

    let state = app.call(
        "transmit",
        json!({"action": "morse", "text": TEXT.repeat(20), "screen": "Satellites"}),
    );
    assert_eq!(state["on_the_air"], true, "{state}");
    let uplink = app.state()["qo100"]["uplink_hz"].as_f64().unwrap();
    assert!((2_400.005e6..2_400.1e6).contains(&uplink), "{uplink}");
    // 3 times a tenth is far above the beacon with 0.01, so it goes down by itself.
    app.until("it stays too strong", |s| {
        sending(s)["power_db"].as_f64().unwrap() < -30.0
    });
    assert_eq!(app.state()["test_transmission"]["on_the_air"], true);

    // Without the beacon it ends, and says so.
    shown.store(false, on);
    app.until("it sends without the beacon", |s| {
        sending(s)["on_the_air"] == json!(false)
    });
    app.until("it goes on", |_| radio.is_silent());
}

#[gpui::test]
fn the_siren_of_leila_ends_it(cx: &mut TestAppContext) {
    let radio = through(0.02, sky(None, || true));
    let mut app = on_qo100(cx, &radio);
    locked(&mut app);
    assert!(allow(&mut app));
    let long = json!({"action": "morse", "text": TEXT.repeat(20), "screen": "Satellites"});
    app.call("transmit", long.clone());
    app.until("it does not begin", |_| !radio.is_silent());
    let before = app.look(|s| s.power_db());

    assert!(app.look(|s| s.is_on_air()));

    // Where the receiver listens, in Hz from the beacon.
    let state = app.state();
    let here = state["qo100"]["listening_hz"].as_f64().unwrap() - 10_489.75e6;
    radio.set_sky(sky(
        Some(Voice {
            offset: here - 300.0,
            over_beacon_db: -30.0,
            siren: Some((600.0, 1000.0, 0.25)),
        }),
        || true,
    ));
    app.until("the siren is not heard", |s| {
        sending(s)["on_the_air"] == json!(false)
    });
    let state = app.state();
    assert!(!app.look(|s| s.sends_on_air()), "{state:#}");
    assert!(app.look(|s| s.power_db()) < before - 5.0);
    app.until("it goes on", |_| radio.is_silent());
}

/// Every piece of the app that makes a sound for the transmitter takes this way.
#[gpui::test]
fn other_parts_send_their_sound(cx: &mut TestAppContext) {
    use perfect_sdr_engine::{Message, SoundFeed};
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = connected(cx, &radio);
    listen(&mut app, 144.174e6, "USB");
    app.look(|s| s.set_value(Slider::Power, 100.0));
    assert!(allow(&mut app));
    let tone = |n: usize| (n as f32 * 1500.0 / 48_000.0 * std::f32::consts::TAU).sin() * 0.5;
    let sound: Vec<f32> = (0..48_000).map(tone).collect();
    app.look(|s| s.send_message(Message::Sound(sound.clone().into())))
        .unwrap();
    app.until("the sound does not end", |s| {
        sending(s)["running"] == json!(false)
    });
    assert!(radio.take_aired().iter().any(|x| x.norm() > 0.2));

    let feed = SoundFeed::tones();
    app.look(|s| s.send_message(Message::Stream(feed.clone())))
        .unwrap();
    feed.push(&sound);
    app.until("the stream does not begin", |_| {
        std::thread::sleep(Duration::from_millis(20));
        radio.take_aired().iter().any(|x| x.norm() > 0.2)
    });
    feed.end();
    app.until("the stream does not end", |s| {
        sending(s)["running"] == json!(false) && radio.is_silent()
    });
    assert_eq!(app.look(|s| s.place()), Screen::Receive);
}
