// SPDX-License-Identifier: MPL-2.0

//! What the logbook does besides writing contacts down: finding and changing many, contests, files for others, backups,
//! labels, and contacts that other programs send.

use std::net::UdpSocket;

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{ADIF, Device, Running};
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
    assert_eq!(state["state"], format!("Listens on port {port}"));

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
