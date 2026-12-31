// SPDX-License-Identifier: MPL-2.0

//! Several callbooks at once, the card on every screen, and completing contacts.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::lookup::Source;
use crate::station::{Screen, Station};

type Asked = Arc<Mutex<Vec<String>>>;

/// A server that answers each address in its own way, as often as somebody asks.
fn server(answer: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static) -> (String, Asked) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let told = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") {
                if stream.read_exact(&mut byte).is_err() {
                    break;
                }
                request.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&request).to_string();
            let path = request.split(' ').nth(1).unwrap_or("").to_string();
            let (status, body) = answer(&path);
            told.lock().unwrap().push(path);
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        }
    });
    (address, asked)
}

/// HamQTH knows the name and the grid, QRZCQ another name and the address, callook.info one station of the USA.
fn callbooks(path: &str) -> (u16, Vec<u8>) {
    let text = match path {
        p if p.starts_with("/api/v2/callbook/DL0XYZ") => {
            r#"{"callsign":"DL0XYZ","nick":"Eva","qth":"Teststadt","dxcc":230,"cq":14,"itu":28,
            "location":{"lat":50.0,"lon":8.5,"grid":"JO40"},"region":{"dok":"F05"}}"#
        }
        p if p.starts_with("/api/v2/callbook/") => return (404, b"{}".to_vec()),
        p if p.starts_with("/xml?username=") => {
            "<QRZCQDatabase><Session><Key>k9k9</Key></Session></QRZCQDatabase>"
        }
        p if p.contains("callsign=DL0XYZ") => {
            "<QRZCQDatabase><Callsign><call>DL0XYZ</call><name>Berta Example</name><address>Test Road 1</address>\
             <city>Teststadt</city><zip>12345</zip><website>example.com</website></Callsign>\
             <Session><Key>k9k9</Key></Session></QRZCQDatabase>"
        }
        p if p.starts_with("/xml?") => {
            "<QRZCQDatabase><Session><Key>k9k9</Key><Error>Not found: X</Error></Session></QRZCQDatabase>"
        }
        p if p.starts_with("/KZ9ZZZ/json") => r#"{"status": "INVALID"}"#,
        "/canada.zip" => {
            let line = "VE9ZZZ;Ada;Example;1 Test Road;Fredericton;NB;E3B1A1;A;B;;;;;;;;;\n";
            return (200, crate::lookup::zip_of(&[("amateur_delim.txt", line)]));
        }
        _ => return (404, Vec::new()),
    };
    (200, text.as_bytes().to_vec())
}

impl Running {
    /// Lets all callbooks be on this computer, and uses these.
    fn callbooks(&mut self, names: &str) -> Asked {
        let (address, asked) = server(callbooks);
        self.look(|s| s.lookup.server = Some(address));
        self.call(
            "set",
            json!({"values": {
                "HamQTH key": "hqk_secret", "QRZCQ user": "Q1ABC", "QRZCQ password": "topsecret",
            }}),
        );
        self.call("lookup", json!({"callbooks": names}));
        asked
    }

    fn until_so(&mut self, what: &str, done: impl Fn(&mut Station) -> bool) {
        let limit = Instant::now() + Duration::from_secs(60);
        while !self.look(&done) {
            assert!(Instant::now() < limit, "{what}");
            std::thread::sleep(Duration::from_millis(20));
            self.wait(0.1);
        }
    }

    fn found(&mut self, call: &str) -> Value {
        self.call("lookup", json!({"callsign": call}));
        let asked = call.to_string();
        self.until_so("an answer", move |s| !s.is_asking(&asked));
        self.look(|s| s.lookup_state(call))
    }

    fn entry_field(&mut self, id: &str, name: &str) -> String {
        let entry = self.look(|s| s.entry(id)).unwrap();
        entry.get(name).to_string()
    }

    fn log_one(&mut self, contact: Value) -> String {
        let new = self.call("log_contact", contact);
        new["id"].as_str().unwrap().to_string()
    }
}

