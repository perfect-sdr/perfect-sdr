// SPDX-License-Identifier: MPL-2.0

//! Countries and awards from the logbook, and the callbook.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_entity::{List, Status};
use serde_json::{Value, json};

use super::{Device, Running, web};
use crate::station::{Screen, Station};

#[gpui::test]
fn knows_what_a_contact_would_be_worth(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let ask = |app: &mut Running, call: &'static str, hz, mode: &'static str| {
        app.look(move |s| s.standing(call, hz, mode))
    };
    let s = ask(&mut app, "DL0XYZ", 14.2e6, "USB");
    assert_eq!((s.entity, s.country), (Some(230), Status::New));
    app.call(
        "log_contact",
        json!({"call": "DL0XYZ", "frequency_hz": 14.2e6, "mode": "SSB"}),
    );
    let s = ask(&mut app, "DL1ABC", 14.2e6, "USB");
    assert_eq!((s.country, s.slot), (Status::Worked, Status::Worked));
    assert_eq!((s.call, s.zone), (Status::New, Status::Worked));
    let s = ask(&mut app, "DL1ABC", 14.03e6, "CW");
    assert_eq!((s.band, s.slot), (Status::Worked, Status::New));
    // Another callsign of the same person begins anew.
    let own = |call: &str| json!({"action": "add", "callsign": call, "grid": "JO62"});
    app.call("own_callsign", own("Q1ABC"));
    app.call("own_callsign", own("Q2ABC"));
    let s = ask(&mut app, "DL1ABC", 14.2e6, "USB");
    assert_eq!(s.country, Status::New);
}

const EVA: &str = r#"{"callsign":"DL0XYZ","nick":"Eva","qth":"Teststadt","dxcc":230,"cq":14,"itu":28,
    "location":{"lat":50.0,"lon":8.5,"grid":"JO40"},"region":{"dok":"F05"},"profile":"https://www.hamqth.com/dl0xyz"}"#;

impl Running {
    /// Lets the callbook be a server on this computer that gives these answers.
    fn callbook(
        &mut self,
        answers: Vec<(&'static str, &'static str)>,
    ) -> std::thread::JoinHandle<Vec<String>> {
        let (server, asked) = web(answers);
        self.look(|s| s.lookup.server = Some(server));
        self.call("set", json!({"values": {"HamQTH key": "hqk_1"}}));
        asked
    }

    fn until_known(&mut self, call: &str) -> Value {
        let limit = Instant::now() + Duration::from_secs(60);
        loop {
            let state = self.look(|s| s.lookup_state(call));
            if state["asking"] == false {
                return state;
            }
            assert!(Instant::now() < limit, "{state:#}");
            std::thread::sleep(Duration::from_millis(20));
            self.wait(0.1);
        }
    }

    fn until_true(&mut self, what: &str, done: impl Fn(&mut Station) -> bool) {
        let limit = Instant::now() + Duration::from_secs(60);
        while !self.look(&done) {
            assert!(Instant::now() < limit, "{what}");
            std::thread::sleep(Duration::from_millis(20));
            self.wait(0.1);
        }
    }

    fn logged(&mut self, id: &str, name: &str) -> String {
        let entry = self.look(|s| s.entry(id)).unwrap();
        entry.get(name).to_string()
    }
}

#[gpui::test]
fn looks_up_a_callsign(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(2.5);
    // Without a key nobody is asked, and the country is known all the same.
    let state = app.call("lookup", json!({"callsign": "dl0xyz"}));
    assert_eq!(
        (&state["dxcc"], &state["cq_zone"]),
        (&json!(230), &json!(14))
    );
    assert!((1_000.0..3_000.0).contains(&state["distance_km"].as_f64().unwrap()));
    assert_eq!(
        (&state["asking"], &state["place_is_exact"]),
        (&json!(false), &json!(false))
    );
    assert!(state["note"].as_str().unwrap().contains("HamQTH key"));

    let asked = app.callbook(vec![("200 OK", EVA)]);
    app.call("lookup", json!({"callsign": "DL0XYZ"}));
    let state = app.until_known("DL0XYZ");
    assert_eq!(
        (&state["person"]["name"], &state["person"]["dok"]),
        (&json!("Eva"), &json!("F05"))
    );
    assert_eq!(state["place_is_exact"], true);
    // It is kept: the server would not answer a second time.
    app.call("lookup", json!({"callsign": "DL0XYZ"}));
    assert_eq!(app.until_known("DL0XYZ")["person"]["name"], "Eva");
    assert_eq!(asked.join().unwrap().len(), 1);

    for wrong in [json!({}), json!({"callsign": "not a call"})] {
        assert!(app.try_call("lookup", wrong).is_err());
    }
    // The key is told to nobody.
    assert_eq!(app.state()["texts"]["HamQTH key"], "(set)");
}

#[gpui::test]
fn a_wrong_key_is_tried_only_once(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let asked = app.callbook(vec![("401 Unauthorized", "{}")]);
    app.look(|s| s.look_up("DL0XYZ")).unwrap();
    let state = app.until_known("DL0XYZ");
    assert!(state["note"].as_str().unwrap().contains("key"), "{state:#}");
    assert_eq!(asked.join().unwrap().len(), 1);
    app.look(|s| s.texts.insert("Call", "DL1ABC".into()));
    std::thread::sleep(Duration::from_millis(800));
    app.wait(0.5);
    assert!(!app.look(|s| s.is_asking("DL1ABC")));
}

