// SPDX-License-Identifier: MPL-2.0

//! The app with a remote station, which runs in the test beside a made-up radio.

use std::net::Ipv4Addr;

use gpui::{Modifiers, TestAppContext, point, px};
use perfect_sdr_engine::FoundStation;
use perfect_sdr_station::Station as Shack;
use perfect_sdr_station::config::Config;
use perfect_sdr_tailnet::{Found, STATION, State};
use serde_json::{Value, json};

use super::{Device, Running};
use crate::remote::{ADDRESS, DATA, PASSWORD};
use crate::station::Station;

#[path = "../../../../crates/engine/tests/spy/mod.rs"]
mod spy;

const SECRET: &str = "abcd-efgh-ijkm";

/// A station with a radio that hears a whistle at 145.5 MHz.
fn shack() -> (Shack, String) {
    let server = spy::Server {
        station: 145.5e6,
        rate: 2_400_000,
        range: (24_000_000, 1_700_000_000),
        fixed: None,
    };
    let shack = Shack::start(&Config {
        name: "Shack".into(),
        password: SECRET.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radio: server.start().0,
        transceiver: None,
        tailnet: None,
    })
    .unwrap();
    let address = format!("station://{}", shack.address());
    (shack, address)
}

fn hears(state: &Value) -> bool {
    let all = state["receivers"].as_array().unwrap();
    all.iter().any(|r| {
        r["selected"] == true
            && r["frequency_hz"] == 145.5e6
            && r["above_noise_db"].as_f64().is_some_and(|db| db > 15.0)
    })
}

#[gpui::test]
fn hears_a_station_and_keeps_its_password_to_itself(cx: &mut TestAppContext) {
    let (_shack, address) = shack();
    let mut app = Running::start(cx, Device::Computer);
    let connect = |password: Option<&str>| json!({"action": "connect", "radio": address, "password": password.unwrap_or("")});
    let error = app.try_call("radio", connect(None)).unwrap_err();
    assert!(error.contains("password"), "{error}");
    app.call("radio", connect(Some(SECRET)));
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    let state = app.until("the station is not heard", hears);
    assert!(!state.to_string().contains(SECRET));

    // More data while it runs.
    app.call("set", json!({"values": {DATA: "High"}}));
    app.until("the station is not heard with more data", hears);

    // The password is in its own file and in no other.
    app.wait(3.0);
    let folder = app.look(|_| crate::config::folder().unwrap());
    for name in ["config.toml", "accounts.json"] {
        let text = std::fs::read_to_string(folder.join(name)).unwrap_or_default();
        assert_eq!(text.contains(SECRET), name == "accounts.json", "{name}");
    }
    let told = app.look(|s| s.private());
    assert!(told.iter().any(|(secret, _)| secret == SECRET));

    // Known now, and gone when the station is forgotten.
    app.look(|s| assert!(s.connect_station(&address, None).is_ok()));
    app.look(|s| s.forget_address(&address));
    app.look(|s| assert!(s.connect_station(&address, None).is_err()));
}

#[gpui::test]
fn says_that_the_password_is_wrong(cx: &mut TestAppContext) {
    let (_shack, address) = shack();
    let mut app = Running::start(cx, Device::Computer);
    let wrong = json!({"action": "connect", "radio": address, "password": "this-is-not-it"});
    app.call("radio", wrong);
    let state = app.until("nothing is said", |s| {
        s["radios"].to_string().to_lowercase().contains("password")
    });
    assert!(!state.to_string().contains("this-is-not-it"));

    let right = json!({"action": "connect", "radio": address, "password": SECRET});
    app.call("radio", right);
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    let state = app.until("the right password does not help", hears);
    let same = |r: &&Value| r["address"] == address.as_str();
    let radios = state["radios"].as_array().unwrap();
    assert!(radios.iter().filter(same).count() <= 1, "{state}");
}

#[gpui::test]
fn lists_what_answers_in_the_network(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let first = app.call("remote_stations", json!({}));
    assert_eq!(first["searching"], true);
    app.look(|s| {
        s.distant = Default::default();
        s.distant.found = vec![FoundStation {
            name: "Shack".into(),
            address: "station://192.0.2.7:7388".into(),
        }];
    });
    let list = app.call("remote_stations", json!({"search": false}));
    assert_eq!(list["stations"][0]["name"], "Shack");
    assert_eq!(list["stations"][0]["password_known"], false);
}

