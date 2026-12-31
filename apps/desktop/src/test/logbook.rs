// SPDX-License-Identifier: MPL-2.0

//! What the logbook does besides writing contacts down: finding and changing many, contests, files for others, backups,
//! labels, and contacts that other programs send.

use std::net::UdpSocket;

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{ADIF, Device, Running};
use crate::log_import::TWICE;
use crate::log_tools::*;
use crate::records::Ask;
use crate::station::*;

fn started(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = Running::start(cx, device);
    app.call(
        "set",
        json!({"values": {"Callsign": "n0call", "Grid locator": "IO91"}}),
    );
    app
}

fn log(app: &mut Running, call: &str, hz: f64, mode: &str) -> String {
    let new = json!({"call": call, "frequency_hz": hz, "mode": mode});
    let new = app.call("log_contact", new);
    new["id"].as_str().unwrap().to_string()
}

fn logbook(app: &mut Running, arguments: Value) -> Value {
    app.call("logbook", arguments)
}

fn fields(app: &mut Running, search: &str) -> Vec<Value> {
    let found = app.call("contacts", json!({"search": search, "fields": true}));
    let found = found["contacts"].as_array().unwrap().iter();
    found.map(|c| c["fields"].clone()).collect()
}

fn text_of(file: &Value) -> String {
    std::fs::read_to_string(file.as_str().unwrap()).unwrap()
}

fn set(app: &mut Running, name: &str, value: Value) {
    app.call("set", json!({"values": {name: value}}));
}

#[gpui::test]
fn finds_by_what_the_fields_say(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    logbook(&mut app, json!({"action": "import", "adif": ADIF}));
    log(&mut app, "Q1ABC", 14.03e6, "CW");
    for (search, count) in [
        ("", 3),
        ("mode:cw", 1),
        ("-mode:cw", 2),
        ("band:20m", 2),
        ("band:20m,2m date<=2026-12-21", 2),
        ("q1abc band:2m", 0),
        ("dl0", 1),
        ("each:band", 2),
        ("each:band band:20m", 1),
    ] {
        assert_eq!(fields(&mut app, search).len(), count, "{search}");
        set(&mut app, "Search", json!(search));
        assert_eq!(app.look(|s| s.contacts_shown().len()), count, "{search}");
    }
    set(&mut app, "Search", json!("is:strange"));
    assert!(
        app.look(|s| s.search_problem())
            .unwrap()
            .contains("strange")
    );
}

#[gpui::test]
fn changes_many_and_takes_it_back(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    for call in ["Q1ABC", "Q2XYZ"] {
        log(&mut app, call, 14.03e6, "CW");
    }
    log(&mut app, "Q3AAA", 145.5e6, "FM");
    // Without saying which ones, nothing is done.
    let change = json!({"action": "change", "field": "My antenna", "value": "Dipole"});
    assert!(app.try_call("logbook", change).is_err());
    let wrong = json!({"action": "change", "field": "CQ zone", "value": "far away", "search": "*"});
    assert!(app.try_call("logbook", wrong).is_err());
    let change =
        json!({"action": "change", "field": "My antenna", "value": "Dipole", "search": "band:20m"});
    logbook(&mut app, change);
    assert_eq!(fields(&mut app, "antenna:dipole").len(), 2);
    // A field nobody else has.
    let own =
        json!({"action": "change", "field": "Weather", "value": "Rain", "search": "call:q1abc"});
    logbook(&mut app, own);
    let names = fields(&mut app, "q1abc")[0].to_string();
    assert!(names.contains("Rain"), "{names}");
    logbook(&mut app, json!({"action": "undo"}));
    assert!(!fields(&mut app, "q1abc")[0].to_string().contains("Rain"));
    assert!(app.try_call("logbook", json!({"action": "undo"})).is_err());

    logbook(&mut app, json!({"action": "delete", "search": "mode:cw"}));
    assert_eq!(fields(&mut app, "").len(), 1);
    logbook(&mut app, json!({"action": "undo"}));
    assert_eq!(fields(&mut app, "").len(), 3);

    // The same by hand, which asks first.
    set(&mut app, "Search", json!("mode:cw"));
    app.look(|s| {
        s.texts.insert(CHANGED, "Notes".into());
        s.texts.insert(CHANGED_TO, "Nice".into());
        s.ask_change_many();
        assert!(matches!(&s.question, Some(Ask::ChangeMany(ids, name, _)) if ids.len() == 2 && name == "NOTES"));
    });
    let station = app.station.clone();
    station.update(&mut app.cx, |s, cx| s.answer_yes(cx));
    assert_eq!(fields(&mut app, "notes:nice").len(), 2);

    // One field of one contact.
    app.look(|s| {
        s.contact = s.contacts.iter().position(|c| c.call == "Q3AAA").unwrap();
        s.texts.insert(NEW_FIELD, "Shoe size".into());
        s.add_own_field();
        s.texts.insert(VALUE, "43".into());
        s.save_log_field();
        assert_eq!(s.log.field, None);
    });
    assert!(fields(&mut app, "q3aaa")[0].to_string().contains("43"));
}

