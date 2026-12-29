// SPDX-License-Identifier: MPL-2.0

//! DX spots in the whole app, with a cluster node, POTA and PSK Reporter that are made up.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, point, px};
use serde_json::{Value, json};

use super::rotator::connect;
use super::{Device, Running};
use crate::cluster;
use crate::station::{Screen, date_at, now};
use crate::tablet::quick_log;

/// Asks for the callsign, sends these spots, and passes on every line that comes.
pub(super) fn node(spots: &'static str) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (sender, heard) = channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            stream.write_all(b"login: ").unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            for (i, line) in lines.map_while(Result::ok).enumerate() {
                if i == 0 {
                    let _ = stream.write_all(b"Hello, this is Q0NODE\r\n");
                    let _ = stream.write_all(spots.as_bytes());
                }
                if sender.send(line).is_err() {
                    return;
                }
            }
        }
    });
    (address, heard)
}

/// Gives everybody this answer and passes on what was asked for.
pub(super) fn service(answer: String) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (sender, asked) = channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && stream.read_exact(&mut byte).is_ok() {
                request.push(byte[0]);
            }
            let length = answer.len();
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(format!("{head}{answer}").as_bytes());
            let request = String::from_utf8_lossy(&request).to_string();
            let _ = sender.send(request.lines().next().unwrap_or_default().into());
        }
    });
    (address, asked)
}

/// Waits until so many spots are there.
#[track_caller]
pub(super) fn known(app: &mut Running, count: usize) -> Value {
    app.until("spots", |_| true);
    for _ in 0..800 {
        let state = app.call("spots", json!({}));
        if state["known"] == count {
            return state;
        }
        std::thread::sleep(Duration::from_millis(25));
        app.wait(0.3);
    }
    panic!("{:#}", app.call("spots", json!({})));
}

/// Lets the app go on until this is there, but not for ever.
#[track_caller]
pub(super) fn waits<T>(
    app: &mut Running,
    what: &str,
    mut look: impl FnMut(&mut Running) -> Option<T>,
) -> T {
    let limit = Instant::now() + Duration::from_secs(120);
    loop {
        std::thread::sleep(Duration::from_millis(20));
        app.wait(0.25);
        if let Some(found) = look(app) {
            return found;
        }
        if Instant::now() > limit {
            panic!("{what} did not come: {:#}", app.call("spots", json!({})));
        }
    }
}

/// The first alarm.
#[track_caller]
fn alarm(app: &mut Running) -> String {
    waits(app, "the alarm", |app| {
        app.look(|s| s.cluster.rung.first().cloned())
    })
}

#[track_caller]
pub(super) fn hears(heard: &Receiver<String>, wanted: &str) {
    let limit = Instant::now() + Duration::from_secs(60);
    let left = || limit.saturating_duration_since(Instant::now());
    while heard.recv_timeout(left()).expect(wanted) != wanted {}
}

const SPOTS: &str = "DX de Q2XYZ:     14025.0  Q1DX         CW up 2\r\n\
    DX de Q2XYZ:     14195.0  Q3ABC        SSB POTA DE-0001\r\n\
    DX de Q4XYZ-#:   14030.0  Q9SKM        CW 21 dB 25 WPM CQ\r\n\
    DX de Q2XYZ:      7150.0  Q5ABC        SSB\r\n";

/// An app with the callsign that is connected to the made-up node.
pub(super) fn connected(cx: &mut TestAppContext, device: Device) -> (Running, Receiver<String>) {
    let (address, heard) = node(SPOTS);
    let mut app = Running::start(cx, device);
    let values = json!({
        "Callsign": "Q0ABC", "Grid locator": "KN41", "Cluster address": address, "Spot alarm": "Q3*",
        "DX cluster": true, "Spots to look for": "Everything", "DX spots view": "Table",
    });
    app.call("set", json!({"values": values}));
    (app, heard)
}

