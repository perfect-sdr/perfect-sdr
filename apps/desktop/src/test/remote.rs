// SPDX-License-Identifier: MPL-2.0

//! The app with a remote station, which runs in the test beside a made-up radio.

use std::net::Ipv4Addr;

use gpui::{Modifiers, TestAppContext, point, px};
use perfect_sdr_engine::FoundStation;
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup};
use perfect_sdr_rig::{Address, Keying, Place};
use perfect_sdr_station::Station as Shack;
use perfect_sdr_station::config::{Config, Transceiver};
use perfect_sdr_tailnet::{Found, STATION, State};
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;

use super::on_air::{allow, listen};
use super::{Device, Running};
use crate::manage::Part;
use crate::public_view::PagePart;
use crate::remote::{ADDRESS, DATA, PAGE, PASSWORD};
use crate::sharing::{MAY_SEND, ON, RIG};
use crate::station::Station;
use crate::transceiver::distant::STATION as STATION_RIG;
use crate::transceiver::{SWITCH, WAY};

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
        radios: vec![server.start().0],
        ..Config::default()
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

/// The app on the screen of a station can do all it could with a radio of its own.
#[gpui::test]
fn goes_back_and_measures_on_the_computer_of_the_station(cx: &mut TestAppContext) {
    let (_shack, address) = shack();
    let mut app = Running::start(cx, Device::Computer);
    let here = crate::at_station::Here::known(&address, SECRET);
    app.look(|s| s.know_station_here(here));
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    app.until("the station is not heard", hears);
    // The signal takes real time to arrive, and `wait` only moves the clock of the app.
    // The app looks all the time, as on a real screen: what the station refused while connecting is seen then, not later.
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        app.wait(0.1);
    }
    app.call("rewind", json!({"seconds_ago": 2}));
    app.until("it stays in the present", |s| {
        let all = s["radios"].as_array().unwrap();
        all.iter()
            .any(|r| r["heard_seconds_ago"].as_f64().is_some_and(|t| t >= 1.0))
    });
    app.call("rewind", json!({"seconds_ago": 0}));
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
        // A phone has the stations on a page of its settings, the others have them on My stations: the list of all
        // of them, and the guide for a new one with the fields.
        let is_phone = app.look(|s| s.phone.on);
        app.look(Station::show_remote);
        app.wait(0.2);
        let size = device.size();
        let (width, height) = (
            f32::from(size.width) as usize,
            f32::from(size.height) as usize,
        );
        // Looks for a place that does something, and starts from the open page each time.
        // What is below the edge of a small screen is reached by moving the page, as a person does.
        let mut find = |typed: bool, done: &dyn Fn(&Station) -> bool| {
            (0..3).any(|moved| {
                // Once for each round: the page stays where it was moved to.
                if moved > 0 {
                    app.cx.simulate_event(gpui::ScrollWheelEvent {
                        position: point(px(width as f32 / 2.0), px(height as f32 / 2.0)),
                        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-150.0))),
                        ..Default::default()
                    });
                    app.wait(0.025);
                }
                (15..height).step_by(20).any(|y| {
                    (15..width).rev().step_by(40).any(|x| {
                        app.look(|s| {
                            match (is_phone, typed) {
                                (true, _) => s.show_remote(),
                                (false, false) => s.show_stations(),
                                (false, true) => s.show_new_station(&address),
                            }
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
                            s.texts.insert(
                                PASSWORD,
                                if typed { SECRET.into() } else { String::new() },
                            );
                        });
                        app.wait(0.025);
                        app.cx.simulate_click(
                            point(px(x as f32), px(y as f32)),
                            Modifiers::default(),
                        );
                        app.look(|s| done(s))
                    })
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

/// The page is a part of the settings, all ways from outside are in sight at once, and each has what it needs.
#[gpui::test]
fn every_way_from_outside_is_on_the_page(cx: &mut TestAppContext) {
    use crate::dialogs::{Item, PAGES, items};
    use crate::remote_page::{NETBIRD, OPEN_PORT, OWN_SERVER, TAILSCALE, WAY, WAYS};
    use crate::tailscale::{ACCOUNT, SERVER};
    assert!(PAGES.contains(&PAGE));
    assert_eq!(WAYS, [TAILSCALE, NETBIRD, OWN_SERVER, OPEN_PORT]);
    let has = |way: &str, name: &str| items(PAGE, way).iter().any(|i| i.0 == name);
    for way in WAYS {
        assert!(has(way, WAY) && has(way, "Steps") && has(way, crate::remote_page::STATIONS));
        assert_eq!(has(way, ACCOUNT), [TAILSCALE, OWN_SERVER].contains(way));
        assert_eq!(has(way, SERVER), *way == OWN_SERVER);
    }
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        for way in WAYS {
            app.look(|s| {
                s.show_remote();
                s.set_option(WAY, way);
                assert!(s.is_remote_open(), "{device:?}");
            });
            app.wait(0.2);
            // The buttons that lead to a page on the web.
            for (name, item) in items(PAGE, way) {
                if let Item::State(_, deed) = item
                    && ["NetBird app", "Headscale", "Guide to remote access"].contains(&name)
                {
                    app.look(|s| {
                        let (_, run) = deed(s).unwrap();
                        run(s);
                    });
                    app.wait(0.2);
                    assert!(app.cx.opened_url().unwrap().starts_with("https://"));
                }
            }
        }
    }
}

/// A station that was used before stays on the page, apart from the radios, until it is removed.
#[gpui::test]
fn a_station_is_no_radio_of_this_device(cx: &mut TestAppContext) {
    let (_shack, address) = shack();
    let mut app = Running::start(cx, Device::Iphone);
    app.call(
        "radio",
        json!({"action": "connect", "radio": address, "password": SECRET}),
    );
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    app.until("the station is not heard", hears);
    let device = app.look(|s| {
        let is_it = |r: &&crate::station::Radio| s.address(r.device) == address;
        let radio = s.radios.iter().find(is_it).unwrap();
        assert!(radio.name().ends_with(", remote"), "{}", radio.name());
        assert_eq!(s.remote_in_use(), 1);
        radio.device
    });
    app.look(|s| {
        s.disconnect(device);
        assert_eq!(s.remote_in_use(), 0);
        assert!(s.addresses_before().iter().all(|a| a.0 != address));
        let known = s.known_stations();
        assert!(known.len() == 1 && known[0].is_saved && known[0].address == address);
        // Its password is known, so one press is enough.
        s.use_station(&address);
    });
    app.until("it does not come back", hears);
    app.look(|s| {
        s.forget_address(&address);
        assert!(s.known_stations().is_empty());
    });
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

/// One switch makes this computer a station. Its radio is heard from there, and comes back afterwards.
#[gpui::test]
fn shares_the_radio_with_one_switch(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 145.5e6,
        rate: 2_400_000,
        range: (24_000_000, 1_700_000_000),
        fixed: None,
    };
    let radio = server.start().0;
    let mut app = Running::start(cx, Device::Computer);
    app.call("radio", json!({"action": "connect", "radio": radio}));
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    app.until("the radio is not heard", hears);
    app.look(Station::show_remote);
    app.call("set", json!({"values": {ON: true}}));
    app.wait(0.5);
    // The switch is on My stations now, which has a receiver of its own. The radio is heard on Listen.
    app.call("show", json!({"screen": "Receive"}));

    let (address, password) = app.look(|s| {
        let shack = s.distant.sharing.station().expect("a station");
        (
            format!("station://{}", shack.address()),
            s.sharing_password(),
        )
    });
    let device = app.look(|s| {
        let mut all = s.radios.iter();
        all.find(|r| crate::config::is_same(s.address(r.device), &radio))
            .map(|r| r.device)
            .unwrap()
    });
    app.look(|s| {
        assert!(!s.radio(device).unwrap().running);
        s.set_running(device, true);
        assert!(!s.radio(device).unwrap().running, "it is shared");
        assert!(s.private().iter().any(|(secret, _)| *secret == password));
    });
    let told = app.call("remote_stations", json!({"search": false}));
    assert_eq!(told["sharing"]["on"], true);
    assert!(!told.to_string().contains(&password));

    // Another device comes, which is this app here.
    app.call(
        "radio",
        json!({"action": "connect", "radio": address, "password": password}),
    );
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    let used = (0..100).any(|_| {
        app.wait(0.1);
        let told = app.call("remote_stations", json!({"search": false}));
        let name = told["sharing"]["used_by"][0].as_str();
        name.is_some_and(|name| name.starts_with("Perfect SDR on"))
    });
    assert!(used, "nobody came");
    app.until("the shared radio is not heard", hears);

    // It goes on after a start.
    app.wait(1.0);
    let mut app = app.start_again(cx);
    app.wait(1.0);
    app.look(|s| {
        assert!(s.distant.sharing.station().is_some());
        assert_eq!(s.sharing_password(), password);
    });

    app.call("set", json!({"values": {ON: false}}));
    // The station has to let go of the radio first, which takes longer on a busy computer.
    let back = (0..200).any(|_| {
        app.wait(0.1);
        app.look(|s| {
            let back = |r: &crate::station::Radio| {
                r.running && crate::config::is_same(s.address(r.device), &radio)
            };
            s.distant.sharing.station().is_none() && s.radios.iter().any(back)
        })
    });
    assert!(back, "the radio does not come back");
}

/// Two devices at one station that has two radios: the page shows them, and the band can be taken over.
#[gpui::test]
fn shares_a_station_and_takes_over_the_band(cx: &mut TestAppContext) {
    use perfect_sdr_engine::{Access, Engine, Settings};
    let server = || {
        let server = spy::Server {
            station: 145.5e6,
            rate: 2_400_000,
            range: (24_000_000, 1_700_000_000),
            fixed: None,
        };
        server.start().0
    };
    let shack = Shack::start(&Config {
        password: SECRET.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec![server(), server()],
        ..Config::default()
    })
    .unwrap();
    let address = format!("station://{}", shack.address());
    let (other, _audio) = Engine::start(Settings::default());
    other.set_access(Access {
        password: SECRET.into(),
        name: "Other".into(),
        ..Default::default()
    });
    other.set_frequency(145.5e6);
    other.connect(&address);
    let mut app = Running::start(cx, Device::Computer);
    let ready = (0..100).any(|_| {
        app.wait(0.1);
        other.status().station.is_some_and(|s| s.share.is_some())
    });
    assert!(ready, "the other device does not get in");

    let connect =
        |address: &str| json!({"action": "connect", "radio": address, "password": SECRET});
    app.call("radio", connect(&address));
    app.until("the radio is not there", |s| {
        s["radios"].to_string().contains("SpyServer")
    });
    app.call("receiver", json!({"frequency_hz": 435e6, "mode": "NFM"}));
    let used = app.call("remote_stations", json!({"search": false}))["in_use"][0].clone();
    assert_eq!(used["band_moved_by"], "Other");
    assert_eq!(used["radios"].as_array().unwrap().len(), 2, "{used}");
    let said = (1..2400).any(|turn| {
        std::thread::sleep(std::time::Duration::from_millis(25));
        app.wait(0.1);
        if turn % 200 == 0 {
            // Another message took its place in the same moment, so it is refused once more.
            app.call("receiver", json!({"frequency_hz": 435e6, "mode": "NFM"}));
        }
        // Pressed at once, before another message takes its place.
        app.look(|s| {
            let words = s.notice.as_ref().map(|n| n.0.clone());
            let is_it = words.is_some_and(|w| w.starts_with("Other moves"));
            if is_it {
                s.press_notice();
            }
            is_it
        })
    });
    assert!(said, "nothing is said about the other device");
    let moved = (0..1000).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(25));
        app.wait(0.1);
        (other.status().settings.center - 435e6).abs() < 2e6
    });
    assert!(moved, "the band does not move");
    app.until("the own frequency is not kept", |s| {
        s["receivers"].to_string().contains("435000000")
    });

    // The other radio of the station is one more in the app, with the same password.
    let second = used["radios"][1]["address"].as_str().unwrap();
    app.call("radio", json!({"action": "connect", "radio": second}));
    let both = (0..100).any(|_| {
        app.wait(0.1);
        let told = app.call("remote_stations", json!({"search": false}));
        told["in_use"].as_array().unwrap().len() == 2
    });
    assert!(both, "the second radio is not used");
    app.look(|s| {
        s.show_remote();
        assert_eq!(s.known_stations().len(), 1);
    });
    app.wait(0.3);
}

