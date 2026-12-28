// SPDX-License-Identifier: MPL-2.0

//! The list of all countries, callsigns that the person knows better, the lists of users and members, and the stations
//! in FT8 that are still needed.

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_entity::{Roster, Status, Step, Thing};
use serde_json::{Value, json};

use super::{Device, Running, web};
use crate::country_data::{CALL, COUNTRY, FIND, ORDER, PART, PARTS, RENEW, SHOWN};
use crate::ft8::needed::{ALARM, FRESH, FROM, NEEDED, ONLY};
use crate::ft8::{SHOWN as MESSAGES, needed};
use crate::members::WEEKLY;
use crate::station::Station;

impl Running {
    fn wait_until(&mut self, what: &str, done: impl Fn(&mut Station) -> bool) {
        let limit = Instant::now() + Duration::from_secs(60);
        while !self.look(&done) {
            assert!(Instant::now() < limit, "{what}");
            std::thread::sleep(Duration::from_millis(20));
            self.wait(0.1);
        }
    }

    fn numbers(&mut self) -> Vec<u16> {
        self.look(|s| s.country_lines().iter().map(|l| l.entity.number).collect())
    }
}

#[gpui::test]
fn lists_all_countries(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("logbook", json!({"action": "import", "adif": super::ADIF}));
    assert_eq!(app.numbers().len(), 340);
    let set = |app: &mut Running, name: &'static str, value: &'static str| {
        app.look(|s| s.options.insert(name, value));
    };
    set(&mut app, SHOWN, "Deleted");
    assert_eq!(app.numbers().len(), 62);
    set(&mut app, SHOWN, "Not worked");
    assert_eq!(app.numbers().len(), 338);
    set(&mut app, SHOWN, "All");
    assert_eq!(app.numbers().len(), 402);
    set(&mut app, ORDER, "Number");
    assert_eq!(app.numbers()[0], 1);
    // By name, prefix, number and callsign.
    for (find, number) in [
        ("fed. rep. of g", 230),
        ("3B9", 207),
        ("229", 229),
        ("DL0XYZ", 230),
    ] {
        app.look(|s| s.texts.insert(FIND, find.into()));
        assert_eq!(app.numbers(), [number], "{find}");
    }
    let line = app.look(|s| s.open_country()).unwrap();
    assert_eq!(line.marks.ever, Status::Worked);
    assert_eq!(line.bands, [("20 m", Status::Worked)]);
    // Another contact is seen at once, although the list is kept.
    app.call(
        "log_contact",
        json!({"call": "DL0XYZ", "frequency_hz": 7.1e6, "mode": "SSB"}),
    );
    let line = app.look(|s| s.open_country()).unwrap();
    assert_eq!(line.bands.len(), 2);

    let answer = app.call(
        "lookup",
        json!({"countries": "229", "countries_shown": "All"}),
    );
    let gdr = &answer["countries"][0];
    assert_eq!(
        (&gdr["deleted"], &gdr["end"]),
        (&json!(true), &json!("1990-10-02"))
    );
    for wrong in [
        json!({"countries": "all", "countries_shown": "Some"}),
        json!({"countries": "all", "order": "Luck"}),
        json!({"country_file": "best"}),
        json!({"country_file": "before"}),
        json!({"load_list": "Nobody"}),
        json!({"confirmed_by": "hearsay"}),
    ] {
        assert!(app.try_call("lookup", wrong.clone()).is_err(), "{wrong}");
    }
}

