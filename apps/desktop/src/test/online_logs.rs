// SPDX-License-Identifier: MPL-2.0

//! The online logbooks from the settings to the logbook, with a made-up server on this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use perfect_sdr_upload::Places;
use serde_json::{Value, json};

use super::{ADIF, Device, Running};
use crate::online_logs::{self, lists};
use crate::words::{self, tests};

/// What the server was asked: the path and the body.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn server(answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static) -> (Places, Seen) {
    server_of_bytes(move |path, body| {
        let (status, text) = answer(path, body);
        (status, text.into_bytes())
    })
}

fn server_of_bytes(
    answer: impl Fn(&str, &str) -> (u16, Vec<u8>) + Send + 'static,
) -> (Places, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let keeps = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(&stream);
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    break;
                }
                lines.push(line.to_lowercase());
            }
            let Some(first) = lines.first() else { continue };
            let path = first.split(' ').nth(1).unwrap().to_string();
            let length = lines.iter().find_map(|l| l.strip_prefix("content-length:"));
            let mut body = vec![0; length.map_or(0, |l| l.trim().parse().unwrap())];
            reader.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            let (status, text) = answer(&path, &body);
            keeps.lock().unwrap().push((path, body));
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n", text.len());
            let _ = write!(stream, "{head}Connection: close\r\n\r\n");
            let _ = stream.write_all(&text);
        }
    });
    (Places::all_at(&address), seen)
}

/// Nobody is there.
fn nowhere() -> Places {
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    Places::all_at(&format!("http://{free}"))
}

/// Club Log and QRZ, which take everything. QRZ says that DL0XYZ is confirmed.
fn friendly(path: &str, body: &str) -> (u16, String) {
    if path.starts_with("/api/v1/qso/batch") {
        let body: Value = serde_json::from_str(body).unwrap();
        let one = |_| json!({"status": "created", "qsoid": 5, "message": ""});
        let results: Vec<Value> = body["qsos"].as_array().unwrap().iter().map(one).collect();
        return (200, json!({"results": results}).to_string());
    }
    let text = match body.contains("ACTION=FETCH") {
        true => {
            "RESULT=OK&COUNT=2&ADIF=&lt;call:6&gt;DL0XYZ&lt;qso_date:8&gt;20261221&lt;time_on:4&gt;1302&lt;band:3&gt;20m\
             &lt;mode:3&gt;SSB&lt;app_qrzlog_logid:1&gt;1&lt;eor&gt;&lt;call:6&gt;DL0NOT&lt;qso_date:8&gt;20261221\
             &lt;time_on:4&gt;1302&lt;band:3&gt;20m&lt;mode:3&gt;SSB&lt;app_qrzlog_logid:1&gt;2&lt;eor&gt;"
        }
        false => "RESULT=OK&LOGID=7&COUNT=1",
    };
    (200, text.into())
}

impl Running {
    fn online(&mut self, places: &Places) {
        self.call("set", json!({"values": {"Callsign": "Q1ABC"}}));
        self.look(|s| s.online.places = Some(places.clone()));
    }

    /// The state of the access to a service.
    fn log(&mut self, service: &str) -> Value {
        let state = self.call("online_logs", json!({}));
        let all = state["set_up"].as_array().unwrap();
        let found = all.iter().find(|a| a["service"] == service);
        found.cloned().unwrap_or_default()
    }

    #[track_caller]
    fn log_until(&mut self, service: &str, done: impl Fn(&Value) -> bool) -> Value {
        let limit = Instant::now() + Duration::from_secs(60);
        loop {
            std::thread::sleep(Duration::from_millis(10));
            self.wait(1.0);
            let state = self.log(service);
            if done(&state) {
                return state;
            }
            assert!(Instant::now() < limit, "{state:#}");
        }
    }

    fn field(&mut self, call: &str, name: &str) -> String {
        self.look(|s| {
            let contact = s.contacts.iter().find(|c| c.call == call).unwrap();
            s.entry(&contact.id).unwrap().get(name).to_string()
        })
    }