/// The public page has the band until the owner tunes elsewhere.
#[gpui::test]
fn the_owner_leaves_the_band_of_the_public_page(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 145.5e6,
        rate: 2_400_000,
        range: (24_000_000, 1_700_000_000),
        fixed: None,
    };
    let page = "[[band]]\ncenter = 145500\nwidth = 2400\nfrequency = 145500\nmode = \"NFM\"\n";
    let page = page.parse::<toml::Table>().unwrap();
    let mut page = perfect_sdr_station::web::Public::read(&page).unwrap();
    (page.listen, page.port) = (Ipv4Addr::LOCALHOST.into(), 0);
    let shack = Shack::start(&Config {
        password: SECRET.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec![server.start().0],
        public: Some(page),
        ..Config::default()
    })
    .unwrap();
    let address = format!("station://{}", shack.address());
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "radio",
        json!({"action": "connect", "radio": address, "password": SECRET}),
    );
    app.until("the radio is not there", |s| {
        s["radios"].to_string().contains("SpyServer")
    });
    let used = |app: &mut Running| {
        app.call("remote_stations", json!({"search": false}))["in_use"][0].clone()
    };
    let told = used(&mut app);
    assert_eq!(told["band_moved_by"], "The public page", "{told}");
    // Connecting takes nothing from the visitors, and neither does tuning inside of the band.
    // The app looks all the time, as on a real screen: what the station refused while connecting is seen then, not later.
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        app.wait(0.1);
    }
    app.call("receiver", json!({"frequency_hz": 145.6e6, "mode": "NFM"}));
    app.wait(1.0);
    assert_eq!(used(&mut app)["this_one_moves_the_band"], false);
    app.call("receiver", json!({"frequency_hz": 435e6, "mode": "NFM"}));
    let moved = (0..400).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(25));
        app.wait(0.1);
        used(&mut app)["this_one_moves_the_band"] == true
    });
    let told = used(&mut app);
    let state = app.call("state", json!({}));
    let notice = app.look(|s| s.notice.as_ref().map(|n| n.0.clone()));
    assert!(
        moved,
        "the page keeps the band: {told} {notice:?} {} {}",
        state["receivers"], state["radios"]
    );
    app.wait(1.0);
    app.until("the own frequency is not kept", |s| {
        s["receivers"].to_string().contains("435000000")
    });
}