#[gpui::test]
fn keeps_both_frequencies_of_a_satellite(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    // Heard is what the receiver is on.
    let heard = app.look(|s| s.receiver().unwrap().frequency) / 1e6;
    app.look(|s| {
        s.start_contact();
        for (name, text) in [
            ("Call", "Q1ABC"),
            ("Satellite", "RS-44"),
            (SENT_MHZ, "145.965"),
        ] {
            s.texts.insert(name, text.into());
        }
        s.log_contact();
    });
    let entry = fields(&mut app, "is:satellite")[0].clone();
    assert_eq!(entry["CALL"], "Q1ABC", "{entry}");
    let number = |name: &str| entry[name].as_str().unwrap().parse::<f64>().unwrap();
    assert_eq!((number("FREQ"), number("FREQ_RX")), (145.965, heard));
    // Changing something else leaves them alone.
    app.look(|s| {
        s.contact = 0;
        s.change_contact();
        assert_eq!(s.text(SENT_MHZ), "145.9650");
        s.texts.insert("Comment", "Loud".into());
        s.log_contact();
    });
    let entry = fields(&mut app, "is:satellite")[0].clone();
    assert_eq!(entry["COMMENT"], "Loud");
    assert_eq!(entry["FREQ"].as_str().unwrap().parse::<f64>(), Ok(145.965));
}

#[gpui::test]
fn logs_a_contest(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let line = json!({"action": "log", "line": "Q1ABC 599 14"});
    assert!(app.try_call("contest", line.clone()).is_err());
    let start =
        json!({"action": "start", "contest": "CQ-WW-CW", "exchange": "#", "again": "On each band"});
    app.call("contest", start);
    set(&mut app, "Quick MHz", json!("14.025"));
    app.look(|s| s.set_option("Quick mode", "CW"));
    let first = app.call("contest", line.clone());
    assert_eq!(first["send_next"], "002", "{first}");
    let again = app.call("contest", line);
    let done = again["done"].as_str().unwrap();
    assert!(done.contains("Worked already"), "{done}");
    let other = app.call("contest", json!({"action": "log", "line": "q2xyz 15"}));
    let correct = json!({"action": "correct", "id": other["id"], "line": "Q2XYZ 599 16"});
    app.call("contest", correct);
    let state = app.call("contest", json!({}));
    assert_eq!(
        (&state["contacts"], &state["worked_twice"], &state["runs"]),
        (&json!(2), &json!(1), &json!(true)),
        "{state}"
    );
    let entry = fields(&mut app, "q2xyz")[0].clone();
    assert_eq!(
        (&entry["STX"], &entry["SRX_STRING"], &entry["RST_RCVD"]),
        (&json!("3"), &json!("16"), &json!("599")),
        "{entry}"
    );

    let export = json!({"action": "export", "format": "Cabrillo"});
    let files = logbook(&mut app, export)["files"].clone();
    let text = text_of(&files[0]);
    assert!(text.starts_with("START-OF-LOG: 3.0"), "{text}");
    for part in ["CONTEST: CQ-WW-CW", "CALLSIGN: N0CALL", "END-OF-LOG:"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let lines = text.lines().filter(|l| l.starts_with("QSO:"));
    assert_eq!(lines.clone().count(), 3, "{text}");
    assert!(
        lines
            .clone()
            .any(|l| l.contains("Q2XYZ") && l.contains("003"))
    );

    // The line above the logbook does the same while it runs.
    app.look(|s| {
        assert!(s.is_contest_line("Q3AAA 599 20"));
        s.texts.insert(HEARD, "Q3AAA 599 20".into());
        s.add_contest_line();
        assert_eq!(s.text(HEARD), "");
    });
    assert_eq!(fields(&mut app, "contest:cq-ww-cw").len(), 4);
    app.call("contest", json!({"action": "stop"}));
    assert!(!app.look(|s| s.is_contest_line("Q3AAA 599 20")));
}

#[gpui::test]
fn writes_files_for_others(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let adif = "<EOH><CALL:5>Q1ABC<QSO_DATE:8>20261220<TIME_ON:4>1200<BAND:3>20m<MODE:3>SSB\
        <MY_POTA_REF:7>DE-0001<MY_WWFF_REF:9>DLFF-0001<MY_SOTA_REF:9>DM/BW-001<EOR>";
    logbook(&mut app, json!({"action": "import", "adif": adif}));
    log(&mut app, "Q2XYZ", 14.2e6, "USB");
    for (format, part) in [
        ("POTA", "DE-0001"),
        ("WWFF", "DLFF-0001"),
        ("SOTA", "DM/BW-001"),
    ] {
        let done = logbook(&mut app, json!({"action": "export", "format": format}));
        let text = text_of(&done["files"][0]);
        assert!(text.contains(part) && text.contains("Q1ABC"), "{text}");
        assert!(!text.contains("Q2XYZ"), "{text}");
    }
    let xml = logbook(
        &mut app,
        json!({"action": "export", "format": "ADIF as XML"}),
    );
    let text = text_of(&xml["files"][0]);
    assert!(text.contains("<ADX>") && text.contains("Q2XYZ"), "{text}");
    // The app reads it again and finds nothing new.
    let file = json!({"action": "import", "file": xml["files"][0]});
    assert_eq!(logbook(&mut app, file)["in_logbook"], 2);
    let some = json!({"action": "export", "search": "q2xyz"});
    let text = text_of(&logbook(&mut app, some)["files"][0]);
    assert!(text.contains("Q2XYZ") && !text.contains("Q1ABC"));
    let none = json!({"action": "export", "format": "Paper"});
    assert!(app.try_call("logbook", none).is_err());
}

#[gpui::test]
fn brings_a_backup_back(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let id = log(&mut app, "Q1ABC", 14.03e6, "CW");
    let gone = log(&mut app, "Q2XYZ", 14.03e6, "CW");
    let file = logbook(&mut app, json!({"action": "backup"}))["file"].clone();
    app.call("contact", json!({"id": id, "comment": "New"}));
    app.call("contact", json!({"id": gone, "action": "delete"}));
    log(&mut app, "Q3AAA", 145.5e6, "FM");

    logbook(&mut app, json!({"action": "restore", "file": file}));
    assert_eq!(fields(&mut app, "").len(), 3);
    assert_eq!(fields(&mut app, "q1abc")[0]["COMMENT"], "New");
    logbook(
        &mut app,
        json!({"action": "restore", "file": file, "exactly": true}),
    );
    assert_eq!(fields(&mut app, "").len(), 2);
    assert_eq!(fields(&mut app, "q1abc")[0]["COMMENT"], Value::Null);
    // What was there before that is in a file as well.
    let folder = std::path::Path::new(file.as_str().unwrap()).parent();
    let names = std::fs::read_dir(folder.unwrap()).unwrap().flatten();
    let names: Vec<_> = names
        .map(|f| f.file_name().into_string().unwrap())
        .collect();
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("Logbook before restoring")),
        "{names:?}"
    );

    set(&mut app, BY_ITSELF, json!("Daily"));
    app.wait(120.0);
    let names = std::fs::read_dir(folder.unwrap()).unwrap().flatten();
    let made = names.filter(|f| f.file_name().to_str().unwrap().starts_with("Automatic"));
    assert_eq!(made.count(), 1);
}