    fn set_text(&mut self, name: &str, text: &str) {
        self.call("set", json!({"values": {name: text}}));
    }
}

#[gpui::test]
fn new_contacts_go_to_the_online_log(cx: &mut TestAppContext) {
    let (places, seen) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.fill();
    // Typed on the page of the settings.
    app.set_text("QRZ API key", "ABCD-1234");
    app.look(|s| s.on.insert("Send new contacts to QRZ"));
    app.wait(6.0);
    let state = app.log("QRZ");
    assert_eq!(state["contacts"]["not_there"], 2);
    assert_eq!(state["contacts"]["waiting"], 0);
    assert!(
        seen.lock().unwrap().is_empty(),
        "old contacts went out by themselves"
    );

    app.call(
        "log_contact",
        json!({"call": "Q9NEW", "frequency_hz": 14.2e6, "mode": "USB", "name": "Ada"}),
    );
    app.log_until("QRZ", |s| {
        s["contacts"]["not_there"] == 2 && s["working"].is_null()
    });
    assert_eq!(app.field("Q9NEW", "QRZCOM_QSO_UPLOAD_STATUS"), "Y");
    assert_eq!(app.field("TA0ABC", "QRZCOM_QSO_UPLOAD_STATUS"), "");
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].1.contains("Q9NEW") && !seen[0].1.contains("Ada"));
    }

    // The old ones go when the person says so.
    app.call("online_logs", json!({"action": "send", "service": "qrz"}));
    app.log_until("QRZ", |s| s["contacts"]["not_there"] == 0);
    assert_eq!(app.field("TA0ABC", "QRZCOM_QSO_UPLOAD_STATUS"), "Y");
    app.wait(10.0);
    assert_eq!(seen.lock().unwrap().len(), 3, "a contact went out twice");

    app.call("online_logs", json!({"action": "fetch", "service": "QRZ"}));
    let state = app.log_until("QRZ", |s| s["fetched_new"] == 1);
    assert_eq!(state["contacts"]["confirmed"], 1);
    assert_eq!(state["fetched_not_in_logbook"], 1);
    assert_eq!(app.field("DL0XYZ", "QRZCOM_QSO_DOWNLOAD_STATUS"), "Y");
    // That it is confirmed is nothing to send.
    assert_eq!(state["contacts"]["not_there"], 0);
}

#[gpui::test]
fn contacts_wait_for_a_connection(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Iphone);
    app.online(&nowhere());
    let set_up =
        json!({"action": "set_up", "service": "QRZ", "secret": "ABCD-1234", "send_new": true});
    app.call("online_logs", set_up);
    app.call(
        "log_contact",
        json!({"call": "Q9NEW", "frequency_hz": 14.2e6, "mode": "USB"}),
    );
    let state = app.log_until("QRZ", |s| !s["sending"].is_null());
    assert_eq!(state["contacts"]["waiting"], 1);
    assert!(
        state["sending"]["tries_again_in_s"].as_f64().unwrap() > 30.0,
        "{state}"
    );

    // The next day, after a new start of the app.
    app.wait(3.0);
    let home = app.home.clone();
    std::mem::forget(app);
    let (places, seen) = server(friendly);
    let mut app = Running::open(cx, Device::Iphone, home);
    app.look(|s| s.online.places = Some(places));
    app.wait(3.0);
    assert_eq!(app.log("QRZ")["contacts"]["waiting"], 1);
    app.call("online_logs", json!({"action": "retry", "service": "QRZ"}));
    app.log_until("QRZ", |s| s["contacts"]["not_there"] == 0);
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[gpui::test]
fn club_log_is_not_asked_again_after_a_refusal(cx: &mut TestAppContext) {
    let (places, seen) = server(|_, _| {
        (
            403,
            json!({"error": {"code": "forbidden", "message": "Not your callsign"}}).to_string(),
        )
    });
    let mut app = Running::start(cx, Device::Ipad);
    app.online(&places);
    app.fill();
    let set_up = json!({"action": "set_up", "service": "Club Log", "secret": "cl_wrong", "send_new": true, "fetch_daily": true});
    app.call("online_logs", set_up);
    app.call(
        "online_logs",
        json!({"action": "send", "service": "Club Log"}),
    );
    let state = app.log_until("Club Log", |s| !s["sending"].is_null());
    assert!(
        state["sending"]["problem"]
            .as_str()
            .unwrap()
            .contains("Not your callsign")
    );
    assert!(state["sending"]["tries_again_in_s"].is_null());
    let count = seen.lock().unwrap().len();
    assert_eq!(count, 1);
    app.call(
        "log_contact",
        json!({"call": "Q9NEW", "frequency_hz": 14.2e6, "mode": "USB"}),
    );
    app.wait(120.0);
    assert_eq!(
        seen.lock().unwrap().len(),
        count,
        "asked again after a refusal"
    );

    // Another key is another chance.
    app.look(|s| s.online.places = Some(server(friendly).0));
    app.call("online_logs", json!({"action": "set_up", "service": "Club Log", "secret": "cl_right", "fetch_daily": false}));
    app.log_until("Club Log", |s| s["contacts"]["not_there"] == 0);
    assert_eq!(app.field("Q9NEW", "CLUBLOG_QSO_UPLOAD_STATUS"), "Y");
}

