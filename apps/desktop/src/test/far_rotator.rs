// SPDX-License-Identifier: MPL-2.0

//! The rotator at a remote station, and that of this app for other devices.

use std::net::Ipv4Addr;

use gpui::TestAppContext;
use perfect_sdr_engine::Move;
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup as Radio};
use perfect_sdr_rotor::{Limits, Protocol, Setup};
use perfect_sdr_station::Station as Shack;
use perfect_sdr_station::config::{self, Config};
use serde_json::json;

use super::rotator::{connect, last, rotctld};
use super::{Device, Running};
use crate::rotor;
use crate::sharing::{MAY_TURN, ON};

const SECRET: &str = "abcd-efgh-ijkm";

#[gpui::test]
fn the_one_at_a_station_is_turned_like_an_own_one(cx: &mut TestAppContext) {
    let (address, told) = rotctld();
    let limits = Limits {
        left: 0.0,
        right: 450.0,
        elevation: Some((0.0, 90.0)),
    };
    let shack = Shack::start(&Config {
        password: SECRET.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec!["127.0.0.1:1".into()],
        rotator: Some(config::Rotator {
            name: "Tower".into(),
            setup: Setup::new(Protocol::Rotctld, address, limits),
            parking: Some((180.0, Some(45.0))),
            others_may_turn: false,
        }),
        ..Config::default()
    })
    .unwrap();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| assert!(!s.offers_far_rotator()));
    let radio = format!("station://{}", shack.address());
    app.call(
        "radio",
        json!({"action": "connect", "radio": radio, "password": SECRET}),
    );
    let seen = (0..100).any(|_| {
        app.wait(0.1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.look(|s| s.offers_far_rotator())
    });
    assert!(seen, "the app does not offer it");
    app.look(|s| s.use_far_rotator().unwrap());
    app.until("the rotator", |s| {
        s["rotator"]["position"]["azimuth"] == 100.0
    });
    app.look(|s| assert!(!s.offers_far_rotator()));

    // The station decides, and what it says is shown.
    let turn = json!({"azimuth": 200.0, "elevation": 30.0});
    let _ = app.try_call("rotator", turn.clone());
    app.until("nobody says why", |s| {
        s["message"].as_str().is_some_and(|m| m.contains("allowed"))
    });
    assert!(told.lock().unwrap().is_empty());
    shack.allow_turning(true);
    let allowed = (0..100).any(|_| {
        app.wait(0.1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.look(|s| s.station_rotor().unwrap().rotator.may_turn)
    });
    assert!(allowed);
    app.call("rotator", turn);
    assert_eq!(last(&mut app, &told, 1), "P 200.0 30.0");
    app.until("it does not arrive", |s| {
        s["rotator"]["position"]["azimuth"] == 200.0
    });
    // Two quick steps count both, although the first is still on its way.
    app.look(|s| {
        s.nudge_antenna(10.0, 0.0).unwrap();
        s.nudge_antenna(10.0, 0.0).unwrap();
    });
    assert_eq!(last(&mut app, &told, 2), "P 220.0 30.0");
    app.call("rotator", json!({"action": "park"}));
    assert_eq!(last(&mut app, &told, 3), "P 180.0 45.0");
    let raw = json!({"action": "send", "command": "C"});
    assert!(app.try_call("rotator", raw).is_err());
}

/// The app shares its rotator with its radio, and is the other device too.
#[gpui::test]
fn the_own_one_goes_along_with_the_shared_radio(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Radio::default()).unwrap();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.toggle(MAY_TURN);
        assert!(!s.is_on(MAY_TURN), "nothing is shared");
    });
    app.call("set", json!({"values": {rotor::NAME: "Mine"}}));
    let told = connect(&mut app);
    app.call(
        "radio",
        json!({"action": "connect", "radio": radio.address()}),
    );
    app.call("set", json!({"values": {ON: true}}));
    app.wait(0.5);
    let (address, password) = app.look(|s| {
        let station = s.distant.sharing.station().unwrap();
        let address = format!("station://{}", station.address());
        (address, s.sharing_password())
    });
    app.call(
        "radio",
        json!({"action": "connect", "radio": address, "password": password}),
    );
    let until = |app: &mut Running, may_turn: bool| {
        let there = (0..100).any(|_| {
            app.wait(0.1);
            std::thread::sleep(std::time::Duration::from_millis(20));
            let rotor = app.look(|s| s.station_rotor());
            rotor.is_some_and(|r| r.rotator.name == "Mine" && r.rotator.may_turn == may_turn)
        });
        assert!(there, "may turn: {may_turn}");
    };
    until(&mut app, false);
    let there = app.call("remote_stations", json!({"search": false}));
    let there = &there["rotators"][0];
    assert_eq!(there["position"]["azimuth"], 100.0, "{there}");
    let device = app.look(|s| s.station_rotor().unwrap().device);
    let turn = Move::Turn {
        azimuth: 200.0,
        elevation: None,
    };
    let refused = app.look(|s| s.tell_rotor_of(device, turn)).unwrap_err();
    assert!(refused.contains("allowed"), "{refused}");

    app.call("set", json!({"values": {MAY_TURN: true}}));
    until(&mut app, true);
    app.look(|s| s.tell_rotor_of(device, turn)).unwrap();
    assert!(last(&mut app, &told, 1).starts_with("P 200.0 "));

    app.wait(1.0);
    let mut app = app.start_again(cx);
    app.wait(1.0);
    assert!(
        !app.look(|s| s.is_on(MAY_TURN)),
        "it has to be allowed again"
    );
}

/// The file with the settings of a station says that its rotators are called as here.
#[test]
fn a_station_knows_every_type_of_rotator() {
    let known = config::ROTATORS;
    for name in rotor::TYPES.iter().filter(|t| **t != rotor::FAR) {
        assert!(known.iter().any(|r| r.0 == *name), "{name}");
    }
}