#[gpui::test]
fn prints_labels_and_counts(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    for call in ["Q1ABC", "Q2XYZ"] {
        log(&mut app, call, 14.03e6, "CW");
    }
    let wrong = json!({"action": "print_labels", "labels_used": 500});
    assert!(app.try_call("logbook", wrong).is_err());
    let done = logbook(
        &mut app,
        json!({"action": "print_labels", "labels_used": 3}),
    );
    let words = done["done"].as_str().unwrap();
    assert!(words.starts_with("2 labels in "), "{words}");
    let path = words.split_once(" in ").unwrap().1;
    assert!(std::fs::read(path).unwrap().starts_with(b"%PDF"));

    let stats = logbook(&mut app, json!({"action": "statistics"}));
    assert_eq!(
        (&stats["contacts"], &stats["morse"]),
        (&json!(2), &json!(2))
    );
    assert_eq!(stats["bands"]["20 m"], 2, "{stats}");
    let known = logbook(&mut app, json!({"action": "fields", "search": "antenna"}));
    assert!(known.to_string().contains("MY_ANTENNA"));
}

/// N1MM sends text and WSJT-X the same contact as ADIF in a packet of its own. Both are made up here.
#[gpui::test]
fn takes_contacts_from_other_programs(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let free = || UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = free().local_addr().unwrap().port();
    set(&mut app, LISTEN_ON, json!(port.to_string()));
    set(&mut app, LISTENS, json!(true));
    app.wait(1.0);
    let state = logbook(&mut app, json!({"action": "programs"}));
    // Whether TCP works on it too is left to chance.
    let listens = format!("Listens on port {port}");
    assert!(state["state"].as_str().unwrap().starts_with(&listens));

    let program = free();
    let send = |packet: &[u8]| _ = program.send_to(packet, ("127.0.0.1", port)).unwrap();
    let wsjtx = |adif: &str| {
        let mut packet = vec![0xad, 0xbc, 0xcb, 0xda];
        for number in [2_u32, 12] {
            packet.extend(number.to_be_bytes());
        }
        for text in ["WSJT-X", adif] {
            packet.extend((text.len() as u32).to_be_bytes());
            packet.extend(text.as_bytes());
        }
        packet
    };
    let adif = "<EOH><CALL:5>Q1ABC<QSO_DATE:8>20261220<TIME_ON:6>120000<BAND:3>20m<MODE:3>FT8<EOR>";
    send(b"nonsense");
    send(&wsjtx(adif));
    let there = |count: usize| {
        move |app: &mut Running| {
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while fields(app, "").len() != count {
                assert!(std::time::Instant::now() < limit, "not {count} contacts");
                std::thread::sleep(std::time::Duration::from_millis(20));
                app.wait(0.2);
            }
        }
    };
    there(1)(&mut app);
    let entry = fields(&mut app, "q1abc")[0].clone();
    assert_eq!(entry["STATION_CALLSIGN"], "N0CALL", "{entry}");

    let n1mm = |kind: &str, call: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><{kind}><app>N1MM</app><contestname>CQWWCW</contestname>\
             <timestamp>2026-12-20 13:00:00</timestamp><mycall>N0CALL</mycall><band>14</band>\
             <rxfreq>1402500</rxfreq><txfreq>1402500</txfreq><mode>CW</mode><call>{call}</call>\
             <snt>599</snt><sntnr>1</sntnr><rcv>599</rcv><rcvnr>7</rcvnr>\
             <ID>0123456789abcdef0123456789abcdef</ID></{kind}>"
        )
    };
    // The same one twice, then another one, and that is changed and deleted.
    send(&wsjtx(adif));
    send(n1mm("contactinfo", "Q2XYZ").as_bytes());
    there(2)(&mut app);
    send(n1mm("contactreplace", "Q2XYY").as_bytes());
    send(n1mm("contactinfo", "Q2XYY").as_bytes());
    app.wait(0.5);
    send(n1mm("contactdelete", "Q2XYY").as_bytes());
    there(1)(&mut app);
    let state = logbook(&mut app, json!({"action": "programs"}));
    assert_eq!(state["programs"].as_array().unwrap().len(), 2, "{state}");

    set(&mut app, LISTEN_ON, json!("many"));
    app.wait(1.0);
    let state = logbook(&mut app, json!({"action": "programs"}));
    assert!(
        state["state"].as_str().unwrap().contains("no port"),
        "{state}"
    );
    set(&mut app, LISTENS, json!(false));
    // Then the port is free for others, on a busy computer a little later.
    let mut free = UdpSocket::bind(("127.0.0.1", port));
    for _ in 0..100 {
        if free.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        app.wait(0.1);
        free = UdpSocket::bind(("127.0.0.1", port));
    }
    free.unwrap();
}

