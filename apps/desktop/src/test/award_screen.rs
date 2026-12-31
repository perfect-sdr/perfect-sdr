// SPDX-License-Identifier: MPL-2.0

//! The Awards screen: numbers with lists behind them, marks, files and own awards.

use std::path::PathBuf;

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::award_lists::{CONTACTS, LIST, MAP, MATRIX, PART, PARTS};
use crate::award_marks::Mark;
use crate::awards::{COUNTRIES, OWN, SHOWN, VIEW};
use crate::station::{Screen, Station};

/// Fields of a contact as ADIF writes them.
fn adif(contacts: &[&str]) -> String {
    let line = |text: &&str| {
        let fields = text.split_whitespace().map(|f| {
            let (name, value) = f.split_once('=').unwrap();
            format!("<{name}:{}>{value}", value.len())
        });
        fields.collect::<String>() + "<EOR>\n"
    };
    "<EOH>".to_string() + &contacts.iter().map(line).collect::<String>()
}

/// Germany in three stages of its life, Austria only worked, and France granted.
const CONTACTS_MADE: [&str; 6] = [
    "CALL=DL0XYZ BAND=20m MODE=SSB QSO_DATE=20240501 TIME_ON=1200 QSL_RCVD=Y",
    "CALL=DL0XYZ BAND=40m MODE=CW QSO_DATE=20250501 TIME_ON=1200 LOTW_QSL_RCVD=Y",
    "CALL=DL1ABC BAND=20m MODE=FT8 QSO_DATE=20260501 TIME_ON=1200",
    "CALL=OE1ABC BAND=20m MODE=FT8 QSO_DATE=20260502 TIME_ON=1200 EQSL_QSL_RCVD=Y",
    "CALL=F1ABC BAND=15m MODE=CW QSO_DATE=20260503 TIME_ON=1200 QSL_RCVD=Y CREDIT_GRANTED=DXCC:card",
    "CALL=OE2ABC BAND=2m MODE=FM QSO_DATE=20260504 TIME_ON=1200",
];

impl Running {
    fn with_contacts(&mut self) {
        let text = adif(&CONTACTS_MADE);
        self.call("logbook", json!({"action": "import", "adif": text}));
    }

    /// What the tool says about DXCC.
    fn dxcc(&mut self, more: Value) -> Value {
        let mut ask = json!({"award": "dxcc"});
        let more = more.as_object().unwrap().clone();
        ask.as_object_mut().unwrap().extend(more);
        self.call("awards", ask)
    }
}

fn row<'a>(state: &'a Value, name: &str) -> &'a Value {
    let rows = state["totals"].as_array().unwrap();
    rows.iter().find(|r| r["row"] == name).unwrap()
}

fn all_of<'a>(state: &'a Value, name: &str) -> Vec<&'a str> {
    let lines = state["lines"].as_array().unwrap();
    lines.iter().map(|l| l[name].as_str().unwrap()).collect()
}

#[gpui::test]
fn every_number_has_its_list(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let state = app.dxcc(json!({}));
    let mixed = row(&state, "Mixed");
    let numbers = |r: &Value| {
        let names = [
            "worked",
            "confirmed",
            "need_qsl",
            "not_submitted",
            "granted",
        ];
        names.map(|n| r[n].as_u64().unwrap())
    };
    assert_eq!(numbers(mixed), [3, 2, 1, 1, 1], "{mixed}");
    assert_eq!(numbers(row(&state, "CW")), [2, 2, 0, 2, 0]);
    assert_eq!(numbers(row(&state, "20 m")), [2, 1, 1, 1, 0]);
    // Each number is as long as its list, also where each band counts by itself.
    let ids = [
        "dxcc",
        "5bdxcc",
        "dxcc-challenge",
        "waz",
        "vucc",
        "cq-dx-marathon",
    ];
    let rows = |app: &mut Running, id: &str| {
        let state = app.call("awards", json!({"award": id}));
        state["totals"].as_array().unwrap().clone()
    };
    let rows: Vec<(&str, Value)> = ids
        .into_iter()
        .flat_map(|id| rows(&mut app, id).into_iter().map(move |r| (id, r)))
        .collect();
    for (id, r) in &rows {
        for (name, lines) in [
            ("worked", "Worked"),
            ("confirmed", "Confirmed"),
            ("need_qsl", "Need QSL"),
            ("missing", "Missing"),
            ("not_submitted", "Not submitted"),
            ("submitted", "Submitted"),
            ("granted", "Granted"),
        ] {
            let ask = json!({"award": id, "row": r["row"], "lines": lines, "limit": 1});
            let list = app.call("awards", ask);
            let number = r[name].as_u64().unwrap_or(0);
            assert_eq!(list["lines_in_all"], number, "{id} {} {lines}", r["row"]);
        }
    }
}