#[gpui::test]
fn a_cluster_brings_spots(cx: &mut TestAppContext) {
    let (mut app, heard) = connected(cx, Device::Computer);
    let notice = alarm(&mut app);
    assert!(notice.contains("Q3ABC on 20 m"), "{notice}");
    // Without asking for them there are none of the automatic receivers.
    let state = known(&mut app, 3);
    assert_eq!(state["sources"]["cluster"], "Connected");
    hears(&heard, "Q0ABC");
    hears(&heard, "unset/skimmer");
    let find = |state: &Value, call: &str| {
        let all = state["spots"].as_array().unwrap();
        all.iter().find(|s| s["call"] == call).cloned()
    };
    let park = find(&state, "Q3ABC").unwrap();
    assert_eq!(
        (&park["activity"], &park["reference"], &park["worked"]),
        (&json!("POTA"), &json!("DE-0001"), &json!("New"))
    );

    // Filters, also those of the screen.
    let calls = |app: &mut Running, given: Value| -> Vec<String> {
        let state = app.call("spots", given);
        let all = state["spots"].as_array().unwrap().iter();
        let mut all: Vec<_> = all.map(|s| s["call"].as_str().unwrap().into()).collect();
        all.sort();
        all
    };
    assert_eq!(calls(&mut app, json!({"band": "40 m"})), ["Q5ABC"]);
    let given = json!({"band": "All", "mode": "Voice"});
    assert_eq!(calls(&mut app, given), ["Q3ABC", "Q5ABC"]);
    assert_eq!(calls(&mut app, json!({"activity": "POTA"})), ["Q3ABC"]);
    let given = json!({"mode": "All", "activity": "All", "find": "up"});
    assert_eq!(calls(&mut app, given), ["Q1DX"]);
    app.call("spots", json!({"find": ""}));

    // Tuning fills the line of the logbook, but never over something typed.
    app.call("spots", json!({"action": "tune", "call": "q5abc"}));
    let tuned = |app: &mut Running| {
        app.look(|s| {
            let rx = &s.receivers[s.selected_on(Screen::Receive)];
            (
                rx.frequency,
                rx.mode.label(),
                s.text(quick_log::LINE).to_string(),
            )
        })
    };
    assert_eq!(tuned(&mut app), (7.15e6, "LSB", "Q5ABC ".into()));
    app.call("spots", json!({"action": "tune", "call": "Q1DX"}));
    assert_eq!(tuned(&mut app), (14.025e6, "CW", "Q1DX ".into()));
    app.look(|s| s.texts.insert(quick_log::LINE, "Q7ABC 59".into()));
    app.call("spots", json!({"action": "tune", "call": "Q3ABC"}));
    assert_eq!(tuned(&mut app), (14.195e6, "USB", "Q7ABC 59".into()));
    let gone = app.try_call("spots", json!({"action": "tune", "call": "Q8ABC"}));
    assert!(gone.is_err());

    // Once it is in the logbook, that shows.
    let contact = json!({
        "call": "Q1DX", "date": "2026-12-20", "time": "10:00", "frequency_hz": 14020000, "mode": "CW",
    });
    app.call("log_contact", contact);
    app.wait(4.0);
    let state = app.call("spots", json!({}));
    assert_eq!(find(&state, "Q1DX").unwrap()["worked"], "In log");

    // A spot and a command of one's own.
    let spot = json!({"action": "send", "call": "Q6ABC", "comment": "loud here", "frequency_hz": 21025000});
    app.call("spots", spot);
    hears(&heard, "DX 21025.0 Q6ABC loud here");
    app.look(|s| s.texts.insert(cluster::CALL, "Q6ABC".into()));
    app.look(|s| s.send_typed_spot());
    hears(&heard, "DX 14195.0 Q6ABC");
    app.call("spots", json!({"action": "command", "line": "sh/dx 5"}));
    hears(&heard, "sh/dx 5");

    app.call("spots", json!({"action": "clear"}));
    assert_eq!(app.call("spots", json!({}))["known"], 0);
    app.call("spots", json!({"action": "disconnect"}));
    app.wait(1.0);
    let state = app.call("spots", json!({}));
    assert_eq!(state["sources"]["cluster"], "Off");
    assert!(
        app.try_call("spots", json!({"action": "command", "line": "sh/dx"}))
            .is_err()
    );
}