#[gpui::test]
fn draws_every_part_of_the_tools(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = started(cx, device);
        app.fill();
        let start = json!({"action": "start", "contest": "DARC-WAG"});
        app.call("contest", start);
        set(&mut app, "Show info buttons", json!(true));
        for tab in 0..TABS.len() {
            app.look(|s| s.open_log_tools(tab));
            app.wait(0.1);
            let open = app.look(|s| (s.dialog == Some(Dialog::Log), s.log.tab));
            assert_eq!(open, (true, tab), "{device:?}");
        }
        app.call("show", json!({"window": "logbook tools"}));
    }
}

#[gpui::test]
fn a_child_presses_all_the_tools(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = started(cx, device);
        app.fill();
        for tab in 0..TABS.len() {
            app.press(61, |s| s.open_log_tools(tab));
        }
    }
}

/// Export, import and backup are one part of the tools, and each is reached as before.
#[gpui::test]
fn the_files_show_export_import_or_backup(cx: &mut TestAppContext) {
    use crate::log_tools::{FILES, IMPORT};
    for device in [Device::Computer, Device::Iphone] {
        let mut app = started(cx, device);
        app.fill();
        let open = |app: &mut Running| app.look(|s| (s.log.tab, s.log.backup));
        // A part that is asked for by its name comes alone: as a page of the logbook, and on the phone as the window
        // without the other parts. The window by its own name has all parts.
        let phone = device == Device::Iphone;
        app.look(|s| s.open_log_tab("Files"));
        assert_eq!(open(&mut app), (FILES, false), "{device:?}");
        assert_eq!(app.look(|s| s.log.alone), phone);
        app.look(|s| s.open_log_tab("Import"));
        assert_eq!(open(&mut app), (IMPORT, false), "{device:?}");
        let window = phone.then_some(Dialog::Log);
        assert_eq!(app.look(|s| s.dialog), window, "{device:?}");
        if !phone {
            let part = app.look(|s| s.logbook_part());
            assert_eq!(part, crate::log_parts::Part::Files);
        }
        app.call("show", json!({"window": "logbook tools"}));
        assert!(!app.look(|s| s.log.alone));
        app.look(|s| s.open_log_tab("Files"));
        app.press(61, |s| s.open_log_tab("Files"));
        app.press(61, |s| {
            s.log.backup = true;
            s.open_log_tools(FILES);
        });
    }
}

/// Everything under More opens the same way: as a page in place of the contacts, with the way back above it.
#[gpui::test]
fn everything_under_more_is_a_page(cx: &mut TestAppContext) {
    use crate::log_parts::Part;
    for device in [Device::Computer, Device::Ipad, Device::IpadUpright] {
        let mut app = started(cx, device);
        app.fill();
        for part in Part::MORE {
            app.look(|s| s.choose_log_part(part));
            let open = app.look(|s| (s.logbook_part(), s.dialog));
            assert_eq!(open, (part, None), "{device:?}");
            app.press(83, move |s| {
                s.dialog = None;
                s.choose_log_part(part);
            });
            app.look(|s| s.choose_log_part(Part::Contacts));
            assert_eq!(app.look(|s| s.logbook_part()), Part::Contacts);
        }
        // The choices of the files stay on the page.
        app.look(|s| s.choose_log_part(Part::Files));
        app.look(|s| s.log.tab = crate::log_tools::IMPORT);
        app.wait(0.1);
        assert_eq!(
            app.look(|s| (s.logbook_part(), s.dialog)),
            (Part::Files, None)
        );
    }
    // The phone keeps its windows.
    let mut app = started(cx, Device::Iphone);
    app.look(|s| s.choose_log_part(Part::Files));
    assert_eq!(app.look(|s| s.dialog), Some(Dialog::Log));
}