#[gpui::test]
fn completes_what_is_logged(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let asked = app.callbook(vec![("200 OK", EVA)]);
    // Logged before the answer comes.
    let new = app.call("log_contact", json!({"call": "DL0XYZ", "grid": "JO41"}));
    let id = new["id"].as_str().unwrap().to_string();
    app.until_true("completed", |s| s.contacts.iter().any(|c| c.name == "Eva"));
    asked.join().unwrap();
    assert_eq!(app.logged(&id, "DARC_DOK"), "F05");
    // What was heard on the air is right.
    assert_eq!(app.logged(&id, "GRIDSQUARE"), "JO41");

    // In the form the fields are filled, and emptied again for somebody else.
    app.look(|s| s.texts.insert("Call", "DL0XYZ".into()));
    app.wait(0.3);
    let form =
        |app: &mut Running| app.look(|s| [s.text("Name").to_string(), s.text("Grid").into()]);
    // What was heard before goes before the callbook.
    assert_eq!(form(&mut app), ["Eva", "JO41"]);
    app.look(|s| {
        s.texts.insert("Grid", "JO42".into());
        s.texts.insert("Call", "DL0".into())
    });
    app.wait(0.3);
    assert_eq!(form(&mut app), ["", "JO42"]);

    // Nothing is asked with the switch off.
    app.call("set", json!({"values": {"Look up while logging": false}}));
    app.call("log_contact", json!({"call": "DL5ABC"}));
    app.wait(0.5);
    assert!(!app.look(|s| s.is_asking("DL5ABC")));
}

#[gpui::test]
fn completes_the_whole_logbook(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("logbook", json!({"action": "import", "adif": super::ADIF}));
    assert!(!app.look(|s| {
        s.complete_logbook();
        s.is_completing()
    }));
    let _asked = app.callbook(vec![("200 OK", EVA), ("404 Not Found", "{}")]);
    let state = app.call("lookup", json!({"complete_logbook": true}));
    assert_eq!(state["completing"], true);
    app.until_true("done", |s| !s.is_completing());
    assert!(app.look(|s| {
        s.contacts
            .iter()
            .any(|c| c.call == "DL0XYZ" && c.name == "Eva")
    }));
}

#[gpui::test]
fn counts_awards(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("logbook", json!({"action": "import", "adif": super::ADIF}));
    let all = app.call("awards", json!({}));
    let list = all["awards"].as_array().unwrap();
    assert!(list.len() >= 25);
    let dxcc = list.iter().find(|a| a["id"] == "dxcc").unwrap();
    assert_eq!(dxcc["scores"][0]["worked"], 2);
    let lines = |app: &mut Running, more: Value| {
        let mut ask = json!({"award": "DXCC"});
        ask.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let state = app.call("awards", ask);
        state["lines_in_all"].as_u64().unwrap()
    };
    assert_eq!(lines(&mut app, json!({"lines": "Worked"})), 2);
    assert_eq!(lines(&mut app, json!({"lines": "Missing"})), 338);
    assert_eq!(
        lines(&mut app, json!({"lines": "Worked", "band": "20 m"})),
        1
    );
    assert_eq!(lines(&mut app, json!({"lines": "Worked", "mode": "CW"})), 0);
    for wrong in [
        json!({"award": "nonsense"}),
        json!({"band": "21 m"}),
        json!({"mode": "Smoke"}),
        json!({"lines": "Some"}),
        json!({"load_names": "ABC"}),
    ] {
        assert!(app.try_call("awards", wrong.clone()).is_err(), "{wrong}");
    }

    // An award of one's own, and one with a mistake.
    let folder = PathBuf::from(all["own_award_files"].as_str().unwrap());
    let own =
        "name = \"Two countries\"\nshort = \"Two\"\ncounts = \"entity\"\nneed = 2\nconfirm = []\n";
    std::fs::write(folder.join("two.toml"), own).unwrap();
    std::fs::write(folder.join("wrong.toml"), "name = 1").unwrap();
    app.look(|s| s.renew_awards());
    let all = app.call("awards", json!({"award": "two", "show": true}));
    assert_eq!(all["reached"], true, "{all:#}");
    assert_eq!(app.look(|s| s.screen), Screen::Awards);
    assert_eq!(
        app.call("awards", json!({}))["problems"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[gpui::test]
fn loads_names_and_countries(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let parks = "\"reference\",\"name\"\n\"DE-0001\",\"Test Park\"\n";
    let _asked = app.callbook(vec![("200 OK", parks), ("200 OK", "<html>sorry</html>")]);
    app.call("awards", json!({"load_names": "POTA"}));
    app.until_true("names", |s| s.is_loading_names().is_none());
    assert_eq!(app.look(|s| s.names_of(List::Pota).unwrap().len()), 1);
    let before = app.look(|s| s.country_file_words());
    app.look(|s| s.renew_countries());
    app.until_true("countries", |s| s.country_file_words() != "Loading");
    // What is no country file does not take the place of the good one.
    assert_eq!(app.look(|s| s.country_file_words()), before);
}

#[gpui::test]
fn awards_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        for (award, person) in [
            ("dxcc", None),
            ("vucc", None),
            ("pota-hunter", None),
            ("dxcc", Some("DL0XYZ")),
        ] {
            app.press(60, |s| {
                s.show(Screen::Awards);
                s.dialog = None;
                s.texts.insert(crate::awards::AWARD, award.into());
                s.lookup.shown = person.map(String::from);
            });
        }
    }
}