#[gpui::test]
fn lists_contacts_and_matrix(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let ask = json!({"part": "Contacts", "thing": "230", "sort": "Date"});
    let state = app.dxcc(ask);
    assert_eq!(
        all_of(&state, "date"),
        ["2024-05-01", "2025-05-01", "2026-05-01"]
    );
    let state = app.dxcc(json!({"part": "Contacts", "each": "Newest of each", "sort": "Callsign"}));
    assert_eq!(all_of(&state, "call"), ["DL1ABC", "F1ABC", "OE2ABC"]);
    let state =
        app.dxcc(json!({"part": "Contacts", "each": "Oldest of each", "sort": "-Callsign"}));
    assert_eq!(all_of(&state, "call"), ["OE1ABC", "F1ABC", "DL0XYZ"]);
    let state = app.dxcc(json!({"part": "Contacts", "find": "ft8 oe"}));
    assert_eq!(all_of(&state, "call"), ["OE1ABC"]);

    let state = app.dxcc(json!({"part": "Matrix", "lines": "Worked"}));
    assert_eq!(
        state["columns"],
        json!([
            "Mixed", "Phone", "CW", "Digital", "40 m", "20 m", "15 m", "2 m"
        ])
    );
    let lines = state["lines"].as_array().unwrap();
    let cells = |key: &str| lines.iter().find(|l| l["key"] == key).unwrap()["cells"].clone();
    assert_eq!(cells("230"), json!(["C", "C", "C", "W", "C", "C", "", ""]));
    assert_eq!(cells("206")[7], "W");
}

#[gpui::test]
fn counts_only_what_is_asked_for(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let mixed = |app: &mut Running, ask: Value| {
        let state = app.dxcc(ask);
        let mixed = row(&state, "Mixed");
        (mixed["worked"].as_u64(), mixed["confirmed"].as_u64())
    };
    let numbers = |worked, confirmed| (Some(worked), Some(confirmed));
    let ask = json!({"from": "2026", "to": "2026"});
    assert_eq!(mixed(&mut app, ask), numbers(3, 1));
    assert_eq!(mixed(&mut app, json!({"to": "2025-04"})), numbers(1, 1));
    assert_eq!(mixed(&mut app, json!({"proofs": "eQSL"})), numbers(3, 1));
    assert_eq!(
        mixed(&mut app, json!({"proofs": "LoTW, card"})),
        numbers(3, 2)
    );
    assert_eq!(mixed(&mut app, json!({"mode": "FT8"})), numbers(2, 0));
    for wrong in [
        json!({"from": "May"}),
        json!({"proofs": "phone call"}),
        json!({"row": "13 cm"}),
        json!({"part": "Some"}),
        json!({"sort": "Color"}),
        json!({"action": "dance"}),
        json!({"action": "granted"}),
        json!({"contacts": "nobody", "action": "granted"}),
    ] {
        let mut ask = json!({"award": "dxcc"});
        ask.as_object_mut()
            .unwrap()
            .extend(wrong.as_object().unwrap().clone());
        assert!(app.try_call("awards", ask).is_err(), "{wrong}");
    }
}

