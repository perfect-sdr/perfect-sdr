// SPDX-License-Identifier: MPL-2.0

//! The app with radios that others share, played by a SpyServer in the test.

use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, point, px};
use serde_json::json;

use super::{Device, Running};
use crate::shared::aims::Aim;
use crate::shared::{FIND, KIWIS, LIST};
use crate::station::{Mode, Screen, Station};

#[path = "../../../../crates/engine/tests/spy/mod.rs"]
mod spy;

/// The list with this server in it.
fn list(address: &str, tuned_to: f64) -> String {
    let (host, port) = address
        .strip_prefix("sdr://")
        .unwrap()
        .split_once(':')
        .unwrap();
    json!({"servers": [{
        "streamingHost": host, "streamingPort": port.parse::<u16>().unwrap(), "online": true,
        "generalDescription": "Whistler", "deviceType": "RTL-SDR", "minimumFrequency": 24e6,
        "maximumFrequency": 1.7e9, "currentCenterFrequency": tuned_to, "currentClientCount": 0, "maxClients": 2,
    }]})
    .to_string()
}

#[gpui::test]
fn finds_and_hears_a_public_radio(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 145.5e6,
        rate: 2_400_000,
        range: (24_000_000, 1_700_000_000),
        fixed: None,
    };
    let (address, _) = server.start();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.directory.fill(&list(&address, 145.5e6)));
    let found = app.call("public_radios", json!({"find": "whistler 145.5"}));
    assert_eq!(found["found"], 1, "{found}");
    assert_eq!(found["radios"][0]["address"], address.as_str());
    let none = app.call("public_radios", json!({"find": "7.1"}));
    assert_eq!(none["found"], 0, "{none}");

    app.call("radio", json!({"action": "connect", "radio": address}));
    // It begins where the radio is tuned to.
    app.until("the public radio is not heard", |s| {
        let all = s["receivers"].as_array().unwrap();
        all.iter().any(|r| {
            r["selected"] == true
                && r["frequency_hz"] == 145.5e6
                && r["mode"] == "NFM"
                && r["above_noise_db"].as_f64().is_some_and(|db| db > 15.0)
        })
    });
}

/// A radio that sends less than the app works with still has its own noise, and not that of the empty rest.
#[gpui::test]
fn lists_the_signals_of_a_narrow_radio(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 145.5e6,
        rate: 96_000,
        range: (24_000_000, 1_700_000_000),
        fixed: None,
    };
    let (address, _) = server.start();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.directory.fill(&list(&address, 145.5e6)));
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.until("the level above the noise is wrong", |s| {
        let all = s["receivers"].as_array().unwrap();
        all.iter().any(|r| {
            let above = r["above_noise_db"].as_f64();
            r["selected"] == true && above.is_some_and(|db| (15.0..60.0).contains(&db))
        })
    });
    let signals = app.call("signals", json!({}));
    let first = &signals["signals"][0];
    let hz = first["frequency_hz"].as_f64().unwrap();
    assert!((hz - 145.5e6).abs() < 6e3, "{signals}");
    assert!(
        first["above_noise_db"].as_f64().unwrap() < 60.0,
        "{signals}"
    );
}

#[gpui::test]
fn stays_where_the_owner_allows(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 103.9e6,
        rate: 2_400_000,
        range: (102_700_000, 105_100_000),
        fixed: Some(103_900_000),
    };
    let (address, asked) = server.start();
    let mut app = Running::start(cx, Device::Computer);
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.until("the receiver is outside of the band", |s| {
        let all = s["receivers"].as_array().unwrap();
        all.iter().any(|r| {
            r["selected"] == true
                && r["frequency_hz"]
                    .as_f64()
                    .is_some_and(|f| (102.7e6..=105.1e6).contains(&f))
        })
    });
    let error = app.try_call("receiver", json!({"frequency_hz": 98e6}));
    let error = error.unwrap_err();
    assert!(error.contains("102.700 to 105.100"), "{error}");
    let error = app.try_call("radio", json!({"gain": 30}));
    assert!(error.unwrap_err().contains("owner"));
    // Setting 2 is the gain, which belongs to the owner.
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .all(|(setting, _)| *setting != 2)
    );
}

#[gpui::test]
fn a_web_page_is_no_radio(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let page = json!({"action": "connect", "radio": "http://radio.example:8901/"});
    let error = app.try_call("radio", page).unwrap_err();
    assert!(error.contains("web page"), "{error}");
}

/// The list opens on every device, follows what is typed, and its buttons connect.
#[gpui::test]
fn the_list_is_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let server = spy::Server {
            station: 145.5e6,
            rate: 2_400_000,
            range: (24_000_000, 1_700_000_000),
            fixed: None,
        };
        let (address, asked) = server.start();
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.directory.fill(LIST);
            s.show_shared();
        });
        app.wait(0.2);
        assert_eq!(app.look(|s| s.directory_words()), "3 radios", "{device:?}");
        app.look(|s| s.texts.insert(FIND, "discone".into()));
        app.wait(0.2);
        assert_eq!(app.look(|s| s.directory_words()), "1 radio", "{device:?}");

        app.look(|s| {
            s.texts.insert(FIND, String::new());
            s.directory.fill(&list(&address, 145.5e6));
        });
        // Whatever else is pressed closes the list or changes nothing.
        let size = device.size();
        let (width, height) = (
            f32::from(size.width) as usize,
            f32::from(size.height) as usize,
        );
        let places = (15..height).step_by(25);
        let mut places = places.flat_map(|y| {
            (15..width)
                .rev()
                .step_by(40)
                .map(move |x| (x as f32, y as f32))
        });
        let pressed = places.any(|(x, y)| {
            app.look(|s| {
                // The buttons above the list leave out this radio.
                s.directory.aim = Aim::All;
                s.show_shared();
            });
            app.wait(0.025);
            app.cx
                .simulate_click(point(px(x), px(y)), Modifiers::default());
            app.look(|s| s.radios.iter().any(|r| s.address(r.device) == address))
        });
        assert!(pressed, "{device:?}: no button connects");
        let limit = Instant::now() + Duration::from_secs(20);
        while asked.lock().unwrap().is_empty() {
            assert!(Instant::now() < limit, "{device:?}: it does not connect");
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.05);
        }
    }
}