/// With a radio that transmits at the station. The person there allows it first, and the one with the app after that.
#[gpui::test]
fn sends_with_the_radio_of_the_station(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let shack = Shack::start(&Config {
        password: SECRET.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec![radio.address()],
        ..Config::default()
    })
    .unwrap();
    let address = format!("station://{}", shack.address());
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Callsign": "Q0AAA"}}));
    app.call(
        "radio",
        json!({"action": "connect", "radio": address, "password": SECRET}),
    );
    app.until("no transmitter", |s| {
        s["test_transmission"]["has_transmitter"] == json!(true)
    });
    listen(&mut app, 145.05e6, "CW");
    assert!(!allow(&mut app), "nobody at the station has allowed it");
    shack.allow_sending(true);
    // The app hears of it a moment later.
    assert!((0..20).any(|_| allow(&mut app) || {
        app.wait(0.3);
        false
    }));

    let morse = |text: &str| json!({"action": "morse", "text": text, "speed": 30});
    let state = app.call("transmit", morse("CQ CQ DE Q0AAA K"));
    assert_eq!(state["on_the_air"], true, "{state}");
    app.until("nothing is on the air", |_| {
        radio.take_aired().iter().any(|x| x.norm() > 0.01)
    });
    app.until("it does not end", |s| {
        s["test_transmission"]["running"] == json!(false)
    });
    app.until("it goes on", |_| radio.is_silent());

    // The person at the station changes their mind.
    app.call("transmit", morse(&"CQ DE Q0AAA ".repeat(9)));
    app.until("the second one is not on the air", |_| {
        radio.take_aired().iter().any(|x| x.norm() > 0.01)
    });
    shack.allow_sending(false);
    app.until("it goes on without permission", |_| radio.is_silent());
    app.until("the app does not know", |s| {
        s["test_transmission"]["running"] == json!(false)
    });
}

/// Only by hand, only while the radio is shared, and not for the next time.
#[gpui::test]
fn lets_others_transmit_only_by_hand(cx: &mut TestAppContext) {
    let radio = MadeUp::start(Setup::default()).unwrap();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.toggle(MAY_SEND);
        assert!(!s.is_on(MAY_SEND), "nothing is shared");
    });
    app.call(
        "radio",
        json!({"action": "connect", "radio": radio.address()}),
    );
    app.call("set", json!({"values": {ON: true}}));
    app.wait(0.5);
    let by_program = json!({"values": {MAY_SEND: true}});
    assert!(app.try_call("set", by_program).is_err());
    let may = |s: &mut Station| s.distant.sharing.station().unwrap().allows_sending();
    assert!(!app.look(may));
    app.look(|s| s.toggle(MAY_SEND));
    assert!(app.look(may));
    let told = app.call("remote_stations", json!({"search": false}));
    assert_eq!(told["sharing"]["others_may_transmit"], true);

    app.wait(1.0);
    let mut app = app.start_again(cx);
    app.wait(1.0);
    assert!(!app.look(may), "it has to be allowed again");
    app.look(|s| s.toggle(MAY_SEND));
    assert!(app.look(may));
    app.look(|s| s.toggle(ON));
    app.wait(0.5);
    assert!(!app.look(|s| s.is_on(MAY_SEND)));
}

/// What is not in the list of switches is forgotten when the app closes.
#[gpui::test]
fn every_switch_of_the_settings_is_kept(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let known: Vec<_> = crate::commands::switches().collect();
    app.look(|s| {
        for page in crate::dialogs::PAGES {
            for (name, item) in crate::dialogs::items(page, s.way(page)) {
                let own = [
                    "Peak hold",
                    "Signal names",
                    "Show info buttons",
                    "Control through MCP",
                ];
                let is_switch = matches!(item, crate::dialogs::Item::Check);
                assert!(
                    !is_switch || known.contains(&name) || own.contains(&name),
                    "{name}"
                );
            }
        }
    });
}

#[gpui::test]
fn shares_nothing_that_is_not_there(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.radios.retain(crate::station::Radio::is_sample);
        s.toggle(ON);
        assert!(!s.is_on(ON));
    });
}

#[gpui::test]
fn switches_the_computer_of_the_station_off(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let refused = app.try_call("shut_down", json!({})).unwrap_err();
    assert!(refused.contains("fills the screen"), "{refused}");
    let name = crate::at_station::SHUT_DOWN;
    let is_found = |s: &Station| s.others().iter().any(|f| f.name == name);
    assert!(!app.look(|s| is_found(s)));
    app.look(|s| s.whole_screen = true);
    assert!(app.look(|s| is_found(s)));
    app.look(|s| s.ask_shut_down());
    app.cx.run_until_parked();
    app.station.update(&mut app.cx, |s, cx| s.answer_yes(cx));
    let said = app.look(|s| s.notice.clone().unwrap().0);
    assert_eq!(said, "The computer shuts down");
    app.call("shut_down", json!({}));
}