/// What the menus of the logbook open by its name is a page too, never a window in the middle of the contacts.
#[gpui::test]
fn every_tool_is_a_page(cx: &mut TestAppContext) {
    use crate::log_parts::Part;
    use crate::log_tools::{FILES, IMPORT};
    for device in [Device::Computer, Device::Ipad, Device::IpadUpright] {
        let mut app = started(cx, device);
        app.fill();
        for (tab, name) in TABS.into_iter().enumerate() {
            app.look(|s| s.open_log_tab(name));
            app.wait(0.1);
            let (part, tool, dialog) = app.look(|s| (s.logbook_part(), s.log_tool(), s.dialog));
            assert_eq!(dialog, None, "{device:?} {name}");
            match tab {
                0 => assert_eq!((part, tool), (Part::Statistics, None), "{device:?}"),
                FILES | IMPORT => assert_eq!((part, tool), (Part::Files, None), "{device:?}"),
                _ => assert_eq!(
                    (part, tool),
                    (Part::Contacts, Some(tab)),
                    "{device:?} {name}"
                ),
            }
            app.press(47, move |s| s.open_log_tab(name));
        }
        // The way back, a page under More and another screen each close it.
        app.look(|s| s.open_log_tab("Change several"));
        app.look(|s| s.choose_log_part(Part::Contacts));
        assert_eq!(app.look(|s| s.log_tool()), None);
        app.look(|s| s.open_log_tab("Logbooks"));
        app.look(|s| s.choose_log_part(Part::Callbook));
        assert_eq!(
            app.look(|s| (s.log_tool(), s.logbook_part())),
            (None, Part::Callbook)
        );
        app.look(|s| s.open_log_tab("Cards and labels"));
        app.call("show", json!({"screen": "Receive"}));
        assert_eq!(app.look(|s| s.log_tool()), None);
        // What was chosen in the list is still chosen on the page.
        app.call("log_contact", json!({"call": "Q1ABC"}));
        app.call("show", json!({"screen": "Logbook"}));
        let id = app.look(|s| s.contacts[0].id.clone());
        app.look(|s| {
            s.log.chosen.clear();
            s.log.chosen.insert(id.clone());
            s.open_log_tab("Change several");
        });
        assert_eq!(app.look(|s| s.log.chosen.len()), 1);
    }
    // The phone keeps its window.
    let mut app = started(cx, Device::Iphone);
    app.look(|s| s.open_log_tab("Change several"));
    assert_eq!(
        app.look(|s| (s.dialog, s.log.alone)),
        (Some(Dialog::Log), true)
    );
}

/// People move their whole log this way, and some did not get everything back from other programs.
#[gpui::test]
fn everything_comes_back_from_a_file(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let adif = "<EOH><CALL:5>Q1ABC<QSO_DATE:8>20261220<TIME_ON:6>120001<BAND:3>20m<FREQ:6>14.074<MODE:3>FT8\
        <STATION_CALLSIGN:5>Q9OWN<MY_GRIDSQUARE:6>JN58td<COMMENT:12>a <EOR> & b\n<APP_OTHER_ID:2>17<EOR>\
        <CALL:5>Q2XYZ<QSO_DATE:8>20200229<BAND:2>2m<MODE:2>FM<LOTW_QSL_RCVD:1>Y<EOR>\
        <CALL:5>Q3AAA<BAND:2>2m<MODE:2>FM<EOR>";
    let words = logbook(&mut app, json!({"action": "import", "adif": adif}));
    assert!(words.to_string().contains("1 without"), "{words}");
    log(&mut app, "Q4BBB", 14.2e6, "USB");
    let before = fields(&mut app, "");
    assert_eq!(
        before.len(),
        3,
        "the one without a date is no contact of 1970"
    );
    // The place of a callsign that the app did not know came with the contacts.
    let own = before.iter().find(|c| c["CALL"] == "Q1ABC").unwrap();
    assert_eq!(own["MY_GRIDSQUARE"], "JN58td");
    assert!(app.look(|_| crate::own::logged().contains(&"Q9OWN")));

    for format in ["ADIF", "ADIF as XML"] {
        let done = logbook(&mut app, json!({"action": "export", "format": format}));
        let file = done["files"][0].clone();
        let all = app.call("contacts", json!({}))["contacts"].clone();
        for contact in all.as_array().unwrap() {
            app.call("contact", json!({"id": contact["id"], "action": "delete"}));
        }
        assert_eq!(fields(&mut app, "").len(), 0);
        logbook(&mut app, json!({"action": "import", "file": file}));
        assert_eq!(fields(&mut app, ""), before, "{format}");
    }
}