/// Whether the screen works with a receiver there, and which screen is open.
fn is_there(app: &mut Running, screen: Screen, hz: f64, mode: Mode) -> bool {
    app.look(|s| {
        let rx = s.receivers.get(s.selected_on(screen));
        s.screen == screen && rx.is_some_and(|r| (r.received() - hz).abs() < 1e3 && r.mode == mode)
    })
}

fn wait_for(app: &mut Running, screen: Screen, hz: f64, mode: Mode) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !is_there(app, screen, hz, mode) {
        let all = app.look(|s| {
            let all = s.receivers.iter().map(|r| (r.received(), r.mode.label()));
            (s.screen.label(), all.collect::<Vec<_>>())
        });
        assert!(
            Instant::now() < limit,
            "not at {hz} on {}: {all:?}",
            screen.label()
        );
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.05);
    }
}

/// The dish of somebody else opens the page of QO-100 on the beacon, with the right converter.
#[gpui::test]
fn hears_qo100_with_the_dish_of_somebody_else(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let server = spy::Server {
            station: 432.0e6,
            rate: 96_000,
            range: (431_950_000, 432_550_000),
            fixed: None,
        };
        let (address, _) = server.start();
        let list = list(&address, 432.25e6)
            .replace("Whistler", "Eshail-2 RX 70cm IF 10057.5MHz LO")
            .replace("24000000.0", "431950000")
            .replace("1700000000.0", "432550000")
            .replace(
                "\"currentCenter",
                "\"fullControlAllowed\":true,\"currentCenter",
            );
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.directory.fill(&list);
            s.show_shared();
        });
        let found = app.call("public_radios", json!({"for": "QO-100"}));
        assert_eq!(found["found"], 1, "{found}");
        app.call(
            "radio",
            json!({"action": "connect", "radio": address, "for": "QO-100"}),
        );
        wait_for(&mut app, Screen::Satellites, 432.0e6, Mode::Cw);
        assert_eq!(app.look(|s| s.lnb()), 10_057.5e6, "{device:?}");
        assert!(app.look(|s| s.is_on_qo100() && !s.directory.open));
    }
}

/// One KiwiSDR is enough for everything on shortwave, one after the other.
#[gpui::test]
fn goes_where_there_is_something_to_hear(cx: &mut TestAppContext) {
    let address = super::radios::kiwi();
    let mut app = Running::start(cx, Device::Computer);
    let place = address.strip_prefix("kiwi://").unwrap();
    app.look(|s| {
        s.directory
            .fill_kiwis(&KIWIS.replace("192.0.2.10:8073", place))
    });
    let found = app.call("public_radios", json!({"for": "FT8"}));
    assert_eq!(found["found"], 2, "{found}");
    assert_eq!(found["radios"][0]["address"], address.as_str(), "{found}");
    let radio = |s: &mut Station| s.directory.all[0].clone();
    for (aim, screen) in [
        (Aim::Ft8, Screen::Ft8),
        (Aim::Sstv, Screen::Sstv),
        (Aim::Spots, Screen::Spots),
        (Aim::Digital, Screen::Digital),
    ] {
        let start = {
            let radio = app.look(radio);
            aim.start(&radio, crate::station::now()).unwrap()
        };
        app.look(|s| s.connect_shared_for(&address, aim));
        // The dial of the weather service stands below its two tones.
        let dial = match aim {
            Aim::Digital => start.hz - 1.5e3,
            _ => start.hz,
        };
        wait_for(&mut app, screen, dial, start.mode);
        assert_eq!(app.look(|s| s.radios.len()), 1);
    }
    assert_eq!(app.look(|s| s.option(crate::digital::MODE)), "RTTY 50/450");
}

/// The tabs of the page show other radios, on every device.
#[gpui::test]
fn every_purpose_has_its_radios(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.directory.fill(LIST);
            s.directory.fill_kiwis(KIWIS);
            s.show_shared();
        });
        for (aim, words) in [
            (Aim::All, "5 radios"),
            (Aim::Qo100, "0 radios"),
            (Aim::Ft8, "3 radios"),
            (Aim::Weather, "2 radios"),
        ] {
            app.look(|s| s.directory.aim = aim);
            app.wait(0.2);
            assert_eq!(
                app.look(|s| s.directory_words()),
                words,
                "{device:?}, {aim:?}"
            );
        }
    }
}

/// The last radio that was tried makes room for the next one, and one's own radios keep their settings.
#[gpui::test]
fn a_public_radio_takes_no_place_of_an_own_one(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        let kept = [
            "10.0.0.1:1234",
            "sdr://192.0.2.7:5555",
            "10.0.0.3:1234",
            "10.0.0.4:1234",
        ];
        for (name, address) in crate::station::ADDRESSES.into_iter().zip(kept) {
            s.texts.insert(name, address.into());
        }
        s.connect_address("sdr://192.0.2.1:5555");
        assert_eq!(s.address(1), "sdr://192.0.2.1:5555");
        assert_eq!(s.address(3), "10.0.0.4:1234");
    });
}