#[gpui::test]
fn marks_what_was_submitted_and_granted(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let stages = |app: &mut Running| {
        let state = app.dxcc(json!({}));
        let r = row(&state, "Mixed").clone();
        ["not_submitted", "submitted", "granted"].map(|n| r[n].as_u64().unwrap())
    };
    assert_eq!(stages(&mut app), [1, 0, 1]);
    let ask =
        json!({"action": "submitted", "contacts": "all", "part": "Contacts", "lines": "Confirmed"});
    app.dxcc(ask);
    assert_eq!(stages(&mut app), [0, 1, 1]);
    let id = |app: &mut Running| {
        let find = |s: &mut Station| {
            s.contacts
                .iter()
                .find(|c| c.band == "20 m" && c.call == "DL0XYZ")
                .map(|c| c.id.clone())
        };
        app.look(find).unwrap()
    };
    let id = id(&mut app);
    let field = |app: &mut Running, name: &str| {
        let entry = app.look(|s| s.entry(&id)).unwrap();
        entry.get(name).to_string()
    };
    assert_eq!(field(&mut app, "CREDIT_SUBMITTED"), "DXCC:card");
    // Back as it was, also what was granted before.
    app.call("awards", json!({"action": "undo"}));
    assert_eq!(stages(&mut app), [1, 0, 1]);
    assert_eq!(field(&mut app, "CREDIT_SUBMITTED"), "");
    assert!(app.try_call("awards", json!({"action": "undo"})).is_err());

    // The credit is that of the line of the totals.
    app.dxcc(json!({"action": "granted", "contacts": id, "row": "20 m"}));
    assert_eq!(field(&mut app, "CREDIT_GRANTED"), "DXCC_BAND:card");
    let credits = |app: &mut Running, more: Value| {
        let mut ask = json!({"action": "credits", "contacts": id});
        ask.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let state = app.call("awards", ask);
        let all = state["credits"].as_array().unwrap().clone();
        let noted = all.into_iter().filter(|c| c["mark"] != "None");
        noted
            .map(|c| {
                format!(
                    "{} {}",
                    c["credit"].as_str().unwrap(),
                    c["mark"].as_str().unwrap()
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(credits(&mut app, json!({})), ["DXCC_BAND Granted"]);
    let wrong =
        json!({"action": "credits", "contacts": id, "credit": "nonsense", "mark": "Granted"});
    assert!(app.try_call("awards", wrong).is_err());
    let all = credits(&mut app, json!({"credit": "IOTA", "mark": "Submitted"}));
    assert_eq!(all, ["DXCC_BAND Granted", "IOTA Submitted"]);
}

#[gpui::test]
fn saves_what_is_shown(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let read = |app: &mut Running, ask: Value| {
        let mut all = json!({"action": "save"});
        all.as_object_mut()
            .unwrap()
            .extend(ask.as_object().unwrap().clone());
        let state = app.dxcc(all);
        let path = PathBuf::from(state["path"].as_str().unwrap());
        std::fs::read(path).unwrap()
    };
    for part in PARTS {
        for format in ["CSV", "Text", "Excel", "PDF"] {
            let file = read(&mut app, json!({"part": part, "format": format}));
            assert!(file.len() > 200, "{part} {format}");
        }
    }
    let csv = read(&mut app, json!({"part": "Totals", "format": "CSV"}));
    let csv = String::from_utf8(csv).unwrap();
    assert!(
        csv.lines().nth(1).unwrap().starts_with("Mixed,3,2,1,"),
        "{csv}"
    );
    let one = json!({"part": "List", "lines": "Granted", "format": "ADIF"});
    let text = String::from_utf8(read(&mut app, one)).unwrap();
    assert!(text.contains("F1ABC") && !text.contains("DL0XYZ"), "{text}");
    let adx = read(&mut app, json!({"format": "ADIF as XML"}));
    assert!(
        String::from_utf8(adx)
            .unwrap()
            .contains("<CALL>OE1ABC</CALL>")
    );
    app.call("set", json!({"values": {"Callsign": "Q1ABC"}}));
    let log = read(&mut app, json!({"format": "Cabrillo", "band": "20 m"}));
    let log = String::from_utf8(log).unwrap();
    assert_eq!(log.matches("QSO:").count(), 3, "{log}");
}

const TWO: &str = "name = \"Two countries\"\nshort = \"Two\"\ncounts = \"entity\"\nneed = 2\n\n[[rows]]\nlabel = \"Low bands\"\nneed = 1\nbands = [\"40 m\"]\n";

#[gpui::test]
fn own_awards_can_be_made(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let ask = |app: &mut Running, ask: Value| app.try_call("awards", ask);
    let trial = json!({"action": "try", "definition": TWO});
    let trial = ask(&mut app, trial).unwrap();
    assert_eq!(trial["trial"][0], "3 worked, 3 confirmed", "{trial}");
    assert!(ask(&mut app, json!({"action": "try", "definition": "name = 1"})).is_err());
    ask(
        &mut app,
        json!({"action": "write", "award": "Two!", "definition": TWO}),
    )
    .unwrap();
    let ids = |app: &mut Running| {
        let state = app.call("awards", json!({}));
        let all = state["awards"].as_array().unwrap().clone();
        let id = |a: Value| a["id"].as_str().unwrap().to_string();
        all.into_iter().map(id).collect::<Vec<_>>()
    };
    let usual = ids(&mut app);
    assert_eq!(usual.last().unwrap(), "two");
    // The same name twice would leave one of them out of reach.
    assert!(
        ask(
            &mut app,
            json!({"action": "write", "award": "zwei", "definition": TWO})
        )
        .is_err()
    );

    ask(&mut app, json!({"action": "up", "award": "two"})).unwrap();
    let moved = ids(&mut app);
    assert_eq!(moved[moved.len() - 2], "two");
    ask(&mut app, json!({"action": "hide", "award": "two"})).unwrap();
    assert_eq!(app.look(|s| s.hidden_awards()), ["two"]);
    ask(&mut app, json!({"action": "usual order"})).unwrap();
    assert_eq!(ids(&mut app), usual);

    // A file for others comes back as another award.
    let given = ask(&mut app, json!({"action": "give", "award": "two"})).unwrap();
    let path = PathBuf::from(given["path"].as_str().unwrap());
    ask(&mut app, json!({"action": "delete", "award": "two"})).unwrap();
    assert!(!ids(&mut app).contains(&"two".to_string()));
    ask(&mut app, json!({"action": "import", "path": path})).unwrap();
    assert_eq!(ids(&mut app), usual);
    // What came with the app cannot be deleted.
    assert!(ask(&mut app, json!({"action": "delete", "award": "dxcc"})).is_err());
}

#[gpui::test]
fn the_form_changes_an_award(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    app.look(|s| {
        s.open_award_form(Some("was"));
        assert_eq!(s.text("Own award short"), "WAS");
        s.texts.insert("Own award short", "My states".into());
        s.texts.insert("Own award need", "3".into());
        s.texts.insert("Own award file", "my-states".into());
        s.try_award_form();
        let trial = s.awards.own.form.as_ref().unwrap().trial.clone();
        assert!(trial.unwrap().is_ok());
        s.save_award_form();
        assert!(s.awards.own.form.is_none());
        let award = s.award("my-states").unwrap();
        assert_eq!((award.short.as_str(), award.need), ("My states", Some(3)));
        assert_eq!(award.items, s.award("was").unwrap().items);

        // A line of its own.
        s.open_award_form(Some("my-states"));
        let before = s.award_form_rows().len();
        s.open_award_row(None);
        s.save_award_row();
        assert_eq!(s.award_form_rows().len(), before);
        s.texts.insert("Own row label", "With 5 W".into());
        s.texts.insert("Own row where", "TX_PWR at most 5".into());
        s.save_award_row();
        assert_eq!(s.award_form_rows()[before].0, "With 5 W");
        s.save_award_form();
        assert_eq!(s.award("my-states").unwrap().parts.len(), before + 1);

        // A copy with the same name takes the place of the built-in one until it is deleted.
        s.open_award_form(Some("wac"));
        s.texts.insert("Own award need", "2".into());
        s.save_award_form();
        assert_eq!(s.award("wac").unwrap().need, Some(2));
        s.press_delete_award("wac");
        assert_eq!(s.award("wac").unwrap().need, Some(2));
        s.press_delete_award("wac");
        assert_eq!(s.award("wac").unwrap().need, Some(6));

        // What is wrong stays open with the reason.
        s.open_award_form(None);
        s.texts.insert("Own award need", "many".into());
        s.try_award_form();
        let trial = s.awards.own.form.as_ref().unwrap().trial.clone();
        assert!(trial.unwrap().is_err());
        s.save_award_form();
        assert!(s.awards.own.form.is_some());
    });
}

#[gpui::test]
fn the_screen_opens_what_is_pressed(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    app.look(|s| {
        s.show(Screen::Awards);
        s.choose_award("dxcc");
        // The numbers by band and mode.
        s.show_award_part(PARTS[0]);
    });
    app.listen();
    let names: Vec<String> = app.heard().into_iter().map(|n| n.name).collect();
    assert!(names.contains(&"CW, Worked, 2".to_string()), "{names:#?}");
    app.look(|s| s.open_award_number("CW", "Worked"));
    app.wait(0.1);
    let state = app.look(|s| (s.option(PART), s.option(SHOWN), s.awards.look.row.clone()));
    assert_eq!(state, (LIST, "Worked", "CW".to_string()));
    app.look(|s| s.open_award_thing("230"));
    app.wait(0.1);
    assert_eq!(app.look(|s| s.option(PART)), CONTACTS);
    app.look(|s| {
        s.choose_all_award_contacts();
        s.mark_chosen(Mark::Submitted);
    });
    let state = app.dxcc(json!({}));
    assert_eq!(row(&state, "CW")["submitted"], 1);
    app.look(Station::undo_marks);
    let state = app.dxcc(json!({}));
    assert_eq!(row(&state, "CW")["submitted"], 0);
    app.look(Station::show_chosen_in_logbook);
    assert_eq!(app.look(|s| s.screen), Screen::Logbook);
}

#[gpui::test]
fn every_part_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.with_contacts();
        for &part in PARTS {
            app.press(60, |s| {
                s.dialog = None;
                s.show_award_part(part);
                s.texts.insert(crate::awards::AWARD, "dxcc".into());
                s.look_at_row("");
                s.choose_all_award_contacts();
            });
        }
        for view in [COUNTRIES, OWN] {
            app.press(60, |s| {
                s.show(Screen::Awards);
                s.dialog = None;
                s.close_lookup();
                s.set_option(VIEW, view);
                s.choose_own_award("dxcc");
            });
        }
        app.press(60, |s| {
            s.dialog = None;
            s.show_award_form();
        });
    }
}

/// Also for an award that counts everything once on each band.
#[gpui::test]
fn the_choices_say_how_many_lines_the_matrix_has(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    app.look(|s| {
        let mut worked = 0;
        for id in ["dxcc", "5bdxcc"] {
            let award = s.award(id).unwrap();
            let view = s.award_view();
            let counts = s.award_line_counts(&award, &view, MATRIX);
            for &(shown, count) in counts.iter() {
                let view = crate::award_lists::View {
                    shown,
                    ..view.clone()
                };
                let lines = s.award_matrix(&award, &view).lines.len();
                assert_eq!(count, lines, "{id}, {shown}");
                worked += usize::from(shown == "Worked") * count;
            }
        }
        assert!(worked > 3, "{worked}");
    });
}

#[gpui::test]
fn the_map_shows_where_everything_is(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    let state = app.dxcc(json!({"part": "Map", "lines": "Worked", "show": true}));
    assert!(state["lines"][0]["place"][0].is_number(), "{state:#}");
    app.look(|s| {
        assert_eq!(s.option(PART), MAP);
        s.set_option(SHOWN, "All");
        let award = s.award("dxcc").unwrap();
        let (places, nowhere) = s.award_places(&award);
        assert_eq!(nowhere, 0);
        assert!(places.len() > 330, "{}", places.len());
        let germany = places.iter().find(|p| p.key == "230").unwrap();
        assert_eq!(germany.contacts, 3);
        assert!((germany.at.0 - 51.0).abs() < 1.5 && (germany.at.1 - 10.0).abs() < 1.5);
        // What is worked lies over what is missing.
        assert!(places[0].stage.is_none() && places.last().unwrap().stage.is_some());

        assert_eq!(s.chosen_on_award_map(&award), None);
        s.awards.look.on_map = Some("230".into());
        assert!(s.award_map_words(&award).1.ends_with("3 contacts"));
        assert_eq!(s.chosen_on_award_map(&award).as_deref(), Some("230"));
        s.award_in_earth();
        let file = s.propagation.map_file.take().unwrap();
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.contains("Germany") && !text.contains("Andorra"));
        s.country_in_earth(203);
        let file = s.propagation.map_file.take().unwrap();
        assert!(std::fs::read_to_string(file).unwrap().contains("Andorra"));
    });
}

#[gpui::test]
fn the_example_is_only_for_an_empty_log_with_wac_visible(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.show_award_overview();
        assert!(s.show_first_award(&s.award_overview()));
        s.hide_award("wac", true);
        assert!(!s.show_first_award(&s.award_overview()));
        s.hide_award("wac", false);
        assert!(s.show_first_award(&s.award_overview()));
        assert_eq!(s.award_overview().started, 0);
    });
    app.with_contacts();
    app.look(|s| {
        s.set_option(crate::awards::BAND, "80 m");
        assert!(!s.show_first_award(&s.award_overview()));
    });
}

