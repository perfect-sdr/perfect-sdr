// SPDX-License-Identifier: MPL-2.0

//! Handheld radios in the whole app, with a made-up radio on a port of this computer.

use gpui::TestAppContext;
use perfect_sdr_handheld::made_up::{Fault, MadeUp, image, image_of};
use perfect_sdr_handheld::{Channel, Family, Tone};
use serde_json::{Value, json};

use super::{Device, Running};
use crate::handheld::{self, ADDRESS, RECEIVE, SEND, Stage, deed, turn_at};
use crate::orbit::SATELLITES;
use crate::station::{Dialog, Screen, now};

fn done(app: &mut Running) -> Value {
    app.until("the handheld", |s| s["handheld"]["busy"].is_null())
}

fn start(cx: &mut TestAppContext, device: Device) -> (Running, MadeUp) {
    let radio = MadeUp::start(image());
    let mut app = Running::start(cx, device);
    let port = radio.address();
    app.call(
        "handheld",
        json!({"action": "read", "port": port, "label": "Red one"}),
    );
    let state = done(&mut app);
    assert_eq!(state["handheld"]["problem"], Value::Null, "{state:#}");
    assert_eq!(state["handheld"]["channels"], 6);
    (app, radio)
}

#[gpui::test]
fn the_first_radio_has_one_add_button_and_a_separate_cable_action(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "Handhelds"}));
        app.wait(0.2);
        app.listen();
        let nodes = app.heard();
        for action in ["Add a handheld", "Read the radio on the cable"] {
            let count = nodes
                .iter()
                .filter(|n| n.role == "Button" && n.name == action)
                .count();
            assert_eq!(count, 1, "{device:?}: {action}");
        }
        app.tab_to("Add a handheld");
        app.tap("enter");
        app.look(|s| {
            assert_eq!(s.handhelds().len(), 1);
            assert!(s.tablet.sheet == Some(crate::tablet::Sheet::HandheldModels));
            assert!(!s.handheld.is_busy());
            assert!(s.handheld_backups().is_empty());
        });
    }
}

#[gpui::test]
fn puts_the_space_station_into_the_radio_and_takes_it_out_again(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx, Device::Computer);
    let before = radio.image();
    let state = app.call("handheld", json!({}));
    let backup = state["backups"][0].as_str().unwrap().to_string();
    assert!(backup.ends_with("Z 001 Red one.img"), "{backup}");
    assert!(
        app.try_call("handheld", json!({"action": "write"}))
            .is_err()
    );

    let state = app.call(
        "handheld",
        json!({"action": "add_satellite", "satellite": "ISS"}),
    );
    assert_eq!(state["channels"], 14, "{state:#}");
    assert_eq!(
        state["not_written_yet"],
        json!([100, 101, 102, 103, 104, 105, 106, 107])
    );
    // Nothing is in the radio before somebody wants it there.
    assert_eq!(radio.image(), before);
    // Reading now would lose it.
    assert!(app.try_call("handheld", json!({"action": "read"})).is_err());
    app.call("handheld", json!({"action": "write"}));
    done(&mut app);
    let first = radio.image().channel(100).unwrap();
    assert_eq!(
        (first.name.as_str(), first.receive),
        ("ISS R1", 437_810_000)
    );
    assert_eq!(first.send, Some(145_987_500));
    assert_eq!(first.send_tone, Tone::Ctcss(670));

    // Finer steps take the place of the others.
    let finer = json!({"action": "add_satellite", "satellite": "ISS", "step": "2.5 kHz"});
    let state = app.call("handheld", finer);
    assert_eq!(state["channel_list"][6]["number"], 100);
    let names = state["channel_list"].as_array().unwrap().iter();
    assert_eq!(names.filter(|c| c["name"] == "ISS R1").count(), 1);
    app.call("handheld", json!({"action": "undo"}));

    // The backup from before brings everything back, after a question on the screen.
    let path = app.look(|s| s.find_backup(&backup).unwrap());
    app.look(|s| s.ask_restore_handheld(path));
    assert_eq!(app.look(|s| s.dialog), Some(Dialog::Question));
    let text = app.look(|s| s.question_text().0);
    assert!(text.contains("Red one"), "{text}");
    app.call("handheld", json!({"action": "restore", "backup": backup}));
    let state = done(&mut app);
    assert_eq!(state["handheld"]["problem"], Value::Null);
    assert_eq!(radio.image(), before);
    assert!(
        app.call("handheld", json!({}))["backups"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );
}