/// The station records, and every device shows it, plays it and tidies up there.
#[gpui::test]
fn shows_what_the_station_has_recorded(cx: &mut TestAppContext) {
    use std::time::{Duration, Instant};
    let languages = ["English", "Deutsch", "Türkçe"];
    for (device, language) in Device::ALL.into_iter().zip(languages.into_iter().cycle()) {
        let server = spy::Server {
            station: 145.5e6,
            rate: 2_400_000,
            range: (24_000_000, 1_700_000_000),
            fixed: None,
        };
        let mut app = Running::start(cx, device);
        let folder = app.look(|_| crate::config::folder().unwrap());
        let page = "[public]\ncallsign = \"Q0ABC\"\n[[public.band]]\nname = \"2 m\"\ncenter = 145500\nmode = \"NFM\"\n";
        let table: toml::Table = page.parse().unwrap();
        let public = table["public"].as_table().unwrap();
        let mut public = perfect_sdr_station::web::Public::read(public).unwrap();
        (public.port, public.listen) = (0, Ipv4Addr::LOCALHOST.into());
        let shack = Shack::start(&Config {
            name: "Shack".into(),
            password: SECRET.into(),
            listen: Ipv4Addr::LOCALHOST.into(),
            port: 0,
            findable: false,
            radios: vec![server.start().0],
            recordings: Some(folder.join("recordings")),
            plans: Some(folder.join("plans.json")),
            file: Some(folder.join("station.toml")),
            restarts: true,
            public: Some(public),
            ..Config::default()
        })
        .unwrap();
        let settings = format!("password = \"{SECRET}\"\n{page}");
        std::fs::write(folder.join("station.toml"), settings).unwrap();
        let address = format!("station://{}", shack.address());
        app.call("set", json!({"values": {"Language": language}}));
        let none = app.try_call("station_recordings", json!({}));
        assert!(none.unwrap_err().contains("No remote station"));
        app.look(|s| {
            s.distant
                .passwords
                .insert(address.clone(), SECRET.to_string())
        });
        let until = |app: &mut Running, what: &str, done: &dyn Fn(&Value) -> bool| {
            let limit = Instant::now() + Duration::from_secs(120);
            loop {
                let told = app.call("station_recordings", json!({}));
                if done(&told) {
                    return told;
                }
                assert!(Instant::now() < limit, "{what}: {told:#}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let told = until(&mut app, "the station says nothing", &|t| {
            t["now"].is_object()
        });
        assert_eq!(told["station"], "Shack");
        assert!(!told.to_string().contains(SECRET));

        // Two at once, one of them only when there is something.
        let now = json!({"action": "record", "frequencies_hz": [145.5e6, 145.6e6], "mode": "NFM"});
        app.call("station_recordings", now);
        app.look(Station::show_away);
        app.listen();
        let growing = |t: &Value| {
            t["now"]["plans"][0]["running"]["growing"]
                .as_array()
                .map(Vec::len)
        };
        let told = until(&mut app, "nothing is recorded", &|t| growing(t) == Some(2));
        let id = told["now"]["plans"][0]["id"].clone();
        app.wait(0.2);
        let stop = shown(&mut app, "Stop");
        let hears = |app: &mut Running, name: &str| {
            let all = app.heard();
            assert!(
                all.iter().any(|n| n.name.starts_with(name)),
                "{device:?}: {name}: {all:#?}"
            );
        };
        hears(&mut app, &stop);
        std::thread::sleep(Duration::from_secs(1));
        app.call("station_recordings", json!({"action": "stop", "id": id}));
        let told = until(&mut app, "the files are not ready", &|t| {
            let files = t["files"].as_array();
            files.is_some_and(|f| f.len() == 2 && f.iter().all(|f| f["grows"] != true))
        });
        app.wait(0.2);
        let play = shown(&mut app, "Play");
        hears(&mut app, &play);

        // Plans from the fields, with several frequencies.
        app.look(|s| {
            s.prepare_plan();
            s.texts
                .insert(crate::schedule::FREQUENCY, "145,5, 145.6".into());
            s.set_option(crate::away::KEPT, crate::away::ONLY_SIGNALS);
            let result = s.keep_typed_plan();
            assert!(result.is_ok(), "{result:?}");
            assert!(s.plans().is_empty());
        });
        let planned = until(&mut app, "nothing is planned", &|t| {
            t["now"]["plans"].as_array().is_some_and(|p| p.len() == 1)
        });
        let plan = &planned["now"]["plans"][0];
        assert_eq!(plan["only_signals"], true, "{plan}");
        assert_eq!(plan["channels"].as_array().unwrap().len(), 2, "{plan}");
        app.call(
            "station_recordings",
            json!({"action": "remove", "id": plan["id"]}),
        );

        // Every pass of a satellite, with the orbit that the app knows.
        app.call("set", json!({"values": {"Grid locator": "KN41"}}));
        let iss = json!({"action": "record", "satellite": "iss", "frequencies_hz": [145.825e6]});
        app.call("station_recordings", iss);
        let told_passes = until(&mut app, "no pass is planned", &|t| {
            let plans = t["now"]["plans"].as_array().unwrap();
            let is_it = |p: &Value| p["when"]["satellite"] == 25544 && p["next"].is_number();
            plans.len() == 1 && is_it(&plans[0])
        });
        let plan = &told_passes["now"]["plans"][0];
        assert_eq!(plan["when"]["satellite"], 25544, "{plan}");
        assert_eq!(plan["channels"][0]["frequency"], 145.825e6, "{plan}");
        app.look(Station::show_away);
        app.wait(0.2);
        let satellites = shown(&mut app, "Satellites");
        hears(&mut app, &satellites);
        // At some hours it passes just now, and would be recorded beside the rest of this.
        let id = plan["id"].clone();
        app.call("station_recordings", json!({"action": "remove", "id": id}));
        until(&mut app, "the passes are still planned", &|t| {
            t["now"]["plans"].as_array().unwrap().is_empty()
        });

        // Fetched, played, kept, and gone.
        let name = told["files"][0]["name"].as_str().unwrap().to_string();
        app.call(
            "station_recordings",
            json!({"action": "play", "file": name}),
        );
        let state = app.until("it is not played", |s| !s["playing"].is_null());
        assert!(
            state["playing"].to_string().contains("1455")
                || state["playing"].to_string().contains("1456"),
            "{}",
            state["playing"]
        );
        app.call(
            "station_recordings",
            json!({"action": "keep", "file": name}),
        );
        until(&mut app, "it is not kept", &|t| {
            let files = t["files"].as_array().unwrap();
            files.iter().any(|f| f["marked"] == true)
        });
        app.call(
            "station_recordings",
            json!({"action": "settings", "limit_gb": 5, "delete_oldest": true}),
        );
        until(&mut app, "the settings are not changed", &|t| {
            t["now"]["limit"] == 5_000_000_000_u64 && t["now"]["delete_oldest"] == true
        });
        // Windows may say late when the file was written to last, and it is not deleted in the first moments after that.
        let limit = Instant::now() + Duration::from_secs(30);
        loop {
            app.call(
                "station_recordings",
                json!({"action": "delete", "file": name}),
            );
            let told = until(&mut app, "no answer", &|t| !t["last"].is_null());
            if told["last"]["failed"].is_null() {
                break;
            }
            assert!(Instant::now() < limit, "{told:#}");
            std::thread::sleep(Duration::from_millis(500));
        }
        until(&mut app, "it is not deleted", &|t| {
            t["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["name"] != name)
        });

        crate::words::tests::missed();
        // The owner lets somebody in, who only listens. The code is not for other programs.
        app.look(Station::show_manage);
        app.call(
            "manage_station",
            json!({"action": "welcome", "text": "Turn it back"}),
        );
        let anna = json!({"action": "add", "name": "Anna", "records": true});
        app.call("manage_station", anna);
        until(&mut app, "she has no access", &|t| {
            let told = &t["now"]["station"];
            told["users"][0]["rights"]["records"] == true
                && told["users"][0]["rights"]["tunes"] == false
                && told["users"][0]["code"].is_null()
                && told["welcome"] == "Turn it back"
        });
        app.look(|s| {
            let user = s.told().unwrap().0["station"]["users"][0].clone();
            assert!(user["code"].as_str().unwrap().starts_with("Anna/"));
            // The fields have what the station says.
            s.follow_manage();
            assert_eq!(s.text(crate::manage::NAME), "Shack");
            let setup = &s.told().unwrap().0["station"]["setup"];
            assert!(setup["plugged"].is_array(), "{setup}");
            assert_eq!(s.text(crate::public_page::CALLSIGN), "Q0ABC");
            assert_eq!(s.text(crate::public_page::MIDDLE), "145500");
        });
        // Somebody listens in a browser, and the owner does not want that.
        let guest = format!("ws://{}/listen", shack.page().unwrap());
        let mut guest = guest.into_client_request().unwrap();
        let named = "192.0.2.17".parse().unwrap();
        guest.headers_mut().insert("x-forwarded-for", named);
        let line = std::net::TcpStream::connect(shack.page().unwrap()).unwrap();
        let (guest, _) = tungstenite::client(guest, line).unwrap();
        let told = until(&mut app, "nobody listens", &|t| {
            t["now"]["station"]["page"]["listeners"][0].is_object()
        });
        assert_eq!(
            told["now"]["station"]["page"]["listeners"][0]["address"],
            "192.0.2.x"
        );
        app.look(|s| assert!(s.told().unwrap().0.to_string().contains("192.0.2.17")));
        app.look(|s| s.show_page_part(PagePart::Sites));
        app.wait(0.2);
        let widgets = shown(&mut app, "Widgets");
        hears(&mut app, &widgets);
        // The page is a tab of its station, and its bands are cards there.
        app.look(|s| s.show_station_part(Part::Public));
        app.wait(0.2);
        let bands = shown(&mut app, "Add a band");
        let all = app.heard();
        assert!(
            all.iter().any(|n| n.name.contains(&bands)),
            "{device:?}: {all:#?}"
        );
        app.look(|s| s.show_page_part(PagePart::Now));
        app.wait(0.2);
        let block = shown(&mut app, "Block for a day");
        hears(&mut app, &block);
        let id = &told["now"]["station"]["page"]["listeners"][0]["id"];
        app.call(
            "public_page",
            json!({"action": "block", "id": id, "hours": 24}),
        );
        until(&mut app, "nobody is blocked", &|t| {
            t["now"]["station"]["page"]["blocked"][0]["address"] == "192.0.2.17"
        });
        app.wait(0.2);
        let again = shown(&mut app, "Let in again");
        hears(&mut app, &again);
        drop(guest);
        app.look(|s| {
            s.texts
                .insert(crate::public_page::ANTENNA, "Discone".into());
            // As people copy it.
            let name = "https://Q0ABC.example.org:99/x".to_string();
            s.texts.insert(crate::public_page::NAME, name);
            s.texts.insert(crate::public_page::OUTSIDE, "443".into());
            let sites = "https://club.example/ 5, school.example".to_string();
            s.texts.insert(crate::public_page::SITES, sites);
            // Without a name it is none, and one without times is for members.
            s.page_typed(crate::public_page::EVENT);
            for (name, times) in [("Sunday net", "Sun 09:00-10:30"), ("Club", "")] {
                s.texts.insert(crate::public_page::EVENT, name.into());
                s.texts
                    .insert(crate::public_page::EVENT_TIMES, times.into());
                s.texts
                    .insert(crate::public_page::EVENT_SPOT, "145500".into());
                s.texts.insert(crate::public_page::EVENT_PLACES, "2".into());
                s.page_typed(crate::public_page::EVENT);
            }
        });
        // A second band of the same receiver, in the evening and at night.
        app.look(|s| {
            use crate::public_page::{BAND_TIMES, BANDS};
            assert!(
                s.page_changes().contains(&PagePart::Look.title()),
                "{:?}",
                s.page_changes()
            );
            s.show_new_bands();
            let offered = BANDS.iter().position(|b| b.name == "70 cm").unwrap();
            s.toggle_new_band(offered);
            s.toggle_new_band(0);
            s.toggle_new_band(0);
            s.add_bands();
            assert_eq!(s.manage.page.bands.len(), 2);
            assert_eq!(s.manage.page.band, 1);
            assert!(s.page_changes().contains(&PagePart::Bands.title()));
            // Two bands of one receiver need times.
            assert!(
                s.typed_page()
                    .and_then(|p| s.check_bands(&p["band"]))
                    .is_err()
            );
            s.texts.insert(BAND_TIMES, "18:00-06:00".into());
            s.choose_page_band(0);
            assert_eq!(s.text(crate::public_page::MIDDLE), "145500");
            s.choose_page_band(1);
            assert_eq!(s.text(BAND_TIMES), "18:00-06:00");
            // Visitors may change between them too.
            s.manage.page.choose = "most".into();
        });
        app.wait(0.2);
        let shows = [
            (PagePart::Bands, "Add a band", None),
            (PagePart::Rules, "Messages to you", None),
            (PagePart::Events, "Copy link", Some("Club")),
        ];
        for (fold, kind, name) in shows {
            app.look(|s| s.show_page_part(fold));
            app.wait(0.2);
            let label = shown(&mut app, kind);
            let label = name.map_or(label.clone(), |name| format!("{label}, {name}"));
            hears(&mut app, &label);
        }
        app.look(|s| {
            s.save_page();
            assert!(s.page_changes().is_empty(), "{:?}", s.page_changes());
        });
        let changed = |_: &Value| {
            let text = std::fs::read_to_string(folder.join("station.toml")).unwrap();
            let told = text.parse::<toml::Table>().unwrap();
            let domain = told["public"].get("domain");
            let domain = domain.cloned().unwrap_or(toml::Value::Boolean(false));
            let sites = told["public"].get("sites");
            let most = |name: &str| sites.and_then(|s| s.get(name)?.as_integer());
            let all = |kind: &str| told["public"].get(kind).and_then(|e| e.as_array()).cloned();
            let has_code =
                |kind: &str| all(kind).is_some_and(|e| e.len() == 1 && e[0].get("code").is_some());
            (has_code("event") && has_code("members"))
                && text.contains("antenna = \"Discone\"")
                && (most("club.example"), most("school.example")) == (Some(5), Some(0))
                && text.contains("name = \"2 m\"")
                && text.contains("name = \"70 cm\"")
                && text.contains("times = [\"18:00-06:00\"]")
                && text.contains("choose = \"most\"")
                && text.matches("[[public.band]]").count() == 2
                && domain.get("name").and_then(|n| n.as_str()) == Some("Q0ABC.example.org")
                && domain.get("outside").and_then(|p| p.as_integer()) == Some(443)
        };
        until(&mut app, "the page stays", &changed);
        // Another program on that computer has settings too.
        let other = folder.join("websdr");
        std::fs::create_dir_all(&other).unwrap();
        let text = "maxusers 30\nband 40m\ndevice !rtlsdr localhost:1235 0\nsamplerate 2048000\ncenterfreq 7100\n\
                    band old\ndevice /dev/dsp\nsamplerate 48000\ncenterfreq 7050\n";
        std::fs::write(other.join("websdr.cfg"), text).unwrap();
        app.call(
            "public_page",
            json!({"action": "look_to_move_in", "folder": other}),
        );
        until(&mut app, "nothing is found", &|t| {
            t["now"]["station"]["moving"]["program"] == "WebSDR"
        });
        app.look(|s| s.show_page_part(PagePart::MoveIn));
        app.wait(0.2);
        let take = shown(&mut app, "Take it over and restart");
        hears(&mut app, &take);
        app.call("public_page", json!({"action": "move_in", "folder": other}));
        let changed = |_: &Value| {
            let text = std::fs::read_to_string(folder.join("station.toml")).unwrap();
            text.contains("localhost:1235") && text.contains("listeners = 30")
        };
        until(&mut app, "it does not move in", &changed);
        app.call("manage_station", json!({"action": "setup", "name": "Hill"}));
        let changed = |_: &Value| {
            let text = std::fs::read_to_string(folder.join("station.toml")).unwrap();
            text.contains("name = \"Hill\"")
        };
        until(&mut app, "the settings stay", &changed);
        app.look(|s| s.show_station_part(Part::People));
        app.wait(0.2);
        let copy = shown(&mut app, "Copy the code");
        hears(&mut app, &copy);
        for part in PagePart::ALL {
            app.press(30, |s| s.show_page_part(part));
            app.look(|s| s.show_page_part(part));
            app.wait(0.2);
        }
        // Back to the station, and from there to the list.
        app.look(Station::leave_station_part);
        app.wait(0.2);
        for (part, _) in Part::ALL {
            app.press(30, |s| s.show_station_part(part));
            app.look(|s| s.show_station_part(part));
            app.wait(0.2);
        }
        // What is rarely needed is behind the menus at the upper right, and each line opens a page with a way back.
        use crate::station_inside::{Menu, Run};
        app.look(|s| {
            s.show_station_part(Part::Public);
            let lines = s.station_menu(Menu::PageSetUp);
            assert_eq!(lines.len(), 6, "{device:?}");
            assert!(
                lines
                    .iter()
                    .all(|l| !matches!(l.run, Run::Page(PagePart::Now | PagePart::Bands)))
            );
            s.run_station_menu(lines[0].run);
            assert_eq!(s.manage.page.part, PagePart::Rules);
            s.leave_station_part();
            assert_eq!(
                (s.manage.part, s.manage.page.part),
                (Part::Public, PagePart::Now)
            );
            let more = s.station_menu(Menu::More);
            assert_eq!(more[0].name, "Details");
            s.run_station_menu(more[0].run);
            assert_eq!(s.manage.part, Part::Details);
        });
        app.wait(0.2);
        app.press(30, |s| s.show_station_part(Part::Details));
        app.look(|s| {
            s.leave_station_part();
            assert_eq!(s.manage.part, Part::Overview);
        });
        if !app.look(|s| s.phone.on) {
            for menu in [Menu::More, Menu::PageSetUp] {
                app.press(60, move |s| {
                    s.show_station_part(Part::Public);
                    s.tablet.open(crate::tablet::Sheet::StationMenu(menu));
                });
            }
        }

        // Everything on the page and in the window with the times can be pressed, and has a name.
        app.press(30, |s| {
            s.dialog = None;
            s.show_away();
        });
        app.look(Station::show_away);
        app.wait(0.2);
        app.look(Station::show_schedule);
        app.wait(0.2);
        if language != "English" {
            let mut missed = app.look(|_| crate::words::tests::missed());
            missed.retain(|t| t.contains(" station") || t.contains("ecord") || t.contains("code"));
            assert!(missed.is_empty(), "{device:?}: {missed:#?}");
        }
    }
}

/// A station of the network stands on the screen by itself, asks for its password, and its owner chooses the receivers there.
#[gpui::test]
fn stations_have_a_screen_of_their_own(cx: &mut TestAppContext) {
    use std::time::{Duration, Instant};
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        let folder = app.look(|_| crate::config::folder().unwrap());
        let radio = "sdr://127.0.0.1:9";
        let shack = Shack::start(&Config {
            name: "Shack".into(),
            password: SECRET.into(),
            listen: Ipv4Addr::LOCALHOST.into(),
            port: 0,
            findable: false,
            radios: vec![radio.into()],
            file: Some(folder.join("station.toml")),
            restarts: true,
            ..Config::default()
        })
        .unwrap();
        let settings = format!("password = \"{SECRET}\"\nradio = [\"{radio}\"]\n");
        std::fs::write(folder.join("station.toml"), settings).unwrap();
        let address = format!("station://{}", shack.address());
        app.look(|s| {
            // Nothing answers a search here, which would empty the list.
            s.distant.looked = Some(Instant::now() + Duration::from_secs(3600));
            s.distant.found = vec![FoundStation {
                name: "Shack".into(),
                address: address.clone(),
            }];
        });
        // It is offered where a radio is chosen, too.
        assert_eq!(app.look(|s| s.offered_stations().len()), 1);
        app.listen();
        app.call("show", json!({"screen": "Stations"}));
        app.wait(0.2);
        let sees = |app: &mut Running, name: &str| {
            let all = app.heard();
            assert!(
                all.iter().any(|n| n.name.contains(name)),
                "{device:?}: {name}: {all:#?}"
            );
        };
        sees(&mut app, "Shack");
        // Somebody new is told what to do at the other computer, and sees there what has appeared.
        app.look(|s| s.show_new_station(""));
        for (computer, _) in crate::new_station::Computer::ALL {
            for (plug, _) in crate::new_station::Plug::ALL {
                app.look(|s| {
                    s.manage.computer = computer;
                    s.manage.plug = plug;
                });
                app.wait(0.1);
            }
        }
        sees(&mut app, "Use this one, Shack");
        app.look(|s| s.manage.computer = crate::new_station::Computer::Pi);
        app.wait(0.1);
        sees(&mut app, "Copy the line");
        let told = app.call(
            "remote_stations",
            json!({"new_station": "raspberry pi", "radio_at": "Transceiver"}),
        );
        let line = told["line_to_run_there"].as_str().unwrap().to_string();
        assert!(line.contains("perfect-sdr-station --install"), "{line}");
        app.look(|s| s.take_station(&address));
        assert_eq!(app.look(|s| s.text(ADDRESS).to_string()), address);
        assert_eq!(app.look(|s| s.editing), Some(PASSWORD));
        app.look(|s| {
            s.texts.insert(PASSWORD, SECRET.into());
            s.connect_new_station();
            assert_eq!(s.manage.open.as_ref(), Some(&address));
            assert!(s.offered_stations().is_empty());
            s.show_station_part(Part::Receivers);
        });
        let limit = Instant::now() + Duration::from_secs(60);
        while app.look(|s| s.manage.radios.is_empty()) {
            assert!(Instant::now() < limit, "{device:?}: it says nothing");
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.1);
        }
        app.wait(0.2);
        sees(&mut app, radio);
        // What it receives with stands below it, also if it is the only one.
        sees(&mut app, "Network receiver");
        app.look(|s| {
            s.texts
                .insert(crate::manage::RADIOS, "localhost:1234".into());
            s.add_station_radio();
            assert_eq!(s.manage.radios, [radio, "localhost:1234"]);
            s.toggle_station_radio(radio);
            assert_eq!(s.manage.radios, ["localhost:1234"]);
            // It can still be chosen again.
            s.toggle_station_radio(radio);
            s.toggle_station_radio("localhost:1234");
            // All on USB, and the one in the network stays.
            s.toggle_takes_all();
            assert_eq!(s.manage.radios, ["all", radio]);
            s.toggle_takes_all();
            assert_eq!(s.manage.radios.last().unwrap(), radio);
            s.manage.radios.clear();
            s.save_setup();
            assert!(s.notice.as_ref().unwrap().0.contains("needs a receiver"));
            s.texts
                .insert(crate::manage::RADIOS, "localhost:1234".into());
            s.add_station_radio();
            s.save_setup();
        });
        let limit = Instant::now() + Duration::from_secs(60);
        let kept = || std::fs::read_to_string(folder.join("station.toml")).unwrap();
        while !kept().contains("radio = [\"localhost:1234\"]") {
            assert!(Instant::now() < limit, "{device:?}: {}", kept());
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.1);
        }
    }
}