/// Germany is confirmed and France granted; Austria is only confirmed by eQSL, which DXCC does not take.
#[gpui::test]
fn the_overview_says_what_is_near_and_what_comes_next(cx: &mut TestAppContext) {
    use crate::award_overview::{Deed, LISTED, NOT_STARTED, STARTED};
    let mut app = Running::start(cx, Device::Computer);
    let empty = app.call("awards", json!({}));
    assert_eq!(empty["overview"]["earned"], json!([]));
    assert_eq!(empty["overview"]["close_to"], json!([]));
    assert_eq!(empty["overview"]["next_steps"][0]["step"], "Make contacts");
    assert_eq!(empty["overview"]["awards_started"], 0);

    app.with_contacts();
    let state = app.call("awards", json!({}));
    let overview = &state["overview"];
    let near = overview["close_to"].as_array().unwrap();
    assert!(near.len() <= crate::award_overview::MOST);
    let step = overview["next_steps"][0]["step"].as_str().unwrap();
    assert!(step.starts_with("Ask for "), "{step}");
    let all = overview["awards"].as_u64().unwrap();
    let started = overview["awards_started"].as_u64().unwrap();
    assert!(started > 0 && started < all);

    // The lists below the answers have every award once, whatever is chosen.
    let count = |s: &Station| s.listed_awards().iter().map(|g| g.1.len()).sum::<usize>();
    assert_eq!(app.look(|s| count(s)) as u64, all);
    app.look(|s| s.set_option(LISTED, STARTED));
    assert_eq!(app.look(|s| count(s)) as u64, started);
    app.look(|s| s.set_option(LISTED, NOT_STARTED));
    assert_eq!(app.look(|s| count(s)) as u64, all - started);

    // The step opens the award with only what waits for its confirmation.
    let deed = app.look(|s| s.award_overview().steps[0].deed.clone());
    let Deed::Confirm(id) = deed.clone() else {
        panic!("{deed:?}");
    };
    app.look(|s| s.do_award_step(&deed));
    assert_eq!(app.look(|s| s.option(VIEW)), crate::awards::ONE);
    assert_eq!(app.look(|s| s.option(SHOWN)), "Need QSL");
    assert_eq!(app.look(|s| s.text(crate::awards::AWARD).to_string()), id);
    let lines = app.look(|s| {
        let award = s.award(&id).unwrap();
        s.award_things(&award, &s.award_view()).len()
    });
    assert!(lines > 0);

    // A box of the way shows only its lines, and all of them again when it is pressed twice.
    app.look(|s| s.press_award_step("Confirmed"));
    assert_eq!(app.look(|s| s.option(SHOWN)), "Confirmed");
    assert_eq!(app.look(|s| s.option(PART)), LIST);
    app.look(|s| s.press_award_step("Confirmed"));
    assert_eq!(app.look(|s| s.option(SHOWN)), crate::awards::ALL);

    app.look(Station::show_award_overview);
    assert_eq!(app.look(|s| s.option(VIEW)), crate::awards::OVERVIEW);
}