#[gpui::test]
fn changes_channels_and_settings(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx, Device::Computer);
    let change = json!({
        "action": "set_channel", "number": 20, "name": "Q1ABC", "receive_hz": 145_600_000, "send_hz": 145_000_000,
        "send_tone": "88,5", "power": "Low", "wide": false, "scan": false,
    });
    app.call("handheld", change);
    // What is not given stays.
    app.call(
        "handheld",
        json!({"action": "set_channel", "number": 0, "name": "HOME"}),
    );
    app.call("handheld", json!({"action": "delete_channel", "number": 5}));
    let setting = json!({"action": "set_setting", "setting": "Key beep", "value": "Off"});
    app.call("handheld", setting);
    for wrong in [
        json!({"action": "set_channel", "number": 21, "receive_hz": 14_200_000}),
        json!({"action": "set_channel", "number": 500, "receive_hz": 145_500_000}),
        json!({"action": "set_channel", "receive_hz": 145_500_000}),
        json!({"action": "set_channel", "number": 0, "send_tone": "loud"}),
        json!({"action": "set_setting", "setting": "Key beep", "value": "Loud"}),
        json!({"action": "add_satellite", "satellite": "RS-44"}),
        json!({"action": "restore", "backup": "none"}),
        json!({"action": "fly"}),
    ] {
        assert!(app.try_call("handheld", wrong.clone()).is_err(), "{wrong}");
    }
    app.call("handheld", json!({"action": "write"}));
    let state = done(&mut app);
    assert_eq!(state["handheld"]["problem"], Value::Null);
    let memory = radio.image();
    let new = memory.channel(20).unwrap();
    assert_eq!((new.receive, new.send), (145_600_000, Some(145_000_000)));
    assert_eq!(
        (new.send_tone, new.wide, new.scan),
        (Tone::Ctcss(885), false, false)
    );
    let home = Channel {
        name: "HOME".into(),
        ..image().channel(0).unwrap()
    };
    assert_eq!(memory.channel(0), Some(home));
    assert_eq!(memory.channel(5), None);
    let state = app.call("handheld", json!({}));
    assert_eq!(state["settings"]["Key beep"], "Off");

    // As a list, and back.
    let csv = app.call("handheld", json!({"action": "export"}))["csv"].clone();
    app.call(
        "handheld",
        json!({"action": "delete_channel", "number": 20}),
    );
    app.call("handheld", json!({"action": "import", "csv": csv}));
    assert_eq!(app.call("handheld", json!({}))["is_changed"], false);
    assert!(
        app.try_call("handheld", json!({"action": "import", "csv": "nonsense"}))
            .is_err()
    );
}

#[gpui::test]
fn the_form_and_the_buttons(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx, Device::Ipad);
    app.look(|s| {
        s.show(Screen::Handhelds);
        s.new_channel();
        assert_eq!(s.handheld.chosen, Some(6));
        s.save_typed_channel();
        assert!(
            s.handheld.wanted().unwrap().channel(6).is_none(),
            "it has no frequency"
        );
        s.texts.insert(RECEIVE, "433,5".into());
        s.texts.insert(SEND, String::new());
        s.save_typed_channel();
        let channel = s.handheld.wanted().unwrap().channel(6).unwrap();
        assert_eq!((channel.receive, channel.send), (433_500_000, None));
        s.choose_channel(1);
        s.delete_chosen_channel();
        assert_eq!(s.handheld.changes(), [1, 6]);
        deed("Write to the handheld")(s);
    });
    done(&mut app);
    assert!(radio.image().channel(1).is_none() && radio.image().channel(6).is_some());

    // The memory is there after the next start, without the radio.
    let mut app = app.start_again(cx);
    app.call("show", json!({"screen": "Handhelds"}));
    app.wait(1.5);
    assert_eq!(app.state()["handheld"]["channels"], 6);
}