#[gpui::test]
fn the_first_callbook_that_knows_something_wins(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let asked = app.callbooks("HamQTH, QRZCQ, callook.info");
    let person = &app.found("DL0XYZ")["person"];
    assert_eq!(person["name"], "Eva");
    assert_eq!(person["grid"], "JO40");
    assert_eq!(person["web"], "https://example.com");
    let address = person["address"].as_array().unwrap();
    assert!(address.contains(&json!("Test Road 1")), "{person:#}");
    assert_eq!(person["source"], "HamQTH, QRZCQ");
    // Nobody asks the callbook of the USA for a station in Germany.
    let paths = asked.lock().unwrap().clone();
    assert!(!paths.iter().any(|p| p.contains("json")), "{paths:?}");

    // In another order it is another name, and nobody is asked again.
    app.look(|s| s.move_source(Source::Qrzcq, true));
    let person = &app.found("DL0XYZ")["person"];
    assert_eq!(
        (&person["name"], &person["grid"]),
        (&json!("Berta"), &json!("JO40"))
    );
    assert_eq!(asked.lock().unwrap().len(), paths.len());
    app.call("lookup", json!({"callbooks": "HamQTH"}));
    assert_eq!(app.found("DL0XYZ")["person"]["web"], "");
    let wrong = json!({"callbooks": "HamQTH, Nobody"});
    assert!(app.try_call("lookup", wrong).is_err());
}

/// The page of the logbook with the callbooks: one list, and what the chosen line needs beside it.
#[gpui::test]
fn the_page_shows_one_callbook_or_what_is_for_all(cx: &mut TestAppContext) {
    use crate::log_parts::{Beside, Part};
    for device in [Device::Computer, Device::Ipad, Device::IpadUpright] {
        let mut app = Running::start(cx, device);
        app.callbooks("Your logbook, HamQTH, QRZCQ");
        app.look(|s| s.open_settings(crate::lookup::PAGE));
        let beside = |app: &mut Running| app.look(|s| (s.logbook_part(), s.callbook_beside()));
        assert_eq!(beside(&mut app), (Part::Callbook, Beside::Callbook));
        // A callbook without its account says so, and the one that has its key does not.
        app.look(|s| s.open_callbook(Source::Qrz));
        assert!(!app.look(|s| s.callbook_lacks(Source::HamQth)));
        app.look(|s| s.switch_source(Source::Qrz));
        assert!(app.look(|s| s.callbook_lacks(Source::Qrz)));
        assert!(!app.look(|s| s.callbook_lacks(Source::Logbook)));
        for other in Beside::OTHERS {
            // The presses before may have left the page.
            app.look(|s| s.choose_log_part(Part::Callbook));
            app.look(|s| s.show_callbook_beside(other));
            assert_eq!(beside(&mut app), (Part::Callbook, other));
            app.press(90, move |s| {
                s.dialog = None;
                s.choose_log_part(Part::Callbook);
                s.show_callbook_beside(other);
            });
        }
        // Choosing a callbook brings it back, and so does whoever comes for the settings.
        app.look(|s| s.choose_log_part(Part::Callbook));
        app.look(|s| s.open_callbook(Source::HamQth));
        assert_eq!(beside(&mut app).1, Beside::Callbook);
        app.look(|s| s.show_callbook_beside(Beside::Options));
        app.look(|s| s.open_settings(crate::lookup::PAGE));
        assert_eq!(beside(&mut app).1, Beside::Callbook);
        app.press(90, |s| {
            s.dialog = None;
            s.choose_log_part(Part::Callbook);
            s.open_callbook(Source::Qrzcq);
        });
        // At the contacts nothing opens it by itself.
        app.look(|s| s.open_callbook(Source::HamQth));
        app.look(|s| s.choose_log_part(Part::Contacts));
        app.look(|s| s.show_callbook_beside(Beside::Test));
        assert_eq!(beside(&mut app), (Part::Contacts, Beside::Callbook));
    }
}