/// A line of the list opens its contacts beside it, all chosen, and closes them again.
#[gpui::test]
fn a_line_shows_its_contacts_beside_the_list(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_contacts();
    app.look(|s| s.choose_award("dxcc"));
    app.look(|s| s.look_at_award_thing("230"));
    assert_eq!(app.look(|s| s.option(PART)), LIST);
    assert_eq!(
        app.look(|s| s.awards.look.thing.clone()),
        Some("230".into())
    );
    assert_eq!(app.look(|s| s.awards.look.chosen.len()), 3);
    app.look(|s| s.look_at_award_thing("230"));
    assert_eq!(app.look(|s| s.awards.look.thing.clone()), None);
    assert_eq!(app.look(|s| s.awards.look.chosen.len()), 0);
}

#[gpui::test]
fn the_overview_and_the_way_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.fill();
        app.with_contacts();
        for listed in crate::award_overview::LISTED_CHOICES {
            app.press(60, |s| {
                s.dialog = None;
                s.close_lookup();
                s.show_award_overview();
                s.set_option(crate::award_overview::LISTED, listed);
            });
        }
        app.press(60, |s| {
            s.dialog = None;
            s.close_lookup();
            s.choose_award("dxcc");
            s.press_award_step("Need QSL");
            if s.awards.look.thing.is_none() {
                s.look_at_award_thing("230");
            }
        });
    }
}