#[gpui::test]
fn special_callsigns_win_over_the_country_file(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let country = |app: &mut Running, call: &'static str| app.look(move |s| s.facts_of(call).dxcc);
    assert_eq!(country(&mut app, "Q1ABC"), None);
    // As a person does it, with a mistake at first.
    app.look(|s| {
        s.texts.insert(CALL, "Q1ABC".into());
        s.texts.insert(COUNTRY, "Atlantis".into());
        s.save_special();
    });
    assert_eq!(app.look(|s| s.text(CALL).to_string()), "Q1ABC");
    app.look(|s| {
        s.texts.insert(COUNTRY, "Malta".into());
        s.save_special();
    });
    assert_eq!(app.look(|s| s.text(CALL).to_string()), "");
    assert_eq!(country(&mut app, "Q1ABC"), Some(257));
    app.look(|s| s.undo_special());
    assert_eq!(country(&mut app, "Q1ABC"), None);
    app.look(|s| s.undo_special());
    assert_eq!(country(&mut app, "Q1ABC"), Some(257));

    // As another program does it. The second one is over.
    let special = |action: Value| json!({"special": action});
    let state = app.call(
        "lookup",
        special(
            json!({"callsign": "q2abc", "dxcc": "JA", "from": "2020-01-01", "to": "2020-01-31",
            "iota": "AS-007", "qsl_manager": "Q3ABC"}),
        ),
    );
    assert_eq!(state["special_callsigns"][1]["callsign"], "Q2ABC");
    assert_eq!(country(&mut app, "Q2ABC"), None);
    let then = app.look(|s| {
        s.countries()
            .find_on("Q2ABC", 20_200_115)
            .unwrap()
            .entity
            .number
    });
    assert_eq!(then, 339);
    app.call("lookup", special(json!({"action": "deactivate", "id": 0})));
    assert_eq!(country(&mut app, "Q1ABC"), None);
    app.call("lookup", special(json!({"action": "activate"})));
    assert_eq!(country(&mut app, "Q1ABC"), Some(257));
    app.call("lookup", special(json!({"action": "delete", "id": 0})));
    assert_eq!(country(&mut app, "Q1ABC"), None);
    for wrong in [
        json!({"callsign": "Q4ABC"}),
        json!({"callsign": "Q4ABC", "dxcc": "9999"}),
        json!({"callsign": "Q4ABC", "dxcc": "JA", "from": "soon"}),
        json!({"callsign": "Q4ABC", "dxcc": "JA", "from": "2026-02-01", "to": "2026-01-01"}),
        json!({"action": "delete", "id": 7}),
        json!({"action": "delete"}),
        json!({"action": "paint"}),
    ] {
        assert!(
            app.try_call("lookup", special(wrong.clone())).is_err(),
            "{wrong}"
        );
    }
    // They are still there after the next start.
    let mut app = app.start_again(cx);
    let own = app.look(|s| s.countries().own().to_vec());
    assert_eq!((own.len(), own[0].manager.as_str()), (1, "Q3ABC"));
}

/// Whoever types a country for a contact knows better than the file, for this callsign.
#[gpui::test]
fn a_typed_country_counts_for_the_callsign(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call(
        "log_contact",
        json!({"call": "Q5ABC", "frequency_hz": 14.2e6, "mode": "SSB", "fields": {"DXCC": "390"}}),
    );
    assert_eq!(app.look(|s| s.facts_of("Q5ABC").dxcc), Some(390));
    let standing = app.look(|s| s.standings("Q5ABC", 14.2e6, "SSB", &Default::default()));
    assert_eq!(standing.country.ever, Status::Worked);
}

#[gpui::test]
fn goes_back_to_the_country_file_before(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let before = app.look(|s| s.country_file_words());
    let file = app.look(|s| s.countries().version().to_string());
    // The same file, but of another day.
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/entity/data/cty.csv"
    ))
    .unwrap();
    let text = text.replace(&format!("VER{file}"), "VER20990101");
    let (server, asked) = web(vec![("200 OK", text.leak())]);
    app.look(|s| s.lookup.server = Some(server));
    assert_eq!(app.look(|s| s.former_country_file()), None);
    app.call("lookup", json!({"country_file": "newest"}));
    app.wait_until("the file", |s| !s.is_loading_countries());
    let newer = app.look(|s| s.country_file_words());
    assert_eq!(newer, "Of 2099-01-01");
    // What is asked says nothing about the person.
    let asked = asked.join().unwrap().concat();
    assert!(asked.starts_with("GET /cty.csv"), "{asked}");
    app.call("lookup", json!({"country_file": "before"}));
    assert_eq!(app.look(|s| s.country_file_words()), before);
    app.look(|s| s.use_former_countries());
    assert_eq!(app.look(|s| s.country_file_words()), newer);
}

/// Nobody is asked by itself unless that was chosen.
#[gpui::test]
fn renews_by_itself_only_if_that_is_chosen(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let (server, asked) = web(vec![
        ("200 OK", "nonsense"),
        ("200 OK", "Q1ABC,2026-01-02,10:00:00\r\n"),
    ]);
    app.look(|s| {
        s.lookup.server = Some(server.clone());
        s.members.server = Some(server);
        s.renew_awards();
    });
    app.wait(1.0);
    assert!(app.look(|s| !s.is_loading_countries() && !s.is_loading_roll(Roster::Lotw)));
    app.look(|s| s.set_option(RENEW, "Weekly"));
    app.wait_until("the country file", |s| s.is_loading_countries());
    app.wait_until("its end", |s| !s.is_loading_countries());
    // It was no good, and is not asked for again and again.
    app.wait(1.0);
    assert!(app.look(|s| !s.is_loading_countries()));
    app.look(|s| s.toggle(WEEKLY[0].1));
    app.wait_until("the list", |s| {
        s.member_of("Q1ABC").lotw == Some(20_260_102)
    });
    let asked = asked.join().unwrap();
    assert!(asked[0].starts_with("GET /cty.csv"));
    assert!(asked[1].contains("lotw-user-activity"), "{}", asked[1]);
    let state = app.call("lookup", json!({"callsign": "Q1ABC"}));
    assert_eq!(state["member_of"]["lotw_last_upload"], 20_260_102);
    let lists = app.call("lookup", json!({"lists": true}));
    assert_eq!(lists["lists"][0]["callsigns"], 1);
}