#[gpui::test]
fn skimmers_have_to_be_wanted(cx: &mut TestAppContext) {
    let (mut app, heard) = connected(cx, Device::Computer);
    app.call("set", json!({"values": {"Skimmer spots": true}}));
    let state = known(&mut app, 4);
    hears(&heard, "set/skimmer");
    let all = state["spots"].as_array().unwrap();
    let skimmed = all.iter().find(|s| s["call"] == "Q9SKM").unwrap();
    assert_eq!(
        (&skimmed["source"], &skimmed["snr_db"]),
        (&json!("Skimmer"), &json!(21))
    );
}

#[gpui::test]
fn a_cluster_needs_a_callsign(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("spots", json!({"action": "connect"}));
    app.wait(1.0);
    let state = app.call("spots", json!({}));
    let words = state["sources"]["cluster"].as_str().unwrap();
    assert!(words.contains("callsign is missing"), "{words}");
}

#[gpui::test]
fn parks_and_reports_are_asked_for(cx: &mut TestAppContext) {
    let time = format!("{}T{}", date_at(now()), crate::station::clock_at(now()));
    let (pota, parks) = service(
        json!([{
            "activator": "Q1ABC", "frequency": "14062", "mode": "CW", "reference": "DE-0001", "spotTime": time,
            "spotter": "Q2XYZ", "comments": "", "name": "Made-up Forest",
        }])
        .to_string(),
    );
    let seconds = now() as u64;
    let (reporter, reports) = service(format!(
        "<?xml version=\"1.0\"?><receptionReports><receptionReport receiverCallsign=\"Q3XYZ\" receiverLocator=\"KN41\" \
         senderCallsign=\"Q4ABC\" senderLocator=\"JO40\" frequency=\"14075100\" flowStartSeconds=\"{seconds}\" \
         mode=\"FT8\" sNR=\"-12\"/></receptionReports>"
    ));
    let mut app = Running::start(cx, Device::Ipad);
    app.look(|s| (s.cluster.servers.pota, s.cluster.servers.reporter) = (pota, reporter));
    app.wait(1.0);
    // Nothing is asked before it is turned on.
    assert!(parks.try_recv().is_err() && reports.try_recv().is_err());
    let values = json!({
        "Callsign": "Q0ABC", "Grid locator": "KN41ab", "POTA spots": true, "PSK Reporter": "Heard around me",
    });
    app.call("set", json!({"values": values}));
    let state = known(&mut app, 2);
    let places: Vec<_> = state["spots"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| [&s["place"], &s["grid"]])
        .collect();
    assert!(places.contains(&&json!("Made-up Forest")) && places.contains(&&json!("JO40")));
    // No more than four letters of the locator leave the computer.
    let question = reports.try_recv().unwrap();
    assert!(
        question.contains("KN41") && !question.to_uppercase().contains("KN41AB"),
        "{question}"
    );
    assert!(!question.contains("Q0ABC"), "{question}");

    // Another question has to wait for five minutes.
    app.call("set", json!({"values": {"PSK Reporter": "Who hears me"}}));
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(3.0);
    assert!(reports.try_recv().is_err() && parks.try_iter().count() == 1);
    let state = app.call("spots", json!({}));
    let words = state["sources"]["psk_reporter"].as_str().unwrap();
    assert!(words.starts_with("Asks at"), "{words}");
}