#[gpui::test]
fn says_what_went_wrong(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx, Device::Computer);
    app.call(
        "handheld",
        json!({"action": "add_satellite", "satellite": "SO-50"}),
    );
    let nobody = json!({"action": "write", "port": "127.0.0.1:1"});
    app.call("handheld", nobody);
    let state = done(&mut app);
    assert!(state["handheld"]["problem"].is_string(), "{state:#}");
    assert_eq!(state["handheld"]["is_changed"], true);
    // The radio falls silent once in the middle, which is overcome.
    radio.break_down(Fault::Silent(3));
    let again = json!({"action": "write", "port": radio.address()});
    app.call("handheld", again);
    let state = done(&mut app);
    assert_eq!(state["handheld"]["problem"], Value::Null);
    assert_eq!(radio.image().channel(100).unwrap().name, "SO50ARM");

    // Another radio on the same cable does not get the changes of this one.
    let mut other = image();
    other.set_channel(0, None).unwrap();
    let other = MadeUp::start(other);
    let change = json!({"action": "delete_channel", "number": 2, "port": other.address()});
    app.call("handheld", change);
    app.call("handheld", json!({"action": "write"}));
    let state = done(&mut app);
    assert!(state["handheld"]["problem"].is_string(), "{state:#}");
    assert!(other.written().is_empty());
}

#[gpui::test]
fn knows_which_channel_fits_in_the_pass(cx: &mut TestAppContext) {
    let (mut app, _radio) = start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.5);
    app.look(|s| {
        let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
        s.pass_to_handheld(iss);
        assert_eq!(s.screen, Screen::Handhelds);
        assert_eq!(s.handheld.changes().len(), 8);
        let table = s.handheld.timetable.clone().unwrap();
        assert!(table.rise < table.set && table.set > now());
        // The repeater and the voice of the astronauts.
        assert_eq!(table.rows.len(), 2);
        let turns = &table.rows[0];
        assert!((3..=5).contains(&turns.len()), "{turns:?}");
        assert_eq!(turns[0].from, table.rise);
        assert!(
            turns
                .iter()
                .all(|t| t.there && (100..105).contains(&t.channel))
        );
        // Higher frequencies first.
        assert!(turns.windows(2).all(|t| t[0].receive > t[1].receive));
        let middle = (table.rise + table.set) / 2.0;
        assert!((101..104).contains(&turn_at(turns, middle).unwrap().channel));
        // This one only sends on the short way for others.
        let far = SATELLITES.iter().position(|s| s.name == "RS-44").unwrap();
        s.pass_to_handheld(far);
        assert_eq!(s.option(handheld::SATELLITE), "ISS");
    });
}

#[gpui::test]
fn needs_a_cable(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Iphone);
    app.look(|s| {
        s.samples = false;
        s.show(Screen::Handhelds);
        assert!(s.read_handheld().unwrap_err().contains("cable"));
        s.texts.insert(ADDRESS, "nowhere".into());
        assert!(s.read_handheld().is_ok());
    });
    let state = done(&mut app);
    let problem = state["handheld"]["problem"].as_str().unwrap();
    assert!(problem.contains("port is missing"), "{problem}");
}