/// How this is said in the language of the app.
fn shown(app: &mut Running, text: &'static str) -> String {
    app.look(|_| crate::words::t(text).to_string())
}

/// Everything a transceiver has is used from afar, and nothing has to be set up for it in the app.
#[gpui::test]
fn the_controls_of_a_transceiver_come_with_its_station(cx: &mut TestAppContext) {
    let (address, told) = super::transceiver::radio();
    let mut all = perfect_sdr_rig::definitions().iter();
    let model = all.find(|r| r.name.ends_with("TS-590S")).unwrap();
    let shack = Shack::start(&Config {
        name: "Shack".into(),
        password: SECRET.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: Vec::new(),
        transceiver: Some(Transceiver {
            address: Address::Radio {
                radio: model.clone(),
                place: Place::Network {
                    host: address,
                    user: String::new(),
                    password: String::new(),
                },
                civ: None,
            },
            keying: Keying::Command,
            sound: "alsa:not there".into(),
            volume_db: 0.0,
            send_sound: String::new(),
            send_volume_db: 0.0,
        }),
        ..Config::default()
    })
    .unwrap();
    let station = format!("station://{}", shack.address());
    let mut app = Running::start(cx, Device::Computer);
    // Address and password in one line, as another device has copied them.
    app.look(|s| {
        s.texts.insert(ADDRESS, format!("{station}#{SECRET}"));
        s.connect_remote();
        assert_eq!(s.text(ADDRESS), station);
    });
    app.until("connected", |s| {
        s["transceiver"]["connected"] == true && s["transceiver"]["frequency_hz"] == 7.1e6
    });
    app.look(|s| assert_eq!(s.option(WAY), STATION_RIG));
    app.call("transceiver", json!({"control": "nb", "value": "1"}));
    app.call("transceiver", json!({"frequency_hz": 7.05e6}));
    let is_told = |what: &str| told.lock().unwrap().iter().any(|t| t == what);
    super::transceiver::until(&mut app, "set", |s| {
        s["controls"]["nb"]["value"] == "1" && s["frequency_hz"] == 7.05e6
    });
    assert!(is_told("NB1") && is_told("FA00007050000"));
    app.call(
        "transceiver",
        json!({"action": "command", "command": "FA;"}),
    );
    super::transceiver::until(&mut app, "answer", |s| {
        (s["last_command"].as_str()).is_some_and(|a| a.contains("FA00007050000"))
    });

    // How well the line carries stands with the station.
    let device = app.look(|s| {
        let all = s.radios.iter();
        all.map(|r| r.device)
            .find(|d| s.has_station_rig(*d))
            .unwrap()
    });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.look(|s| s.carries_words(device)).is_none() {
        assert!(std::time::Instant::now() < end, "the line is not measured");
        app.wait(0.1);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let list = app
        .call("remote_stations", json!({"search": false}))
        .to_string();
    assert!(list.contains("\"controls_a_transceiver\":true"), "{list}");

    // It is copied for the next device by a person, and by nobody else.
    app.look(|s| {
        s.copy_station(&station);
        assert_eq!(s.copy.take().unwrap(), format!("{station}#{SECRET}"));
        s.remote = true;
        s.copy_station(&station);
        assert!(s.copy.is_none());
        s.remote = false;
        // Without the station everything is as before.
        s.forget_address(&station);
    });
    app.wait(0.5);
    app.look(|s| assert!(!s.is_on(SWITCH) && s.option(WAY) != STATION_RIG));
}

#[gpui::test]
fn the_transceiver_of_this_computer_is_shared(cx: &mut TestAppContext) {
    let (mut app, _) = super::transceiver::connected(cx);
    app.look(|s| {
        s.radios.retain(crate::station::Radio::is_sample);
        s.toggle(ON);
        assert!(s.is_on(ON) && s.is_on(RIG));
    });
    app.wait(0.5);
    app.look(|s| {
        let station = s
            .distant
            .sharing
            .station()
            .expect("the station has not started");
        assert_eq!(station.guests().len(), 0);
    });
    let state = app.call("transceiver", json!({}));
    assert!(state["status"].to_string().contains("shared"), "{state}");
    app.look(|s| s.toggle(ON));
    super::transceiver::until(&mut app, "it comes back", |s| s["connected"] == true);
}

/// A device without the password asks, and is connected once the owner has said yes on another device.
#[gpui::test]
fn a_new_device_is_let_in_by_one_that_is_connected(cx: &mut TestAppContext) {
    use perfect_sdr_engine::{Access, Engine, Settings};
    use std::time::{Duration, Instant};
    for device in Device::ALL {
        let (_shack, address) = shack();
        let mut app = Running::start(cx, device);
        let asks = |app: &mut Running| app.look(|s| s.distant.approval.asking.is_some());
        let step = |app: &mut Running| {
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.1);
        };
        // Nobody is there who could say yes.
        app.call("remote_stations", json!({"ask_owner": address}));
        let limit = Instant::now() + Duration::from_secs(60);
        while asks(&mut app) {
            assert!(Instant::now() < limit, "{device:?}: it still asks");
            step(&mut app);
        }
        let error = app.try_call("remote_stations", json!({"ask_owner": "no address"}));
        assert!(error.unwrap_err().contains("no address"));

        let (owner, _audio) = Engine::start(Settings::default());
        owner.set_access(Access {
            password: SECRET.into(),
            name: "Owner".into(),
            ..Default::default()
        });
        owner.set_frequency(145.5e6);
        owner.connect(&address);
        while owner.status().station.is_none() {
            assert!(
                Instant::now() < limit,
                "{device:?}: the owner does not get in"
            );
            step(&mut app);
        }
        app.look(|s| {
            s.distant.looked = Some(Instant::now() + Duration::from_secs(3600));
            s.distant.found = vec![FoundStation {
                name: "Shack".into(),
                address: address.clone(),
            }];
            s.take_station(&address);
        });
        app.listen();
        let number = loop {
            assert!(Instant::now() < limit, "{device:?}: no number");
            // The station has to see the owner first.
            if !asks(&mut app) {
                app.look(|s| s.ask_to_be_let_in());
            }
            step(&mut app);
            if let Some(number) = app.look(|s| s.distant.approval.asking.as_ref()?.number.clone()) {
                break number;
            }
        };
        app.wait(0.2);
        let all = app.heard();
        assert!(
            all.iter().any(|n| n.name.contains(&number)),
            "{device:?}: {all:#?}"
        );
        let told = app.call("remote_stations", json!({}));
        assert_eq!(told["asking_the_owner"]["number"], number.as_str());
        let knock = loop {
            assert!(Instant::now() < limit, "{device:?}: the owner is not asked");
            step(&mut app);
            if let Some(knock) = owner
                .status()
                .station
                .and_then(|s| s.knocks.first().cloned())
            {
                break knock;
            }
        };
        assert_eq!(knock.code, number);
        owner.admit(knock.id, true);
        let station = crate::remote::station_of(&address);
        let code = loop {
            assert!(Instant::now() < limit, "{device:?}: it is not let in");
            step(&mut app);
            if let Some(code) = app.look(|s| s.distant.passwords.get(&station).cloned()) {
                break code;
            }
        };
        assert!(code.contains('/') && code != SECRET, "{code}");
        app.look(|s| {
            assert_eq!(s.manage.open.as_ref(), Some(&address));
            assert!(s.distant.approval.asking.is_none());
            assert!(s.text(PASSWORD).is_empty());
        });
        // Giving up takes the question away at the station.
        app.look(|s| s.forget_address(&address));
        loop {
            assert!(Instant::now() < limit, "{device:?}: no second number");
            if !asks(&mut app) {
                app.call("remote_stations", json!({"ask_owner": address}));
            }
            step(&mut app);
            if app
                .look(|s| s.distant.approval.asking.as_ref()?.number.clone())
                .is_some()
            {
                break;
            }
        }
        while owner.status().station.is_none_or(|s| s.knocks.is_empty()) {
            assert!(
                Instant::now() < limit,
                "{device:?}: the owner is not asked again"
            );
            step(&mut app);
        }
        app.call("remote_stations", json!({"ask_owner": ""}));
        while owner.status().station.is_some_and(|s| !s.knocks.is_empty()) {
            assert!(Instant::now() < limit, "{device:?}: the question stays");
            step(&mut app);
        }
    }
}