#[gpui::test]
fn the_service_from_before_stays(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let order = |app: &mut Running| app.look(|s| s.sources());
    assert_eq!(order(&mut app), [Source::Logbook, Source::HamQth]);
    app.call("set", json!({"values": {"Callbook service": "QRZ.com"}}));
    assert_eq!(order(&mut app), [Source::Logbook, Source::Qrz]);
    app.look(|s| s.switch_source(Source::Callook));
    assert_eq!(
        order(&mut app),
        [Source::Logbook, Source::Qrz, Source::Callook]
    );
    app.call(
        "set",
        json!({"values": {"Callbook service": "Only the country file"}}),
    );
    assert_eq!(order(&mut app), [Source::Logbook]);
    app.look(|s| s.switch_source(Source::Logbook));
    assert_eq!(order(&mut app), []);
    // Everything is there again after a start.
    app.wait(3.0);
    let mut app = app.start_again(cx);
    assert_eq!(app.look(|s| s.sources()), []);
}

#[gpui::test]
fn the_test_shows_answers_without_secrets(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.callbooks("Your logbook, QRZCQ, HamQTH, HamCall.net, callook.info");
    app.call("lookup", json!({"test": "DL0XYZ"}));
    app.until_so("answers", |s| {
        let test = &s.lookup.test.as_ref().unwrap().1;
        test.iter().all(|t| t.words != "Asking")
    });
    let state = app.call("lookup", json!({"list": true}));
    let answers = state["test"]["answers"].as_array().unwrap();
    let of = |name: &str| answers.iter().find(|a| a["callbook"] == name).unwrap();
    let raw = of("QRZCQ")["answer"].as_str().unwrap();
    assert!(raw.contains("Berta Example"), "{raw}");
    assert!(of("HamQTH")["answer"].as_str().unwrap().contains("Eva"));
    assert_eq!(of("Your logbook")["result"], "0 contacts");
    assert!(
        of("HamCall.net")["result"]
            .as_str()
            .unwrap()
            .contains("Enter your")
    );
    let text = state.to_string();
    for secret in ["topsecret", "hqk_secret", "k9k9"] {
        assert!(!text.contains(secret), "{secret}");
    }
    // A password is only shown to the person who asks for it.
    assert!(app.look(|s| s.hides("QRZCQ password")));
    app.look(|s| s.show_secret("QRZCQ password"));
    assert!(!app.look(|s| s.hides("QRZCQ password")));
    assert_eq!(app.state()["texts"]["QRZCQ password"], "(set)");
}

#[gpui::test]
fn completes_chosen_contacts(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Look up while logging": false}}));
    let first = app.log_one(json!({"call": "DL0XYZ", "name": "Old", "grid": "JO41"}));
    let second = app.log_one(json!({"call": "DL0XYZ"}));
    let other = app.log_one(json!({"call": "DL5ABC"}));
    assert_eq!(app.entry_field(&second, "NAME"), "");
    let asked = app.callbooks("Your logbook, HamQTH, QRZCQ");
    app.call("lookup", json!({"complete": [first, second]}));
    app.until_so("done", |s| !s.is_completing());
    // What was there stays, and what an earlier contact says comes first.
    assert_eq!(app.entry_field(&first, "NAME"), "Old");
    assert_eq!(app.entry_field(&first, "GRIDSQUARE"), "JO41");
    assert_eq!(app.entry_field(&first, "WEB"), "https://example.com");
    assert_eq!(app.entry_field(&second, "NAME"), "Old");
    assert_eq!(app.entry_field(&other, "NAME"), "");
    assert!(!asked.lock().unwrap().iter().any(|p| p.contains("DL5ABC")));

    app.call("lookup", json!({"complete": [first], "fields": "all"}));
    app.until_so("done", |s| !s.is_completing());
    assert_eq!(app.entry_field(&first, "NAME"), "Eva");
    assert_eq!(app.entry_field(&first, "GRIDSQUARE"), "JO40");
    assert!(app.entry_field(&first, "ADDRESS").contains("Test Road 1"));
    // Everything was saved before.
    let folder = crate::files::folder(crate::files::Folder::Documents).unwrap();
    let backups = std::fs::read_dir(folder).unwrap().filter_map(Result::ok);
    let names = backups.map(|f| f.file_name().to_string_lossy().to_string());
    assert!(
        names
            .filter(|n| n.starts_with("Before the callbook"))
            .count()
            >= 2
    );

    for wrong in [
        json!({"complete": ["nobody"]}),
        json!({"complete": "DL0XYZ"}),
        json!({"complete": [first], "fields": "some"}),
    ] {
        assert!(app.try_call("lookup", wrong.clone()).is_err(), "{wrong}");
    }
}