#[gpui::test]
fn keeps_every_radio_apart(cx: &mut TestAppContext) {
    let (mut app, red) = start(cx, Device::Computer);
    app.call(
        "handheld",
        json!({"action": "add_satellite", "satellite": "ISS"}),
    );
    // A second one, while the first has channels that are not written yet.
    let mut memory = image();
    memory.set_channel(0, None).unwrap();
    let blue = MadeUp::start(memory);
    let second = json!({
        "action": "add_radio", "label": "Blue one", "place": "Car",
    });
    let state = app.call("handheld", second);
    let radio = &state["radios"][1];
    assert_eq!(
        (&radio["code"], &radio["place"]),
        (&json!("002"), &json!("Car"))
    );
    assert_eq!(radio["channels"], Value::Null);
    assert_eq!(state["radios"][0]["is_changed"], true);
    app.call(
        "handheld",
        json!({"action": "read", "port": blue.address()}),
    );
    let state = done(&mut app);
    assert_eq!(state["handheld"]["channels"], 5);
    app.look(|s| s.show(Screen::Handhelds));
    app.wait(1.5);
    let own = |s: &mut crate::station::Station| s.backups_of_handheld(true).len();
    assert_eq!(app.look(own), 1, "only its own");
    // They go along with its code.
    app.call("handheld", json!({"action": "change_radio", "code": "b"}));
    let state = app.call("handheld", json!({}));
    let named = |b: &Value| b.as_str().unwrap().ends_with("Z B Blue one.img");
    assert!(state["backups"].as_array().unwrap().iter().any(named));
    app.call("handheld", json!({"action": "change_radio", "code": "002"}));
    app.wait(1.5);
    assert_eq!(app.look(own), 1);

    // The channels that wait are still there, and go into their own radio.
    let state = app.call("handheld", json!({"action": "choose_radio", "radio": "#1"}));
    assert_eq!(state["channels"], 14);
    let write = json!({"action": "write", "port": red.address()});
    app.call("handheld", write);
    done(&mut app);
    assert!(red.image().channel(100).is_some() && blue.image().channel(100).is_none());
    let state = app.call("handheld", json!({"radio": "Blue one"}));
    assert_eq!(state["radios"][0]["satellites"], json!(["ISS"]));

    // The wrong one on the cable is noticed, and the second time it is meant so.
    let wrong = json!({"action": "read", "port": red.address()});
    app.call("handheld", wrong.clone());
    let state = done(&mut app);
    let problem = state["handheld"]["problem"].as_str().unwrap_or_default();
    assert!(problem.contains("#001"), "{state:#}");
    assert_eq!(state["handheld"]["channels"], 5);
    app.call("handheld", wrong);
    assert_eq!(done(&mut app)["handheld"]["channels"], 14);

    // Everything is there after the next start.
    let mut app = app.start_again(cx);
    let state = app.call("handheld", json!({}));
    let codes = [&state["radios"][0]["code"], &state["radios"][1]["code"]];
    assert_eq!(codes, ["001", "002"]);
    assert_eq!(state["radios"][1]["place"], "Car");
    // Its backups stay when one is taken out, and belong to nobody then.
    app.call(
        "handheld",
        json!({"action": "remove_radio", "radio": "001"}),
    );
    app.call("show", json!({"screen": "Handhelds"}));
    app.wait(1.5);
    let (left, others) = app.look(|s| (s.handhelds().len(), s.backups_of_handheld(false).len()));
    let state = app.call("handheld", json!({}));
    assert!(left == 1 && others >= 2, "{others} of {}", state["backups"]);
}

#[gpui::test]
fn writes_down_what_the_person_knows(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Iphone);
    app.look(|s| {
        s.show(Screen::Handhelds);
        s.add_handheld_here();
        s.add_handheld_here();
        s.texts.insert(handheld::CODE, "van 7".into());
        s.texts.insert(handheld::MODEL, "UV-5R Plus".into());
    });
    app.wait(0.5);
    app.look(|s| {
        let radio = s.chosen_handheld().unwrap();
        assert_eq!((radio.code(), radio.model()), ("VAN7", "UV-5R Plus"));
        assert_eq!(s.text(handheld::CODE), "VAN7");
        s.texts.insert(handheld::CODE, "1".into());
        assert!(s.save_handheld_details().is_err(), "that one is taken");
        assert_eq!(s.text(handheld::CODE), "VAN7");
        // Only the memory of radios that are known here can be read.
        s.options.insert(handheld::KIND, handheld::ANOTHER);
        s.save_handheld_details().unwrap();
        s.texts.insert(ADDRESS, "127.0.0.1:1".into());
        assert!(s.read_handheld().unwrap_err().contains("kind"));
        // Taking one out is asked first.
        let id = s.chosen_handheld().unwrap().id.clone();
        s.ask(crate::records::Ask::RemoveHandheld(id));
        assert!(s.question_text().0.contains("VAN7"));
        assert_eq!(s.handhelds().len(), 2);
    });
    let wrong = json!({"radio": "nobody"});
    assert!(app.try_call("handheld", wrong).is_err());
    let wrong = json!({"action": "change_radio", "kind": "Lots"});
    assert!(app.try_call("handheld", wrong).is_err());
}