/// The page opens on every device, fills itself in from the list, and its button connects.
#[gpui::test]
fn the_page_connects_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let (_shack, address) = shack();
        let mut app = Running::start(cx, device);
        let found = FoundStation {
            name: "Shack".into(),
            address: address.clone(),
        };
        app.look(Station::show_remote);
        app.wait(0.2);
        let size = device.size();
        let (width, height) = (
            f32::from(size.width) as usize,
            f32::from(size.height) as usize,
        );
        // Looks for a place that does something, and starts from the open page each time.
        let mut find = |typed: bool, done: &dyn Fn(&Station) -> bool| {
            (15..height).step_by(20).any(|y| {
                (15..width).rev().step_by(40).any(|x| {
                    app.look(|s| {
                        s.show_remote();
                        // Nothing answers the search here, which would empty the list.
                        s.distant.coming = None;
                        s.distant.found = vec![found.clone()];
                        s.texts.insert(
                            ADDRESS,
                            if typed {
                                address.clone()
                            } else {
                                String::new()
                            },
                        );
                        s.texts
                            .insert(PASSWORD, if typed { SECRET.into() } else { String::new() });
                    });
                    app.wait(0.025);
                    app.cx
                        .simulate_click(point(px(x as f32), px(y as f32)), Modifiers::default());
                    app.look(|s| done(s))
                })
            })
        };
        let chosen = find(false, &|s| s.text(ADDRESS) == address);
        assert!(chosen, "{device:?}: the list does not fill in the address");
        let connects = find(true, &|s| {
            s.radios.iter().any(|r| s.address(r.device) == address)
        });
        assert!(connects, "{device:?}: no button connects");
        app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
        app.until("the station is not heard", hears);
    }
}

/// Somebody turns the radio at the station, and the app goes along.
#[gpui::test]
fn follows_a_radio_that_is_turned_at_its_station(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let device = app.look(|s| s.radios[0].device);
    app.look(|s| {
        s.follow_remote();
        let crate::station::Source::Live { status, .. } = &mut s.radios[0].source else {
            return;
        };
        status.turned += 1;
        status.settings.frequency = 7.1e6;
        s.follow_remote();
        assert_eq!(s.audible(device).unwrap().frequency, 7.1e6);
    });
}

/// Signing in is one button: it switches Tailscale on and opens the page. After that the station stands in the list.
#[gpui::test]
fn signs_in_to_tailscale_and_lists_what_is_there(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.look(Station::show_remote);
        app.wait(0.2);
        let told = app.call("remote_stations", json!({"search": false}));
        assert_eq!(told["tailscale"]["on"], false);
        assert_eq!(told["tailscale"]["state"], "Off");

        let page = "https://login.example/a/1f2e3d";
        app.look(|s| s.distant.tail.made_up = Some(State::SignIn(page.into())));
        let told = app.call(
            "remote_stations",
            json!({"search": false, "tailscale": "Sign in"}),
        );
        assert_eq!(told["tailscale"]["on"], true);
        assert_eq!(told["tailscale"]["waiting_for_person_at"], page);
        app.wait(0.3);
        assert_eq!(app.cx.opened_url().as_deref(), Some(page), "{device:?}");
        // Whoever has the page could let another device in, so no report holds it.
        assert!(app.look(|s| s.private().iter().any(|(text, _)| text == page)));

        app.look(|s| {
            s.distant.tail.made_up = Some(State::Ready([100, 64, 0, 1].into()));
            s.distant.tail.found = vec![Found {
                name: STATION.into(),
                address: [100, 64, 0, 2].into(),
            }];
        });
        app.wait(0.3);
        let told = app.call("remote_stations", json!({"search": false}));
        assert_eq!(told["tailscale"]["signed_in"], true);
        assert_eq!(told["stations"][0]["address"], "station://100.64.0.2:7388");
        assert_eq!(told["stations"][0]["name"], "Through Tailscale");

        let out = json!({"search": false, "tailscale": "Sign out"});
        let told = app.call("remote_stations", out);
        assert_eq!(told["tailscale"]["on"], false);
        assert_eq!(told["stations"], json!([]));
        let wrong = json!({"tailscale": "Perhaps"});
        assert!(app.try_call("remote_stations", wrong).is_err());
    }
}