#[gpui::test]
fn takes_over_the_last_comment_if_one_wants_it(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("lookup", json!({"callbooks": "Your logbook"}));
    app.log_one(json!({"call": "DL0XYZ", "name": "Eva", "comment": "Has a new dog"}));
    let next = app.log_one(json!({"call": "DL0XYZ"}));
    assert_eq!(app.entry_field(&next, "NAME"), "Eva");
    assert_eq!(app.entry_field(&next, "COMMENT"), "");
    app.call(
        "set",
        json!({"values": {"Comment from the last contact": true}}),
    );
    let next = app.log_one(json!({"call": "DL0XYZ"}));
    assert_eq!(app.entry_field(&next, "COMMENT"), "Has a new dog");
}

#[gpui::test]
fn loads_a_list_onto_this_device(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let asked = app.callbooks("Your logbook");
    app.call("lookup", json!({"load": "List of Canada"}));
    app.until_so("loaded", |s| !s.is_loading_callbook(Source::Canada));
    // It is switched on by itself then.
    assert!(app.look(|s| s.sources()).contains(&Source::Canada));
    let state = app.found("VE9ZZZ");
    assert_eq!(state["person"]["name"], "Ada", "{state:#}");
    assert_eq!(state["person"]["source"], "List of Canada");
    assert_eq!(asked.lock().unwrap().len(), 1);
    app.look(|s| s.forget_callbook(Source::Canada));
    assert_eq!(app.look(|s| s.callbook_state(Source::Canada)), "Not loaded");

    // A file of one's own.
    let file = app.home.join("calls.csv");
    std::fs::write(&file, "Call,Name,Grid\nQ1ABC,Maria,JO62\n").unwrap();
    app.call("lookup", json!({"callbook_file": file}));
    app.until_so("read", |s| !s.is_loading_callbook(Source::Own));
    assert_eq!(app.found("Q1ABC")["person"]["name"], "Maria");
}

/// The card opens where the person is.
#[gpui::test]
fn the_card_opens_on_every_screen(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.callbooks("Your logbook, HamQTH, QRZCQ");
        for screen in [Screen::Receive, Screen::Logbook, Screen::Awards] {
            app.look(|s| s.show(screen));
            app.look(|s| s.look_up_here("DL0XYZ"));
            app.until_so("an answer", |s| !s.is_asking("DL0XYZ"));
            app.listen();
            assert_eq!(app.look(|s| s.screen), screen);
            let names = app.heard().into_iter().flat_map(|n| [n.name, n.value]);
            let names: Vec<_> = names.filter(|n| !n.is_empty()).collect();
            for text in ["Eva", "Test Road 1", "example.com", "Copy address"] {
                assert!(
                    names.iter().any(|n| n.contains(text)),
                    "{text}, {device:?}, {screen:?}: {names:#?}"
                );
            }
        }
        // The page can be opened before anybody has answered.
        app.look(|s| {
            let _ = s.look_up("DL5ABC");
            s.open_page_of(0);
            assert!(s.shared.open.as_ref().unwrap().contains("DL5ABC"));
            s.shared.open = None;
            s.spot_looked_up();
        });
        assert_eq!(app.look(|s| s.screen), Screen::Spots);
        assert_eq!(
            app.look(|s| s.text(crate::cluster::CALL).to_string()),
            "DL5ABC"
        );
        app.wait(0.1);
    }
}