/// What Ham Radio Deluxe writes, with its zeros, its own names of fields and a name of a mode that ADIF does not know.
const DELUXE: &str = "#   Created:  24-12-2026 21:47:00\r\n#\r\n<ADIF_VERS:3>2.2\r\n\
    <PROGRAMID:14>HamRadioDeluxe\r\n<EOH>\r\n\r\n<ant_az:3>0.0 <band:3>20m <call:5>Q1ABC <freq:9>14.200000 \
    <lotw_qsl_sent:1>Y <mode:3>USB <name:5>Maria <qso_date:8>20261224 <rx_pwr:3>0.0 <station_callsign:6>N0CALL \
    <time_on:6>214700 <EOR>\r\n<band:3>40m <call:5>Q2XYZ <freq:8>7.020000 <mode:2>CW <qso_date:8>20261225 \
    <time_on:6>080000 <EOR>\r\n";

/// People move over from Ham Radio Deluxe with a file, look at what is in it and take it.
#[gpui::test]
fn takes_over_a_logbook(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = started(cx, device);
        let file = app.home.join("deluxe.adi");
        std::fs::write(&file, DELUXE).unwrap();
        log_old(
            &mut app,
            "<CALL:5>Q1ABC<QSO_DATE:8>20261224<TIME_ON:4>2147<BAND:3>20m<MODE:3>SSB<QTH:4>Rome<EOR>",
        );
        let open = json!({"action": "open_import", "file": file});
        let shown = logbook(&mut app, open.clone());
        assert_eq!(shown["from"], "ADIF file of Ham Radio Deluxe", "{shown}");
        let counts = ["contacts", "new", "to_be_changed", "there_already"]
            .map(|n| shown[n].as_u64().unwrap());
        assert_eq!(counts, [2, 1, 1, 0]);
        app.wait(0.2);
        assert_eq!(fields(&mut app, "").len(), 1, "nothing is saved yet");

        set(&mut app, TWICE, json!("Leave them out"));
        assert_eq!(app.look(|s| s.import_merge().unwrap().changed.len()), 0);
        set(&mut app, TWICE, json!("Fill in what is missing"));
        app.look(|s| s.take_import());
        let first = fields(&mut app, "q1abc")[0].clone();
        assert_eq!(
            (&first["NAME"], &first["QTH"]),
            (&json!("Maria"), &json!("Rome"))
        );
        assert_eq!(
            (&first["MODE"], &first["LOTW_QSL_SENT"]),
            (&json!("SSB"), &json!("Y"))
        );
        assert_eq!(
            first["RX_PWR"],
            Value::Null,
            "a zero of Ham Radio Deluxe is no value"
        );
        assert_eq!(fields(&mut app, "").len(), 2);

        // The same file again changes nothing, and all of it can be taken back.
        let again = logbook(&mut app, open);
        assert_eq!(
            (&again["new"], &again["there_already"]),
            (&json!(0), &json!(2))
        );
        logbook(&mut app, json!({"action": "undo"}));
        assert_eq!(fields(&mut app, "").len(), 1);
        assert_eq!(fields(&mut app, "")[0]["NAME"], Value::Null);
    }
}

fn log_old(app: &mut Running, adif: &str) {
    logbook(
        app,
        json!({"action": "import", "adif": format!("<EOH>{adif}")}),
    );
}

#[gpui::test]
fn takes_a_database_of_ham_radio_deluxe(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let file = app.home.join("hrd.sqlite");
    let database = include_bytes!("../../../../crates/logbook/data/test/hrd.sqlite");
    std::fs::write(&file, database).unwrap();
    let done = logbook(
        &mut app,
        json!({"action": "import", "file": file, "duplicates": "Fill in what is missing"}),
    );
    let count = app.look(|s| s.contacts.len());
    assert!(count > 0, "{done}");
    logbook(
        &mut app,
        json!({"action": "import", "file": file, "duplicates": "Add them again"}),
    );
    assert_eq!(app.look(|s| s.contacts.len()), 2 * count);
}

/// Three contacts, the last one first in the list.
fn with_three(cx: &mut TestAppContext, device: Device) -> Running {
    let mut app = started(cx, device);
    log_old(
        &mut app,
        "<CALL:5>Q1ABC<QSO_DATE:8>20261220<TIME_ON:4>1200<BAND:3>20m<MODE:2>CW<NAME:3>Zoe<COUNTRY:5>Italy<EOR>\
         <CALL:5>Q2XYZ<QSO_DATE:8>20261221<TIME_ON:4>1200<BAND:3>40m<MODE:3>SSB<NAME:4>Anna<GRIDSQUARE:4>JO40<EOR>\
         <CALL:5>Q3AAA<QSO_DATE:8>20261222<TIME_ON:4>1200<BAND:2>2m<MODE:3>FT8<LOTW_QSL_RCVD:1>Y<EOR>",
    );
    app.call("show", json!({"screen": "Logbook"}));
    app
}

fn calls(app: &mut Running) -> Vec<String> {
    app.look(|s| {
        s.log_rows()
            .iter()
            .map(|i| s.contacts[*i].call.clone())
            .collect()
    })
}