/// The app of the owner asks the person, with the number that the new device shows.
#[gpui::test]
fn the_owner_is_asked_before_a_new_device_gets_in(cx: &mut TestAppContext) {
    use crate::records::Ask;
    use perfect_sdr_engine::knock;
    use std::time::{Duration, Instant};
    let (_shack, address) = shack();
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "radio",
        json!({"action": "connect", "radio": address, "password": SECRET}),
    );
    app.call("receiver", json!({"frequency_hz": 145.5e6, "mode": "NFM"}));
    app.until("the station is not heard", hears);
    let limit = Instant::now() + Duration::from_secs(120);
    let comes = |app: &mut Running| loop {
        assert!(Instant::now() < limit, "nobody can be asked");
        let about = perfect_sdr_remote::About {
            name: "Phone".into(),
            ..Default::default()
        };
        if let Ok(knocking) = knock(&address, about, None) {
            let number = knocking.code().to_string();
            return (number, std::thread::spawn(move || knocking.wait()));
        }
        std::thread::sleep(Duration::from_millis(100));
        app.wait(0.1);
    };
    let asked = |app: &mut Running| loop {
        assert!(Instant::now() < limit, "the person is not asked");
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.1);
        if let Some(Ask::LetIn(_, knock)) = app.look(|s| s.question.clone()) {
            return knock;
        }
    };
    let closed = |app: &mut Running| {
        while app.look(|s| s.question.is_some() || s.dialog.is_some()) {
            assert!(Instant::now() < limit, "the question stays");
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.1);
        }
    };

    // Sent away with the button.
    let (number, waits) = comes(&mut app);
    let knock = asked(&mut app);
    let (text, yes) = app.look(|s| s.question_text());
    assert!(text.contains("Phone") && text.contains(&number), "{text}");
    assert_eq!((yes, knock.code.as_str()), ("Allow", number.as_str()));
    let told = app.call("remote_stations", json!({}));
    let waiting = &told["in_use"][0]["devices_that_ask_to_be_let_in"][0];
    assert_eq!(waiting["number"], number.as_str());
    app.look(|s| s.answer_no());
    assert!(waits.join().unwrap().is_err());
    closed(&mut app);

    // Sent away by a tool.
    let (_, waits) = comes(&mut app);
    let knock = asked(&mut app);
    assert_eq!(app.look(|s| s.knocks()).len(), 1);
    app.call("remote_stations", json!({"send_away": knock.id}));
    assert!(waits.join().unwrap().is_err());
    closed(&mut app);
    let (_, second) = comes(&mut app);

    // Let in.
    let knock = asked(&mut app);
    app.call("remote_stations", json!({"let_in": knock.id}));
    let code = second.join().unwrap().unwrap();
    assert!(code.starts_with("Phone/"), "{code}");
    closed(&mut app);
    assert!(perfect_sdr_remote::dial(&address, &code, Default::default()).is_ok());
    let gone = app.try_call("remote_stations", json!({"let_in": knock.id}));
    assert!(gone.unwrap_err().contains("does not wait"));
}