#[gpui::test]
fn the_card_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.callbooks("Your logbook, HamQTH, QRZCQ");
        app.found("DL0XYZ");
        app.press(60, |s| {
            s.dialog = None;
            s.show(Screen::Logbook);
            s.look_up_here("DL0XYZ");
        });
        // The callbooks in the settings, with an answer that is open.
        app.look(|s| s.test_callbooks("DL0XYZ")).unwrap();
        app.until_so("answers", |s| !s.is_asking("DL0XYZ"));
        app.press(60, |s| {
            s.open_settings(crate::lookup::PAGE);
            s.open_callbook(Source::Qrzcq);
        });
    }
}

#[gpui::test]
fn a_click_looks_somebody_up_also_if_nothing_is_done_by_itself(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Look up while logging": false}}));
    let asked = app.callbooks("HamQTH");
    app.look(|s| {
        s.texts
            .insert(crate::tablet::quick_log::LINE, "DL0XYZ 59 59".into())
    });
    std::thread::sleep(Duration::from_millis(800));
    app.wait(0.5);
    assert!(asked.lock().unwrap().is_empty());
    app.look(Station::open_look_up);
    app.until_so("an answer", |s| !s.is_asking("DL0XYZ"));
    let id = app.log_one(json!({"call": "DL0XYZ"}));
    assert_eq!(app.entry_field(&id, "NAME"), "Eva");
    let id = app.log_one(json!({"call": "DL5ABC"}));
    app.wait(0.5);
    assert_eq!(app.entry_field(&id, "NAME"), "");
}

#[gpui::test]
fn the_card_stands_beside_the_spots(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.callbooks("HamQTH");
    app.call("set", json!({"values": {"Lookup card beside lists": true}}));
    app.look(|s| {
        s.window = (1900.0, 1000.0);
        s.show(Screen::Spots);
        s.look_up_beside("DL0XYZ");
    });
    app.until_so("an answer", |s| !s.is_asking("DL0XYZ"));
    assert_eq!(
        app.look(|s| s.lookup.shown.clone()).as_deref(),
        Some("DL0XYZ")
    );
    // Without the switch a click in a list looks up nobody.
    app.call(
        "set",
        json!({"values": {"Lookup card beside lists": false}}),
    );
    app.look(|s| s.look_up_beside("DL5ABC"));
    assert_eq!(
        app.look(|s| s.lookup.shown.clone()).as_deref(),
        Some("DL0XYZ")
    );
}

/// How far it is and what the sun does there, also before anybody has answered.
#[gpui::test]
fn the_card_knows_the_light_and_the_way(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.texts.insert("Grid locator", "IO91".into());
    });
    app.wait(0.2);
    app.look(|s| {
        s.show(Screen::Awards);
        s.set_option(crate::units::DISTANCES, "Miles");
        s.look_up_here("DL0XYZ");
    });
    app.wait(0.2);
    app.listen();
    let heard = app.heard().into_iter().flat_map(|n| [n.name, n.value]);
    let heard = heard.collect::<Vec<_>>().join("\n");
    for text in [" mi, ", "Sunrise ", "by the sun", "Google Earth"] {
        assert!(heard.contains(text), "{text}: {heard}");
    }
    app.look(|s| {
        s.set_option(crate::units::DISTANCES, "km");
        s.looked_up_in_earth();
        let file = s.propagation.map_file.take().unwrap();
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.contains("DL0XYZ") && text.contains("The middle of the country"));
        let place = s.facts_of("DL0XYZ").place.unwrap();
        s.show_place(place);
        assert_eq!(s.screen, Screen::Propagation);
        assert_eq!(s.picked().unwrap().at, place);
    });
}