#[gpui::test]
fn takes_over_the_radio_of_the_first_version(cx: &mut TestAppContext) {
    let app = Running::start(cx, Device::Computer);
    std::fs::write(handheld::kept().unwrap(), image().to_file()).unwrap();
    let mut app = app.start_again(cx);
    let state = app.call("handheld", json!({}));
    assert_eq!(state["radios"][0]["code"], "001");
    assert_eq!(state["radios"][0]["channels"], 6);
    assert!(!handheld::kept().unwrap().exists());
}

/// The guide with the ISS, in a place where it comes by.
fn at_home(cx: &mut TestAppContext, device: Device) -> (Running, MadeUp) {
    let (mut app, radio) = start(cx, device);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.5);
    app.call("show", json!({"screen": "Handhelds"}));
    app.wait(1.5);
    (app, radio)
}

#[gpui::test]
fn guides_through_a_pass(cx: &mut TestAppContext) {
    let (mut app, _radio) = at_home(cx, Device::Ipad);
    let state = app.call("handheld", json!({"action": "add_satellite"}));
    let passes = state["passes"].as_array().unwrap().len();
    assert!(passes > 3, "{state:#}");
    let second = json!({"action": "choose_pass", "pass": 2});
    let state = app.call("handheld", second);
    assert_eq!(state["guide"], Value::Null);
    let wrong = json!({"action": "choose_pass", "pass": 99});
    assert!(app.try_call("handheld", wrong).is_err());

    let state = app.call("handheld", json!({"action": "guide"}));
    assert_eq!(state["guide"]["stage"], "before the pass", "{state:#}");
    // Which one of the row is the first depends on how high the pass is.
    let first = state["guide"]["channel"].as_u64().unwrap();
    assert!((100..=104).contains(&first), "{state:#}");
    let first = format!("Channel {first}");
    app.wait(1.5);
    let said = |s: &crate::station::Station| s.sat.alarms.voice.said.back().cloned();
    app.look(|s| {
        assert_eq!(said(s), Some(first.clone()));
        assert_eq!(s.guide_stage(now()), Stage::Before);
        // The same pass, but it is almost half over.
        let mut pass = s.handheld_pass(now()).unwrap();
        let half = (pass.set - pass.rise) / 2.0;
        (pass.rise, pass.set) = (now() - half, now() + half);
        s.pretend_handheld_pass(pass);
        s.set_option(handheld::VOICE, "Silent");
    });
    app.wait(1.5);
    app.look(|s| {
        assert!(matches!(s.guide_stage(now()), Stage::Turn(_)));
        assert_eq!(said(s), Some(first.clone()), "it is silent");
        s.set_option(handheld::VOICE, "Aloud");
        // The voice of the astronauts has channels of its own.
        s.choose_handheld_row(1);
    });
    app.wait(1.5);
    app.look(|s| {
        let turn = turn_at(s.handheld_turns(), now()).unwrap().channel;
        assert!(turn > 104);
        assert_eq!(said(s), Some(format!("Channel {turn}")));
        let mut pass = s.handheld_pass(now()).unwrap();
        (pass.rise, pass.set) = (now() - 600.0, now() - 1.0);
        s.pretend_handheld_pass(pass);
    });
    app.wait(1.5);
    let state = app.state();
    assert_eq!(state["handheld"]["guide"]["stage"], "over");
    app.look(|s| assert_eq!(said(s).as_deref(), Some("The pass is over")));
    let state = app.call("handheld", json!({"action": "stop_guide"}));
    assert_eq!(state["guide"], Value::Null);
}

#[gpui::test]
fn the_pass_on_paper_and_without_a_cable(cx: &mut TestAppContext) {
    let (mut app, _radio) = at_home(cx, Device::Iphone);
    app.look(|s| {
        // Frequencies are of use with every radio.
        s.take_handheld_kind("AnyTone AT-D878UV");
        let radio = s.chosen_handheld().unwrap();
        assert!(!radio.is_known() && radio.kind() == "AnyTone AT-D878UV");
        s.plan_handheld(now());
        let sheet = s.handheld_sheet().unwrap();
        assert!(sheet.rows.len() >= 6, "both signals");
        assert!(sheet.rows.iter().all(|r| r.len() == sheet.columns.len()));
        assert!(
            sheet
                .rows
                .iter()
                .all(|r| r[4].starts_with("437.") || r[4].starts_with("145."))
        );
        s.print_handheld_plan();
        assert!(s.table_name().unwrap().contains("ISS"));
        s.show_guide().unwrap();
        assert!(s.phone.is_at(crate::phone::Page::HandheldGuide));
        s.leave_guide();
        assert!(!s.is_guiding() && !s.phone.is_at(crate::phone::Page::HandheldGuide));
        s.choose_handheld_kind();
        assert!(s.phone.is_at(crate::phone::Page::HandheldModels));
        deed("Delete the handheld")(s);
        assert!(s.question_text().0.contains("Red one"));
    });
}

