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
use crate::online_logs;

/// What the server was asked: the path and the body.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn server(answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static) -> (Places, Seen) {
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
            let _ = write!(stream, "{head}Connection: close\r\n\r\n{text}");
        }
    });
    (at(&address), seen)
}

fn at(address: &str) -> Places {
    Places {
        lotw: address.into(),
        eqsl: address.into(),
        qrz: address.into(),
        club_log: address.into(),
        hrd_log: address.into(),
        ham_qth: address.into(),
    }
}

/// Nobody is there.
fn nowhere() -> Places {
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    at(&format!("http://{free}"))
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