#[gpui::test]
fn who_hears_me_is_listed(cx: &mut TestAppContext) {
    let seconds = now() as u64;
    let (reporter, asked) = service(format!(
        "<receptionReports><receptionReport receiverCallsign=\"Q3XYZ\" receiverLocator=\"JO40\" \
         senderCallsign=\"Q0ABC\" senderLocator=\"KN41\" frequency=\"14075100\" flowStartSeconds=\"{seconds}\" \
         mode=\"FT8\" sNR=\"-12\"/></receptionReports>"
    ));
    for device in [Device::Computer, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.look(|s| s.cluster.servers.reporter = reporter.clone());
        let values = json!({"Callsign": "Q0ABC", "PSK Reporter": "Who hears me"});
        app.call("set", json!({"values": values}));
        app.call("show", json!({"screen": "DX spots"}));
        let question = waits(&mut app, "the question", |_| asked.try_recv().ok());
        assert!(question.contains("Q0ABC"), "{question}");
        waits(&mut app, "the report", |app| {
            app.look(|s| (!s.cluster.spots.heard_by.is_empty()).then_some(()))
        });
        let state = app.call("spots", json!({}));
        assert_eq!(state["who_hears_me"][0]["receiver"], "Q3XYZ");
        assert_eq!(state["known"], 0);
    }
}

/// The callsigns on the waterfall and on the band map can be pressed.
#[gpui::test]
fn a_callsign_on_the_waterfall_is_pressed(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let (mut app, _heard) = connected(cx, device);
        known(&mut app, 3);
        app.call("show", json!({"screen": "Receive"}));
        // The other stations of the band are in the picture then.
        app.call("spots", json!({"action": "tune", "call": "Q3ABC"}));
        app.wait(0.5);
        let device = app.look(|s| s.receivers[s.selected()].device);
        app.look(|s| {
            let radio = s.radio_mut(device).unwrap();
            (radio.center, radio.span) = (14.11e6, 400e3);
        });
        app.wait(0.2);
        let place = app.look(|s| {
            let scope = s.radio(device).unwrap().scope.borrow();
            let (left, top) = (scope.bounds.left(), scope.bounds.top());
            let (wide, high) = (
                f32::from(scope.bounds.size.width),
                f32::from(scope.bounds.size.height),
            );
            let places =
                (0..high as usize).flat_map(|y| (0..wide as usize).step_by(4).map(move |x| (x, y)));
            let mut places = places.map(|(x, y)| point(left + px(x as f32), top + px(y as f32)));
            places.find(|p| scope.flag_at(*p).is_some_and(|f| f.0 == "Q1DX"))
        });
        let place = place.expect("the callsign is not drawn");
        app.cx.simulate_click(place, Modifiers::default());
        app.wait(0.1);
        let tuned = app.look(|s| s.receivers[s.selected()].frequency);
        assert_eq!(tuned, 14.025e6);

        // Without the switch it is only a waterfall.
        app.call("set", json!({"values": {"Spots on the waterfall": false}}));
        app.wait(0.1);
        assert!(app.look(|s| s.flags(14.11e6, 400e3).is_empty()));
    }
}

#[gpui::test]
fn the_band_map_is_zoomed_and_pressed(cx: &mut TestAppContext) {
    let (mut app, _heard) = connected(cx, Device::Computer);
    known(&mut app, 3);
    app.call("spots", json!({"band": "20 m"}));
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(0.2);
    let bounds = app.look(|s| s.cluster.maps.bounds());
    assert!(bounds.size.height > px(400.0), "{bounds:?}");
    // The scale at the left is only a place, the names are beside it.
    let at = |part: f32| {
        point(
            bounds.left() + px(8.0),
            bounds.top() + bounds.size.height * part,
        )
    };
    app.cx.simulate_click(at(0.5), Modifiers::default());
    app.wait(0.1);
    let tuned =
        |app: &mut Running| app.look(|s| s.receivers[s.selected_on(Screen::Receive)].frequency);
    assert!((tuned(&mut app) - 14.175e6).abs() < 2e3);
    app.look(|s| s.zoom_map(0.0, 0.1));
    app.wait(0.1);
    app.cx.simulate_click(at(0.5), Modifiers::default());
    app.wait(0.1);
    assert!((tuned(&mut app) - 14.0175e6).abs() < 2e3);
    // The parts of the screen can have windows of their own.
    app.call("window", json!({"window": "band map", "action": "out"}));
    app.call("window", json!({"window": "spots", "action": "out"}));
    app.wait(0.3);
}

/// Every page with something on it, on every device.
#[gpui::test]
fn everything_can_be_pressed(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let (mut app, _heard) = connected(cx, device);
        known(&mut app, 3);
        app.press(61, |s| {
            s.show(Screen::Spots);
            s.dialog = None;
        });
    }
}