#[gpui::test]
fn keeps_views_layouts_and_the_order(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = with_three(cx, device);
        assert_eq!(calls(&mut app), ["Q3AAA", "Q2XYZ", "Q1ABC"]);
        logbook(&mut app, json!({"action": "show", "sort": "NAME"}));
        assert_eq!(calls(&mut app)[..2], ["Q2XYZ", "Q1ABC"].map(String::from));
        logbook(&mut app, json!({"action": "show", "sort": "-CALL"}));
        assert_eq!(calls(&mut app), ["Q3AAA", "Q2XYZ", "Q1ABC"]);
        logbook(
            &mut app,
            json!({"action": "show", "sort": "", "view": "Morse"}),
        );
        assert_eq!(calls(&mut app), ["Q1ABC"]);

        logbook(&mut app, json!({"action": "show", "view": "All contacts"}));
        logbook(
            &mut app,
            json!({"action": "save_view", "view": "Shortwave", "search": "band:20m,40m"}),
        );
        assert_eq!(calls(&mut app).len(), 2);
        logbook(
            &mut app,
            json!({"action": "show", "search": "country:italy"}),
        );
        assert_eq!(calls(&mut app), ["Q1ABC"], "a search looks inside the view");
        let table = logbook(
            &mut app,
            json!({"action": "save_layout", "layout": "Mine", "columns": "CALL,NAME,LOTW"}),
        );
        assert!(table["done"].as_str().unwrap().contains("Mine"));
        let table = logbook(&mut app, json!({"action": "show"}));
        assert_eq!(
            (&table["view"], &table["layout"]),
            (&json!("Shortwave"), &json!("Mine"))
        );
        assert_eq!(table["columns"], json!(["CALL", "NAME", "LOTW"]));
        app.wait(0.2);

        logbook(
            &mut app,
            json!({"action": "delete_view", "view": "Shortwave"}),
        );
        logbook(
            &mut app,
            json!({"action": "delete_layout", "layout": "Mine"}),
        );
        logbook(&mut app, json!({"action": "show", "search": ""}));
        let table = logbook(&mut app, json!({"action": "show"}));
        assert_eq!(
            (&table["view"], &table["layout"]),
            (&json!("All contacts"), &json!("Everyday"))
        );
        assert_eq!(calls(&mut app).len(), 3);
    }
}

#[gpui::test]
fn marks_and_fills_what_is_chosen(cx: &mut TestAppContext) {
    let mut app = with_three(cx, Device::Computer);
    logbook(
        &mut app,
        json!({"action": "choose", "search": "band:40m,2m"}),
    );
    assert_eq!(app.look(|s| s.chosen_contacts().len()), 2);
    app.wait(0.2);

    let mark = |app: &mut Running, field: &str, value: &str| {
        logbook(
            app,
            json!({"action": "mark", "search": "q1abc", "field": field, "value": value}),
        );
        fields(app, "q1abc")[0].clone()
    };
    let marked = mark(&mut app, "Card", "sent");
    assert_eq!(marked["QSL_SENT"], "Y");
    assert_eq!(marked["QSLSDATE"].as_str().unwrap().len(), 8);
    assert_eq!(mark(&mut app, "LoTW", "received")["LOTW_QSL_RCVD"], "Y");
    assert_ne!(mark(&mut app, "LoTW", "not received")["LOTW_QSL_RCVD"], "Y");

    logbook(
        &mut app,
        json!({"action": "fill", "search": "q2xyz", "field": "distance"}),
    );
    let far: f64 = fields(&mut app, "q2xyz")[0]["DISTANCE"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((600.0..900.0).contains(&far), "{far}");
    // The country follows from a real callsign. What is written there stays.
    set(&mut app, crate::log_import::PLACES, json!(false));
    log_old(
        &mut app,
        "<CALL:5>DL0XX<QSO_DATE:8>20261223<TIME_ON:4>1200<BAND:3>20m<MODE:2>CW<CQZ:2>15<EOR>",
    );
    logbook(
        &mut app,
        json!({"action": "fill", "search": "dl0xx", "field": "country"}),
    );
    let entry = fields(&mut app, "dl0xx")[0].clone();
    assert_eq!(
        (&entry["DXCC"], &entry["CQZ"]),
        (&json!("230"), &json!("15")),
        "{entry}"
    );
}

#[gpui::test]
fn gives_new_contacts_what_is_always_the_same(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    logbook(
        &mut app,
        json!({"action": "new_contacts", "field": "MY_RIG", "value": "Homemade"}),
    );
    log(&mut app, "DL0XX", 14.03e6, "CW");
    let entry = fields(&mut app, "dl0xx")[0].clone();
    assert_eq!(
        (&entry["MY_RIG"], &entry["DXCC"]),
        (&json!("Homemade"), &json!("230")),
        "{entry}"
    );
    let wrong = app
        .try_call(
            "logbook",
            json!({"action": "new_contacts", "field": "CALL", "value": "Q1ABC"}),
        )
        .unwrap_err();
    assert!(wrong.contains("different"), "{wrong}");
    let given = logbook(
        &mut app,
        json!({"action": "new_contacts", "field": "MY_RIG", "value": ""}),
    );
    assert_eq!(given["every_new_contact_gets"], json!({}));

    // A field of the form that is only in one of its groups.
    app.look(|s| s.texts.insert("Call", "q5new".into()));
    logbook(
        &mut app,
        json!({"action": "write", "field": "SIG_INFO", "value": "Castle 7"}),
    );
    app.look(|s| s.log_contact());
    assert_eq!(fields(&mut app, "q5new")[0]["SIG_INFO"], "Castle 7");
}

#[gpui::test]
fn the_keyboard_goes_through_the_table(cx: &mut TestAppContext) {
    let mut app = with_three(cx, Device::Computer);
    let here = |app: &mut Running| app.look(|s| s.contacts[s.contact].call.clone());
    app.tap("home");
    assert_eq!(here(&mut app), "Q3AAA");
    app.tap("down");
    assert_eq!(here(&mut app), "Q2XYZ");
    app.tap("end");
    assert_eq!(here(&mut app), "Q1ABC");
    app.tap("up");
    assert_eq!(here(&mut app), "Q2XYZ");
    app.tap("delete");
    app.wait(0.2);
    let station = app.station.clone();
    station.update(&mut app.cx, |s, cx| s.answer_yes(cx));
    assert_eq!(calls(&mut app), ["Q3AAA", "Q1ABC"]);
}

/// Every part of what is known about a contact, the menus and the sheets.
#[gpui::test]
fn shows_all_about_a_contact(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = with_three(cx, device);
        app.fill();
        set(&mut app, crate::log_table::DETAILS, json!(true));
        for part in crate::log_detail::PARTS {
            app.look(|s| {
                s.log.detail = crate::log_detail::PARTS
                    .iter()
                    .position(|p| *p == part)
                    .unwrap()
            });
            app.wait(0.1);
        }
    }
}