#[gpui::test]
fn programs_radios_of_other_families(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let kinds = [
        ("Quansheng UV-K5 (8)", Family::UvK5, 200),
        ("Quansheng UV-K1 F4HWN", Family::UvK1F4hwn, 1024),
        ("Baofeng BF-888S", Family::Bf888s, 16),
        ("Baofeng BF-T1", Family::BfT1, 20),
        ("Baofeng UV-B6", Family::UvB5, 99),
        ("Baofeng UV-82HP", Family::Uv82hp, 127),
        ("Baofeng UV-17 Pro", Family::Uv17Pro, 1000),
        ("Baofeng UV-5R Mini", Family::Uv5rMini, 999),
        ("TIDRADIO TD-H3", Family::TdH3, 199),
        ("Retevis RT22", Family::Rt22, 16),
        ("Baofeng BF-T8", Family::BfT8, 99),
        ("Retevis H777 V4", Family::H777v4, 16),
        ("Baofeng UV-5RM Pro", Family::Uv5rmPro, 640),
        ("Yaesu FT-65E", Family::Ft65e, 200),
        ("Icom IC-T70A", Family::IcT70, 299),
        ("QYT KT8900D", Family::Kt8900d, 199),
        ("Retevis RT95 VOX", Family::Rt95Vox, 200),
        ("Yaesu FT-60R", Family::Ft60, 1000),
        ("Radtel RT-470", Family::Rt470, 256),
        ("TYT TH-UV88", Family::ThUv88, 200),
        ("Wouxun KG-UV9D Plus", Family::KgUv9d, 999),
        ("Wouxun KG-1000G", Family::KgUv980p, 999),
    ];
    let mut backups = Vec::new();
    for (kind, family, last) in kinds {
        let image = image_of(family);
        let count = image.channels().count();
        let radio = MadeUp::start(image);
        app.call("handheld", json!({"action": "add_radio", "kind": kind}));
        let read = json!({"action": "read", "port": radio.address()});
        app.call("handheld", read);
        let state = done(&mut app);
        assert_eq!(state["handheld"]["problem"], Value::Null, "{state:#}");
        assert_eq!(state["handheld"]["channels"], count, "{kind}");
        let state = app.call("handheld", json!({}));
        assert_eq!(state["numbers"], json!([family.numbers().start, last]));
        backups.push(state["backups"][0].as_str().unwrap().to_string());

        let change = json!({
            "action": "set_channel", "number": last, "name": "Home", "receive_hz": 433_600_000, "send_tone": "88.5",
        });
        app.call("handheld", change);
        // Not all of them have it.
        if family.settings().iter().any(|s| s.name == "Radio squelch") {
            let setting =
                json!({"action": "set_setting", "setting": "Radio squelch", "value": "5"});
            app.call("handheld", setting);
        }
        // Every part of its page is drawn.
        app.look(|s| {
            s.show(Screen::Handhelds);
            s.choose_channel(last);
        });
        for (part, _) in handheld::Part::ALL {
            app.look(|s| s.handheld.part = part);
            app.wait(0.3);
        }
        let before = radio.image();
        app.call("handheld", json!({"action": "write"}));
        let state = done(&mut app);
        assert_eq!(state["handheld"]["problem"], Value::Null, "{state:#}");
        let written = radio.image();
        assert_eq!(written.changes(&before), [last]);
        assert_eq!(written.channel(last).unwrap().receive, 433_600_000);
    }
    // The backup of another family stays out of the radio.
    let wrong = json!({"action": "restore", "backup": backups[0]});
    app.call("handheld", wrong);
    let state = done(&mut app);
    let problem = state["handheld"]["problem"].as_str().unwrap();
    assert!(problem.contains("memory of a UV-K5"), "{problem}");
}