#[gpui::test]
fn each_own_callsign_has_its_own_access(cx: &mut TestAppContext) {
    let (places, seen) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.set_text("QRZ API key", "FIRST");
    app.call(
        "log_contact",
        json!({"call": "Q8ONE", "frequency_hz": 14.2e6, "mode": "USB"}),
    );
    app.wait(3.0);
    app.call(
        "own_callsign",
        json!({"action": "add", "callsign": "Q2XYZ"}),
    );
    app.wait(3.0);
    let key = |app: &mut Running| app.look(|s| s.text("QRZ API key").to_string());
    assert_eq!(key(&mut app), "");
    app.set_text("QRZ API key", "SECOND");
    app.wait(3.0);
    app.call(
        "log_contact",
        json!({"call": "Q8TWO", "frequency_hz": 14.2e6, "mode": "USB"}),
    );
    app.call("online_logs", json!({"action": "send", "service": "QRZ"}));
    app.log_until("QRZ", |_| !seen.lock().unwrap().is_empty());
    app.wait(5.0);
    app.call(
        "own_callsign",
        json!({"action": "use", "callsign": "Q1ABC"}),
    );
    app.wait(3.0);
    assert_eq!(key(&mut app), "FIRST");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].1.contains("KEY=SECOND") && seen[0].1.contains("Q8TWO"));

    let wrong = json!({"action": "send", "service": "QRZ", "own_callsign": "Q7AA"});
    assert!(app.try_call("online_logs", wrong).is_err());
    app.call("online_logs", json!({"action": "forget", "service": "QRZ"}));
    assert_eq!(key(&mut app), "");
}