#[gpui::test]
fn keeps_logbooks_apart(cx: &mut TestAppContext) {
    let mut app = with_three(cx, Device::Computer);
    let before = calls(&mut app).len();
    let files = |app: &mut Running| {
        let folder = app.look(|_| crate::config::folder().unwrap().join("logbook"));
        let files = std::fs::read_dir(folder).unwrap().flatten();
        let texts = files.filter_map(|f| std::fs::read_to_string(f.path()).ok());
        texts.collect::<String>()
    };
    // Whoever has only one sees and keeps nothing of it.
    assert!(!files(&mut app).contains("PERFECTSDR_LOGBOOK"));
    assert!(app.look(|s| s.book_label()).is_none());

    logbook(
        &mut app,
        json!({"action": "new_logbook", "logbook": "Club"}),
    );
    let again = json!({"action": "new_logbook", "logbook": "club"});
    assert!(app.try_call("logbook", again).is_err());
    assert_eq!(calls(&mut app).len(), 0);
    log(&mut app, "Q9CLUB", 14.03e6, "CW");
    assert_eq!(calls(&mut app), ["Q9CLUB"]);
    // What is in the other one is new here, and what comes stays here.
    logbook(&mut app, json!({"action": "import", "adif": ADIF}));
    assert_eq!(calls(&mut app).len(), 3);
    let all = logbook(&mut app, json!({"action": "logbooks"}));
    assert_eq!(all["logbooks"][0]["contacts"], before);
    assert_eq!(all["logbooks"][1]["contacts"], 3);
    assert_eq!(all["logbooks"][1]["open"], true);

    let full = json!({"action": "remove_logbook", "logbook": "Club"});
    assert!(app.try_call("logbook", full.clone()).is_err());
    let to = json!({"action": "move", "search": "q9club", "logbook": "Main logbook"});
    logbook(&mut app, to);
    assert_eq!(calls(&mut app).len(), 2);
    let new = json!({"action": "rename_logbook", "logbook": "Club", "value": "Island"});
    logbook(&mut app, new);
    assert!(app.look(|s| s.open_book() == "Island" && s.book_label().is_some()));
    assert_eq!(calls(&mut app).len(), 2);
    app.call("show", json!({"screen": "Logbook"}));
    app.look(|s| s.open_log_tab("Logbooks"));
    app.wait(0.2);

    // A backup has all of them.
    let backup = logbook(&mut app, json!({"action": "backup"}));
    let text = text_of(&backup["file"]);
    assert!(text.contains("Q9CLUB") && text.contains("Island"));
    logbook(&mut app, json!({"action": "delete", "search": "*"}));
    logbook(
        &mut app,
        json!({"action": "remove_logbook", "logbook": "Island"}),
    );
    assert_eq!(calls(&mut app).len(), before + 1);
    assert!(app.look(|s| s.book_label()).is_none());
}

#[gpui::test]
fn listener_reports_are_no_contacts(cx: &mut TestAppContext) {
    let mut app = started(cx, Device::Computer);
    let id = log(&mut app, "DL0XYZ", 14.03e6, "CW");
    assert_eq!(app.look(|s| s.award_log().contacts.len()), 1);
    let mark = json!({"action": "change", "field": "SWL", "value": "Y", "search": "dl0xyz"});
    logbook(&mut app, mark);
    assert_eq!(app.look(|s| s.award_log().contacts.len()), 0);
    assert_eq!(fields(&mut app, "is:listened").len(), 1);
    let (c, entry) = app.look(|s| (s.contacts[0].clone(), s.entry(&id).unwrap()));
    let facts = app.look(|s| s.contact_facts(&c, &entry));
    assert!(facts.iter().any(|f| f.1 == "Listener report"));
}