/// Real prefixes, because the country is found by them.
const COUNTRIES: &str = "DX de Q2XYZ:     14195.0  DL0XYZ       SSB\r\n\
    DX de Q2XYZ:     14025.0  DL0XYZ       CW\r\n\
    DX de Q2XYZ:      7150.0  DL0XYZ       SSB\r\n\
    DX de Q2XYZ:     14200.0  DL1XYZ       SSB\r\n\
    DX de Q2XYZ:     14210.0  JA0XYZ       SSB\r\n\
    DX de Q2XYZ:     14220.0  Q1ABC        SSB\r\n";

#[gpui::test]
fn what_is_new_for_the_logbook_shows(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        let contact = json!({"call": "DL0XYZ", "frequency_hz": 14.2e6, "mode": "SSB"});
        app.call("log_contact", contact);
        let (address, _heard) = node(COUNTRIES);
        let values = json!({
            "Callsign": "Q0ABC", "Grid locator": "KN41", "Cluster address": address, "DX cluster": true,
            "Alarm for new countries": true,
        });
        app.call("set", json!({"values": values}));
        app.call("show", json!({"screen": "DX spots"}));
        let notice = alarm(&mut app);
        assert!(notice.contains("JA0XYZ on 20 m"), "{notice}");
        assert!(notice.contains("Japan"), "{notice}");
        let state = known(&mut app, 6);
        let worth = |call: &str, hz: f64| {
            let all = state["spots"].as_array().unwrap();
            let same = |s: &&Value| s["call"] == call && s["frequency_hz"] == hz;
            all.iter()
                .find(same)
                .unwrap_or_else(|| panic!("{call} {hz} {state:#}"))["worked"]
                .clone()
        };
        assert_eq!(worth("DL0XYZ", 14.195e6), "In log");
        assert_eq!(worth("DL0XYZ", 14.025e6), "New mode");
        assert_eq!(worth("DL0XYZ", 7.15e6), "New band");
        assert_eq!(worth("DL1XYZ", 14.2e6), "New");
        assert_eq!(worth("JA0XYZ", 14.21e6), "New country");
        assert_eq!(worth("Q1ABC", 14.22e6), "New");

        let mut fitting = |given: Value| app.call("spots", given)["fitting"].clone();
        assert_eq!(fitting(json!({"worth": "New countries"})), 1);
        assert_eq!(fitting(json!({"worth": "New countries, bands, modes"})), 3);
        assert_eq!(fitting(json!({"worth": "Not in the log"})), 5);
        assert_eq!(fitting(json!({"worth": "All", "find": "japan"})), 1);
    }
}

#[gpui::test]
fn the_antenna_turns_to_a_spot(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    // The node adds where the receiver is.
    let clock = crate::station::clock_at(now()).replace(':', "");
    let heard = format!("JA0XYZ       SSB     {}Z JO40", &clock[..4]);
    let spots = COUNTRIES.replace("JA0XYZ       SSB", &heard);
    let (address, _heard) = node(spots.leak());
    let values = json!({"Callsign": "Q0ABC", "Cluster address": address, "DX cluster": true});
    app.call("set", json!({"values": values}));
    known(&mut app, 6);
    let turn = |call: &str| json!({"action": "turn", "call": call});
    assert!(app.try_call("spots", turn("JA0XYZ")).is_err());
    let told = connect(&mut app);
    app.call("show", json!({"screen": "DX spots"}));
    app.wait(0.2);
    app.call("spots", turn("JA0XYZ"));
    app.until("a command", |_| !told.lock().unwrap().is_empty());
    let line = told.lock().unwrap()[0].clone();
    let azimuth: f64 = line.split(' ').nth(1).unwrap().parse().unwrap();
    // Japan is north-east of Turkey, and who heard it is in the north-west.
    assert!((40.0..70.0).contains(&azimuth), "{line}");
    // A callsign that belongs to no country.
    assert!(app.try_call("spots", turn("Q1ABC")).is_err());
}