#[gpui::test]
fn keys_stay_on_this_device(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.online(&nowhere());
    app.set_text("eQSL password", "very secret");
    app.set_text("Wavelog API key", "wl-secret");
    app.wait(6.0);
    let told = app.state().to_string() + &app.call("online_logs", json!({})).to_string();
    assert!(
        !told.contains("secret\"") && !told.contains("wl-secret"),
        "{told}"
    );
    let folder = app.home.clone();
    let mut files = vec![folder];
    let mut found = Vec::new();
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(path).unwrap().map(|f| f.unwrap().path()));
        } else if std::fs::read(&path)
            .is_ok_and(|b| String::from_utf8_lossy(&b).contains("very secret"))
        {
            found.push(path);
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("online-logs.json"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&found[0]).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[gpui::test]
fn the_page_shows_every_service(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.online(&nowhere());
        app.call("logbook", json!({"action": "import", "adif": ADIF}));
        for service in online_logs::labels() {
            let set_up = json!({"action": "set_up", "service": service, "secret": "x"});
            app.call("online_logs", set_up);
            app.look(|s| {
                s.set_option(online_logs::WHICH, service);
                s.open_settings(online_logs::PAGE);
            });
            app.wait(0.2);
            assert_eq!(app.look(|s| s.option(online_logs::WHICH)), service);
        }
        for wrong in [
            json!({"action": "set_up", "service": "Nobody"}),
            json!({"action": "sing", "service": "QRZ"}),
            json!({"action": "fetch", "service": "HRDLog"}),
            json!({"secret": "x"}),
            json!({"action": "send", "service": "QRZ", "contact": "none"}),
        ] {
            assert!(
                app.try_call("online_logs", wrong.clone()).is_err(),
                "{wrong}"
            );
        }
    }
}

fn lines(app: &mut Running, service: &str, list: &str) -> Vec<Value> {
    let asked = json!({"action": "list", "service": service, "list": list});
    let answer = app.call("online_logs", asked);
    assert_eq!(answer["count"], answer["lines"].as_array().unwrap().len());
    answer["lines"].as_array().unwrap().clone()
}

#[gpui::test]
fn compares_the_logbook_with_the_service(cx: &mut TestAppContext) {
    let (places, _) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.fill();
    app.set_text("QRZ API key", "ABCD-1234");
    let ask = |action: &str| json!({"action": action, "service": "QRZ"});
    app.call("online_logs", ask("compare"));
    app.log_until("QRZ", |s| s["only_there"] == 1);
    // It is there, so nobody has to send it. That alone confirms nothing.
    assert_eq!(app.field("DL0XYZ", "QRZCOM_QSO_UPLOAD_STATUS"), "Y");
    assert_eq!(app.field("DL0XYZ", "QRZCOM_QSO_DOWNLOAD_STATUS"), "");
    let only = lines(&mut app, "QRZ", "Only there");
    assert_eq!(only[0]["name"], "DL0NOT");
    assert!(only[0]["note"].as_str().unwrap().contains("logbook"));

    let saved = app.call("online_logs", ask("save_fetched"));
    assert!(
        saved["done"]
            .as_str()
            .unwrap()
            .starts_with("2 contacts in ")
    );
    app.call("online_logs", ask("add"));
    assert_eq!(app.field("DL0NOT", "BAND"), "20m");
    assert_eq!(app.field("DL0NOT", "QRZCOM_QSO_UPLOAD_STATUS"), "Y");
    assert_eq!(app.field("DL0NOT", "APP_QRZLOG_LOGID"), "");
    assert!(lines(&mut app, "QRZ", "Only there").is_empty());
    assert!(app.try_call("online_logs", ask("add")).is_err());
    let history = lines(&mut app, "QRZ", "History");
    assert!(
        history.iter().any(|l| l["name"] == "1 contact added"),
        "{history:?}"
    );
    // What was fetched does not go back.
    let open = lines(&mut app, "QRZ", "Not there yet");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["name"], "TA0ABC");
}

#[gpui::test]
fn deletes_at_the_service_what_was_deleted_here(cx: &mut TestAppContext) {
    let (places, seen) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.fill();
    app.set_text("QRZ API key", "ABCD-1234");
    let ask = |action: &str| json!({"action": action, "service": "QRZ"});
    app.call("online_logs", ask("send"));
    app.log_until("QRZ", |s| s["contacts"]["not_there"] == 0);
    assert!(app.try_call("online_logs", ask("delete_there")).is_err());
    for call in ["DL0XYZ", "TA0ABC"] {
        app.look(|s| {
            let id = s
                .contacts
                .iter()
                .find(|c| c.call == call)
                .unwrap()
                .id
                .clone();
            s.delete_contact(&id).unwrap()
        });
        app.wait(3.0);
    }
    // An empty logbook is more likely one that cannot be read, so the last one does not count.
    let gone = lines(&mut app, "QRZ", "Deleted here");
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert_eq!(gone[0]["name"], "DL0XYZ");
    let before = seen.lock().unwrap().len();
    app.wait(20.0);
    assert_eq!(
        seen.lock().unwrap().len(),
        before,
        "deleted without a question"
    );
    app.call("online_logs", ask("delete_there"));
    app.log_until("QRZ", |s| s["deleted_here_but_there"] == 0);
    assert!(
        seen.lock().unwrap()[before..]
            .iter()
            .any(|s| s.1.contains("ACTION=DELETE"))
    );
}

