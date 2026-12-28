// SPDX-License-Identifier: MPL-2.0

//! Handheld radios in the whole app, with a made-up radio on a port of this computer.

use gpui::TestAppContext;
use perfect_sdr_handheld::made_up::{Fault, MadeUp, image};
use perfect_sdr_handheld::{Channel, Tone};
use serde_json::{Value, json};

use super::{Device, Running};
use crate::handheld::{self, ADDRESS, RECEIVE, SEND, deed, turn_at};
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
fn puts_the_space_station_into_the_radio_and_takes_it_out_again(cx: &mut TestAppContext) {
    let (mut app, radio) = start(cx, Device::Computer);
    let before = radio.image();
    let state = app.call("handheld", json!({}));
    let backup = state["backups"][0].as_str().unwrap().to_string();
    assert!(backup.ends_with("Z Red one.img"), "{backup}");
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