#[gpui::test]
fn shows_who_is_needed_in_ft8(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "FT8"}));
        app.call(
            "ft8",
            json!({"action": "start", "mode": "FT8", "frequency_hz": 14.074e6}),
        );
        let special = json!({"callsign": "Q3NAX", "dxcc": "Malta"});
        app.call("lookup", json!({"special": special}));
        let from = |answer: &Value| -> Vec<String> {
            let heard = answer["heard"].as_array().unwrap();
            let mut all: Vec<_> = heard.iter().filter_map(|h| h["from"].as_str()).collect();
            all.sort_unstable();
            all.dedup();
            all.into_iter().map(String::from).collect()
        };
        // Callsigns that do not exist have no country, but this one has now.
        app.call("set", json!({"values": {MESSAGES: ONLY}}));
        let answer = app.call("ft8", json!({"needed": "Country 0", "count": 500}));
        assert_eq!(from(&answer), ["Q3NAX"], "{device:?}");
        assert_eq!(answer["heard"][0]["needed"], "New country");
        // The same grid is new only once.
        let wrong = app.try_call("ft8", json!({"needed": "Country 0, Moon 1"}));
        assert!(wrong.unwrap_err().contains("Moon"));
        let answer = app.call("ft8", json!({"needed": "Grid 0", "count": 500}));
        let grids = from(&answer);
        assert!(grids.len() > 5 && grids.contains(&"Q6TIN".to_string()));
        app.call(
            "log_contact",
            json!({"call": "Q6TIN", "frequency_hz": 14.076e6, "mode": "FT8", "grid": "JO62"}),
        );
        app.call("ft8", json!({"needed": "Grid 0"}));
        let answer = app.call("ft8", json!({"count": 500}));
        assert!(!from(&answer).contains(&"Q6TIN".to_string()), "{device:?}");
        let answer = app.call(
            "ft8",
            json!({"needed": "Grid 0, unconfirmed", "count": 500}),
        );
        let tin = answer["heard"].as_array().unwrap();
        let tin = tin.iter().find(|h| h["from"] == "Q6TIN").unwrap();
        assert_eq!(tin["needed"], "Grid, not confirmed");
        // Who is in the log can be left out, and everybody who is in no list.
        app.call("set", json!({"values": {FRESH: true}}));
        let answer = app.call("ft8", json!({"count": 500}));
        assert!(!from(&answer).contains(&"Q6TIN".to_string()));
        app.call("set", json!({"values": {FROM: "LoTW users"}}));
        let answer = app.call("ft8", json!({"count": 500}));
        assert!(from(&answer).is_empty());
    }
}

#[gpui::test]
fn rings_for_needed_stations(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "FT8"}));
    app.call(
        "lookup",
        json!({"special": {"callsign": "Q3NAX", "dxcc": "Malta"}}),
    );
    app.call(
        "ft8",
        json!({"action": "start", "mode": "FT8", "frequency_hz": 14.074e6}),
    );
    let ring = |app: &mut Running| -> Vec<String> {
        app.look(|s| {
            s.set_ft8_wanted(needed::usual());
            s.ring_ft8_again();
            std::mem::take(&mut s.ft8.told)
        })
    };
    // Not without being asked to, and not while everything would be new.
    assert!(ring(&mut app).is_empty());
    app.look(|s| s.toggle(ALARM));
    assert!(ring(&mut app).is_empty());
    app.call("logbook", json!({"action": "import", "adif": super::ADIF}));
    let told = ring(&mut app);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with("Q3NAX on 20 m. New country, Malta"),
        "{told:?}"
    );
    // Once is enough for a while.
    assert!(ring(&mut app).is_empty());
    // Many are told together.
    app.look(|s| {
        s.texts.insert(NEEDED, String::new());
        s.toggle_ft8_wanted(Thing::Grid, Step::Ever);
        s.ring_ft8_again();
    });
    let told = app.look(|s| std::mem::take(&mut s.ft8.told));
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("needed stations. "), "{told:?}");
}

#[gpui::test]
fn countries_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.call(
            "lookup",
            json!({"special": {"callsign": "Q1ABC", "dxcc": "Malta"}}),
        );
        for part in 0..PARTS.len() {
            app.press(80, move |s| {
                s.show_countries(part);
                s.dialog = None;
            });
            assert!(app.look(|s| PARTS.contains(&s.option(PART))));
        }
        app.press(80, |s| {
            s.show(crate::station::Screen::Ft8);
            if !s.is_choosing_ft8() {
                s.choose_ft8_needed();
            }
        });
    }
}