#[gpui::test]
fn refused_contacts_have_a_list(cx: &mut TestAppContext) {
    let (places, _) = server(|_, body| match body.contains("DL0XYZ") {
        true => (
            200,
            "RESULT=FAIL&REASON=Unable to add QSO: wrong station_callsign&COUNT=0".into(),
        ),
        false => friendly("", body),
    });
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.fill();
    app.set_text("QRZ API key", "ABCD-1234");
    app.call("online_logs", json!({"action": "send", "service": "QRZ"}));
    app.log_until("QRZ", |s| {
        s["contacts"]["refused"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
            && s["working"].is_null()
    });
    let refused = lines(&mut app, "QRZ", "Refused");
    assert_eq!((refused.len(), &refused[0]["name"]), (1, &json!("DL0XYZ")));
    assert!(
        refused[0]["note"]
            .as_str()
            .unwrap()
            .contains("wrong station_callsign")
    );

    let file = app.call("online_logs", json!({"action": "save", "service": "QRZ"}));
    let file = file["done"]
        .as_str()
        .unwrap()
        .strip_prefix("1 contact in ")
        .unwrap()
        .to_string();
    assert!(std::fs::read_to_string(file).unwrap().contains("DL0XYZ"));

    let id = &refused[0]["contact"];
    app.call(
        "online_logs",
        json!({"action": "never_send", "service": "QRZ", "contact": id}),
    );
    app.wait(3.0);
    assert_eq!(app.field("DL0XYZ", "QRZCOM_QSO_UPLOAD_STATUS"), "N");
    assert_eq!(app.log("QRZ")["contacts"]["not_there"], 0);
    let again = json!({"action": "send", "service": "QRZ", "contact": id});
    assert!(app.try_call("online_logs", again).is_err());
}

#[gpui::test]
fn shows_the_card_that_came_through_eqsl(cx: &mut TestAppContext) {
    // A picture of one dot.
    let mut png = std::io::Cursor::new(Vec::new());
    let dot = image::RgbImage::from_pixel(1, 1, image::Rgb([200, 0, 0]));
    dot.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let (places, seen) = server_of_bytes(move |path, _| match path.contains("geteqsl") {
        true => (200, b"<IMG SRC=\"/card.png\">".to_vec()),
        false => (200, png.get_ref().clone()),
    });
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    let adif = ADIF.replace("<EOR>", "<EQSL_QSL_RCVD:1>Y<EOR>");
    app.call("logbook", json!({"action": "import", "adif": adif}));
    app.set_text("eQSL password", "x");
    let confirmed = lines(&mut app, "eQSL", "Confirmed");
    assert_eq!(confirmed.len(), 2);
    for _ in 0..2 {
        let ask = json!({"action": "card", "contact": confirmed[0]["contact"]});
        app.call("online_logs", ask);
        let limit = Instant::now() + Duration::from_secs(30);
        while !app.look(|s| s.online_card().is_some_and(|c| c.1.picture.is_some())) {
            assert!(
                Instant::now() < limit,
                "{}",
                app.look(|s| s.online_card().unwrap().1.words.clone())
            );
            std::thread::sleep(Duration::from_millis(10));
            app.wait(1.0);
        }
        app.look(|s| s.close_eqsl_card());
    }
    // The second time it comes from the disk.
    assert_eq!(seen.lock().unwrap().len(), 2);
}

/// Every list of every service, on every device, empty and full.
#[gpui::test]
fn the_screen_shows_every_list(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.online(&nowhere());
        app.call("show", json!({"screen": "Online logs"}));
        for full in [false, true] {
            if full {
                app.call("logbook", json!({"action": "import", "adif": ADIF}));
            }
            for name in online_logs::labels() {
                if full {
                    let set_up = json!({"action": "set_up", "service": name, "secret": "x", "place": "http://127.0.0.1:1"});
                    app.call("online_logs", set_up);
                }
                let service = online_logs::service(name).unwrap();
                app.look(|s| s.choose_online(service));
                for list in lists::of(service) {
                    app.look(|s| s.set_option(lists::LIST, list));
                    app.wait(0.1);
                    assert_eq!(app.look(|s| s.online_list()), list);
                }
            }
        }
    }
}

#[gpui::test]
fn the_overview_follows_the_service_and_never_fetches_on_selection(cx: &mut TestAppContext) {
    let (places, seen) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.call("show", json!({"screen":"Online logs"}));
    let qrz = online_logs::service("QRZ").unwrap();
    app.look(|s| {
        s.choose_online(qrz);
        assert!(!s.has_online_account());
        assert!(s.online_transfers().is_empty());
        s.set_up(online_logs::PAGE, true);
    });
    app.wait(0.2);
    app.set_text("QRZ API key", "ABCD-1234");
    app.wait(3.0);
    app.look(|s| {
        s.set_up(online_logs::PAGE, false);
        assert!(s.has_online_account());
        for list in lists::of(qrz) {
            s.set_option(lists::LIST, list);
            assert!(s.online_transfers().iter().any(|d| d.0 == "Fetch now"));
        }
        s.choose_online(online_logs::service("Club Log").unwrap());
        assert!(!s.has_online_account());
        assert!(s.online_transfers().is_empty());
        assert!(s.last_online_event().is_none());
    });
    app.wait(0.2);
    assert!(seen.lock().unwrap().is_empty());
}

#[gpui::test]
fn many_contacts_go_out_only_after_a_question(cx: &mut TestAppContext) {
    let (places, seen) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    let many: String = (0..1001)
        .map(|i| {
            format!("<CALL:6>Q{i:04}A<QSO_DATE:8>20261220<TIME_ON:4>1200<BAND:2>2m<MODE:2>FM<EOR>")
        })
        .collect();
    app.call(
        "logbook",
        json!({"action": "import", "adif": format!("<EOH>{many}")}),
    );
    app.set_text("Club Log API key", "cl_right");
    app.wait(3.0);
    app.look(|s| s.choose_online(online_logs::service("Club Log").unwrap()));
    app.look(|s| {
        assert_eq!(s.online_deeds(lists::NOT_THERE)[0].0, "Send all");
        s.set_option(lists::LIST, lists::HISTORY);
        let deed = s.online_transfers()[0];
        assert_eq!(deed.0, "Send all");
        deed.1(s);
    });
    app.wait(5.0);
    assert!(seen.lock().unwrap().is_empty());
    let question = lists::Question::Send(online_logs::service("Club Log").unwrap(), "Q1ABC".into());
    app.look(|s| {
        assert_eq!(
            s.online_question(&question).0,
            "Send 1001 contacts to Club Log?"
        )
    });
    app.look(|s| s.answer_online(question.clone())).unwrap();
    app.log_until("Club Log", |s| s["contacts"]["not_there"] == 0);
}

/// The screen, the settings and what the services answer.
#[gpui::test]
fn the_online_logs_speak_other_languages(cx: &mut TestAppContext) {
    let (places, _) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.fill();
    app.set_text("QRZ API key", "ABCD-1234");
    app.call(
        "online_logs",
        json!({"action": "compare", "service": "QRZ"}),
    );
    app.log_until("QRZ", |s| s["only_there"] == 1);
    for (language, sample) in [
        (
            "Deutsch",
            "3 neue Bestätigungen von QRZ, 2 nicht in deinem Logbuch",
        ),
        ("Türkçe", "QRZ: 3 yeni onay, 2 log defterinde yok"),
    ] {
        app.set_text("Language", language);
        app.look(|_| tests::missed());
        for name in online_logs::labels() {
            let service = online_logs::service(name).unwrap();
            app.look(|s| s.choose_online(service));
            app.call("show", json!({"screen": "Online logs", "window": "none"}));
            for list in lists::of(service) {
                app.look(|s| s.set_option(lists::LIST, list));
                app.wait(0.1);
            }
            app.call(
                "show",
                json!({"window": "settings", "page": online_logs::PAGE}),
            );
        }
        let help = online_logs::HELP.iter().chain(online_logs::ABOUT);
        app.look(|_| help.for_each(|h| _ = (words::t(h.0), words::t(h.1))));
        assert_eq!(
            app.look(|_| words::t("3 new confirmations from QRZ, 2 not in your logbook")),
            sample
        );
        for said in [
            "Q9NEW is still there: QRZ does not say why",
            "2 contacts sent to the test account of eQSL",
            "The band is another one, and the time differs by 47 minutes",
            "Delete 12 contacts at Club Log? That cannot be undone.",
            "TQSL has left this contact out and does not say why",
        ] {
            app.look(|_| words::t(said));
        }
        let mut missed = app.look(|_| tests::missed());
        let is_word = |w: &str| w.len() > 3 && w.chars().all(|c| c.is_ascii_lowercase());
        missed.retain(|t| t.split(' ').any(is_word) && !t.contains("example.org"));
        assert!(missed.is_empty(), "{language}: {missed:#?}");
    }
}

#[gpui::test]
fn the_logbook_sends_only_what_is_chosen(cx: &mut TestAppContext) {
    let (places, _) = server(friendly);
    let mut app = Running::start(cx, Device::Computer);
    app.online(&places);
    app.fill();
    app.set_text("QRZ API key", "ABCD-1234");
    app.call("online_logs", json!({}));
    let id = app.look(|s| {
        let at = s.contacts.iter().position(|c| c.call == "DL0XYZ").unwrap();
        s.contact = at;
        s.contacts[at].id.clone()
    });
    assert_eq!(app.look(|s| s.chosen_contacts()), [id]);
    app.look(|s| s.send_chosen());
    app.log_until("QRZ", |s| s["contacts"]["not_there"] == 1);
    app.wait(5.0);
    assert_eq!(app.field("DL0XYZ", "QRZCOM_QSO_UPLOAD_STATUS"), "Y");
    assert_eq!(app.field("TA0ABC", "QRZCOM_QSO_UPLOAD_STATUS"), "");
}

/// Contacts from a file say nothing about the own callsign, which many type in only afterwards.
#[gpui::test]
fn contacts_count_for_a_callsign_that_comes_later(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.online(&nowhere());
    app.fill();
    app.set_text("QRZ API key", "ABCD-1234");
    app.wait(3.0);
    assert_eq!(app.log("QRZ")["contacts"]["not_there"], 2);
    app.set_text("Callsign", "Q2XYZ");
    app.wait(3.0);
    app.call(
        "online_logs",
        json!({"action": "set_up", "service": "QRZ", "secret": "x"}),
    );
    app.wait(3.0);
    let state = app.call("online_logs", json!({}));
    let all = state["set_up"].as_array().unwrap();
    let new = all.iter().find(|a| a["own_callsign"] == "Q2XYZ").unwrap();
    assert_eq!(new["contacts"]["not_there"], 2, "{state:#}");
    // The first picture after a start is right too.
    let mut app = app.start_again(cx);
    let words = app.look(|s| {
        s.choose_online(online_logs::service("QRZ").unwrap());
        s.online_facts()[0].0.clone()
    });
    assert_eq!(words, "2 contacts not there yet");
}
