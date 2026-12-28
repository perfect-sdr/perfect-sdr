// SPDX-License-Identifier: MPL-2.0

//! Every service with a made-up server on this computer. No test reaches a real one.

mod lotw;
mod more;
mod new;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use ureq::Agent;

use super::*;

/// 2026-12-24 21:47 UTC
const NOW: f64 = 1_798_148_820.0;

#[derive(Clone, Default)]
struct Request {
    method: String,
    path: String,
    headers: String,
    body: String,
}

impl Request {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    /// A field of a form or of the address, decoded.
    fn field(&self, name: &str) -> Option<String> {
        let query = self.path.split_once('?').map_or("", |p| p.1);
        let mut parts = query.split('&').chain(self.body.split('&'));
        let text = parts.find_map(|p| p.strip_prefix(&format!("{name}=")))?;
        let mut bytes = Vec::new();
        let mut rest = text.bytes();
        while let Some(b) = rest.next() {
            bytes.push(match b {
                b'%' => {
                    let hex = [rest.next().unwrap(), rest.next().unwrap()];
                    u8::from_str_radix(str::from_utf8(&hex).unwrap(), 16).unwrap()
                }
                b => b,
            });
        }
        Some(String::from_utf8(bytes).unwrap())
    }
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut request = Request::default();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        if line.trim().is_empty() {
            break;
        }
        request.headers += &line;
    }
    let lower = request.headers.to_lowercase();
    let length = lower
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"));
    let mut body = vec![0; length.map_or(0, |l| l.trim().parse().unwrap())];
    reader.read_exact(&mut body).ok()?;
    request.body = String::from_utf8(body).unwrap();
    let mut words = first.split(' ').map(String::from);
    request.method = words.next()?;
    request.path = words.next()?;
    Some(request)
}

type Seen = Arc<Mutex<Vec<Request>>>;

/// A server that answers with a status and a body. It keeps what it was asked.
fn server(answer: impl Fn(&Request, usize) -> (u16, String) + Send + 'static) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let keeps = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let Some(request) = read_request(&stream) else {
                continue;
            };
            let count = keeps.lock().unwrap().len();
            let (status, body) = answer(&request, count);
            keeps.lock().unwrap().push(request);
            let more = match status {
                429 => "Retry-After: 120\r\n",
                301 => "Location: https://example.org/\r\n",
                _ => "",
            };
            let head = format!(
                "HTTP/1.1 {status} X\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), body.as_bytes()].concat());
        }
    });
    (address, seen)
}

/// All services at one address.
fn web(address: &str) -> Web {
    let places = Places::all_at(address);
    let agent = Agent::config_builder().build().into();
    Web::new(&agent, "perfect-sdr/1.2.3", places).in_a_hurry()
}

fn contact(call: &str, time: &str) -> Contact {
    let mut contact = Contact::default();
    for (name, text) in [
        ("CALL", call),
        ("QSO_DATE", "20261224"),
        ("TIME_ON", time),
        ("BAND", "20m"),
        ("FREQ", "14.2"),
        ("MODE", "SSB"),
        ("NAME", "Jürgen"),
        ("COMMENT", "a secret"),
    ] {
        contact.set(name, text);
    }
    contact
}

fn items(calls: &[&str]) -> Vec<Item> {
    let one = |call: &&str| Item {
        id: call.to_lowercase(),
        contact: contact(call, "2147"),
    };
    calls.iter().map(one).collect()
}

fn account() -> Account {
    Account {
        call: "TA0ABC".into(),
        secret: "p&ss wörd".into(),
        ..Default::default()
    }
}

/// For the services with a key instead of a password.
fn with_key() -> Account {
    Account {
        secret: " cl_p&ss ".into(),
        ..account()
    }
}

/// What became of each contact, and why it stopped.
fn send(
    web: &Web,
    service: Service,
    account: &Account,
    items: &[Item],
) -> (Vec<(String, Answer)>, Result<(), Halt>) {
    let mut answers = Vec::new();
    let end = upload(web, service, account, items, &mut |id, answer| {
        answers.push((id.to_string(), answer));
        true
    });
    (answers, end)
}

fn sent(number: &str) -> Answer {
    Answer::Sent(number.into())
}

fn refused(why: &str) -> Answer {
    Answer::Refused(why.into())
}

fn is_stop(end: Result<(), Halt>) -> bool {
    matches!(end, Err(Halt::Stop(_)))
}

/// A contact that was sent and corrected afterwards.
fn corrected(service: Service, number: &str, name: &str, text: &str) -> Item {
    let mut contact = contact("DL0ABC", "2147");
    let before = contact.clone();
    note_sent(service, &mut contact, &before, number, "20261224");
    assert_eq!(state(service, &contact), State::There);
    contact.set(name, text);
    assert_eq!(state(service, &contact), State::Changed);
    Item {
        id: "x".into(),
        contact,
    }
}

#[test]
fn eqsl_finds_the_bad_contact_in_a_group() {
    let (address, seen) = server(|r, _| {
        assert_eq!(
            (r.method.as_str(), r.path.as_str()),
            ("POST", "/qslcard/ImportADIF.cfm")
        );
        let count = r.body.matches("<EOR>").count();
        let body = match r.body.contains("DL0BAD") {
            true => format!(
                "Warning: Y=2026 M=12 D=24 DL0BAD Bad Call<BR>\nResult: {} out of {count} records added<BR>",
                count - 1
            ),
            false => format!("Result: {count} out of {count} records added<BR>"),
        };
        (200, body)
    });
    let account = Account {
        station: "Home".into(),
        ..account()
    };
    let all = items(&["DL0AA", "DL0BAD", "DL0CC", "DL0DD"]);
    let (answers, end) = send(&web(&address), Service::Eqsl, &account, &all);
    assert_eq!(end, Ok(()));
    let find = |id: &str| answers.iter().find(|a| a.0 == id).unwrap().1.clone();
    assert_eq!(answers.len(), 4);
    assert_eq!(find("dl0bad"), refused("Y=2026 M=12 D=24 DL0BAD Bad Call"));
    assert_eq!(find("dl0dd"), sent(""));
    let seen = seen.lock().unwrap();
    assert!(
        seen[0]
            .body
            .contains("name=\"EQSL_USER\"\r\n\r\nTA0ABC\r\n")
    );
    assert!(seen[0].body.contains("p&ss wörd"));
    assert!(seen[0].body.contains("<APP_EQSL_QTH_NICKNAME:4>Home"));
    // What is written about somebody is nothing for others.
    assert!(!seen[0].body.contains("Jürgen") && !seen[0].body.contains("a secret"));
}

#[test]
fn eqsl_fetches_the_inbox() {
    let (address, seen) = server(
        |r, _| match r.path.starts_with("/qslcard/DownloadInBox.cfm") {
            true => {
                let page = "<HTML>Your ADIF log file has been built<BR><A HREF=\"downloadedfiles/a.adi\">.ADI</A>";
                (200, page.into())
            }
            false => {
                assert_eq!(r.path, "/qslcard/downloadedfiles/a.adi");
                let one = "<CALL:6>DL0ABC <QSO_DATE:8>20261224 <TIME_ON:4>2145 <BAND:3>20M <MODE:3>SSB <EOR>";
                (200, format!("x <EOH>{one}"))
            }
        },
    );
    let web = web(&address);
    let found = confirmations(&web, Service::Eqsl, &account(), "202612010000", NOW).unwrap();
    assert_eq!(found.contacts[0].get("CALL"), "DL0ABC");
    assert_eq!(found.next, "202612232147");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].field("Password").as_deref(), Some("p&ss wörd"));
    assert_eq!(seen[0].field("RcvdSince").as_deref(), Some("202612010000"));
}

#[test]
fn eqsl_tells_an_empty_inbox_from_a_wrong_password() {
    let (address, _) = server(|_, count| match count {
        0 => (200, "You have no log entries".into()),
        _ => (
            200,
            "<H3>Error: No such Username/Password found</H3>".into(),
        ),
    });
    let web = web(&address);
    let fetch = || confirmations(&web, Service::Eqsl, &account(), "", NOW);
    assert!(fetch().unwrap().contacts.is_empty());
    assert!(matches!(fetch(), Err(Halt::Stop(_))));
}

#[test]
fn qrz_takes_contacts_one_by_one() {
    let (address, seen) = server(|r, count| {
        assert_eq!(r.path, "/api");
        assert_eq!(r.field("ACTION").as_deref(), Some("INSERT"));
        let body = match count {
            0 => "RESULT=OK&LOGID=77&COUNT=1",
            1 => "RESULT=FAIL&REASON=Unable to add QSO to database: duplicate&EXTENDED=",
            2 => "RESULT=FAIL&REASON=wrong station_callsign for this logbook&EXTENDED=",
            _ => "STATUS=FAIL&RESULT=AUTH&REASON=invalid api key p&ss wörd",
        };
        (200, body.into())
    });
    let all = items(&["DL0AA", "DL0BB", "DL0CC", "DL0DD", "DL0EE"]);
    let (answers, end) = send(&web(&address), Service::Qrz, &account(), &all);
    let answers: Vec<_> = answers.into_iter().map(|a| a.1).collect();
    let wrong = refused("wrong station_callsign for this logbook");
    assert_eq!(answers, [sent("77"), Answer::Known, wrong]);
    let Err(Halt::Stop(why)) = end else { panic!() };
    assert!(!why.contains("p&ss"), "{why}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4, "went on after the key was refused");
    assert!(
        seen[0]
            .headers
            .to_lowercase()
            .contains("user-agent: perfect-sdr/1.2.3")
    );
    assert!(
        seen[0]
            .field("ADIF")
            .unwrap()
            .contains("<STATION_CALLSIGN:6>TA0ABC")
    );
    assert_eq!(seen[0].field("OPTION"), None);
}

#[test]
fn qrz_corrects_what_it_has() {
    let (address, seen) = server(|r, _| match r.field("ACTION").as_deref() {
        Some("INSERT") => (200, "RESULT=REPLACE&LOGID=78".into()),
        _ => (200, "RESULT=OK&COUNT=1".into()),
    });
    let web = web(&address);
    let report = [corrected(Service::Qrz, "77", "RST_RCVD", "57")];
    assert_eq!(send(&web, Service::Qrz, &account(), &report).1, Ok(()));
    assert_eq!(
        seen.lock().unwrap()[0].field("OPTION").as_deref(),
        Some("REPLACE")
    );
    // Under another callsign it is another contact. The wrong one goes.
    let call = [corrected(Service::Qrz, "77", "CALL", "DL0ABD")];
    assert_eq!(send(&web, Service::Qrz, &account(), &call).1, Ok(()));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[1].field("OPTION"), None);
    assert_eq!(seen[2].field("ACTION").as_deref(), Some("DELETE"));
    assert_eq!(seen[2].field("LOGIDS").as_deref(), Some("77"));
}

#[test]
fn qrz_fetches_all_pages() {
    let (address, seen) = server(|r, count| {
        let from: u64 = r
            .field("OPTION")
            .unwrap()
            .split("AFTERLOGID:")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let page = |numbers: std::ops::Range<u64>| -> String {
            let one = |n| {
                format!(
                    "&lt;call:6&gt;DL0ABC&lt;qso_date:8&gt;20261224&lt;time_on:4&gt;{:02}{:02}&lt;band:3&gt;20m\
                 &lt;mode:3&gt;SSB&lt;app_qrzlog_logid:4&gt;{n}&lt;eor&gt;",
                    (n - 1000) / 60,
                    (n - 1000) % 60
                )
            };
            numbers.map(one).collect()
        };
        let body = match (count, from) {
            (0, 0) => format!("RESULT=OK&COUNT=250&ADIF={}", page(1000..1250)),
            (1, 1250) => format!("RESULT=OK&COUNT=3&ADIF={}", page(1250..1253)),
            _ => "RESULT=FAIL&COUNT=0&REASON=nothing found".into(),
        };
        (200, body)
    });
    let web = web(&address);
    let found = confirmations(&web, Service::Qrz, &account(), "2026-12-01", NOW).unwrap();
    assert_eq!(
        (found.contacts.len(), found.next.as_str()),
        (253, "2026-12-23")
    );
    let option = seen.lock().unwrap()[0].field("OPTION").unwrap();
    assert!(option.contains("STATUS:CONFIRMED") && option.contains("MODSINCE:2026-12-01"));
    let none = confirmations(&web, Service::Qrz, &account(), "", NOW).unwrap();
    assert!(none.contacts.is_empty());
}

#[test]
fn club_log_takes_a_hundred_at_once() {
    let (address, seen) = server(|r, _| {
        assert_eq!(
            (r.method.as_str(), r.path.as_str()),
            ("POST", "/api/v1/qso/batch")
        );
        let body = r.json();
        let one = |(i, qso): (usize, &Value)| match qso["adif"].as_str().unwrap() {
            text if text.contains("DL0BAD") => {
                json!({"status": "rejected", "qsoid": null, "message": "Invalid call"})
            }
            text if text.contains("DL0OLD") => {
                json!({"status": "duplicate", "qsoid": 9, "message": "Duplicate"})
            }
            text if text.contains("DL0OFF") => {
                json!({"status": "updated", "qsoid": null, "message": "QSO dropped"})
            }
            _ => json!({"status": "created", "qsoid": 1000 + i, "message": "ok"}),
        };
        let results: Vec<Value> = body["qsos"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(one)
            .collect();
        (200, json!({"results": results}).to_string())
    });
    let mut calls = vec!["DL0AA"; 101];
    (calls[1], calls[2], calls[3]) = ("DL0BAD", "DL0OLD", "DL0OFF");
    let (answers, end) = send(
        &web(&address),
        Service::ClubLog,
        &with_key(),
        &items(&calls),
    );
    assert_eq!((answers.len(), end), (101, Ok(())));
    let first: Vec<_> = answers.into_iter().take(4).map(|a| a.1).collect();
    let expected = [
        sent("1000"),
        refused("Invalid call"),
        sent("9"),
        refused("QSO dropped"),
    ];
    assert_eq!(first, expected);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].json()["qsos"][0]["call"], "TA0ABC");
    // They want to know whose program it is.
    let head = seen[0].headers.to_lowercase();
    assert!(
        head.contains("user-agent: perfect-sdr/1.2.3 (ta0abc)"),
        "{head}"
    );
    assert!(head.contains("authorization: bearer "));
}

#[test]
fn club_log_is_left_alone_after_an_error() {
    let error = |code, words: &str| {
        (
            code,
            json!({"error": {"code": "x", "message": words}}).to_string(),
        )
    };
    for status in [400, 401, 403, 404, 409, 422, 444] {
        let (address, seen) = server(move |_, _| error(status, "No"));
        let calls = vec!["DL0AA"; 250];
        let (answers, end) = send(
            &web(&address),
            Service::ClubLog,
            &with_key(),
            &items(&calls),
        );
        assert!(answers.is_empty());
        let Err(Halt::Stop(why)) = end else {
            panic!("{status} did not stop: {end:?}")
        };
        assert!(why.contains("No"), "{why}");
        assert_eq!(seen.lock().unwrap().len(), 1, "asked again after {status}");
    }
    let wait = |status| {
        let (address, seen) = server(move |_, _| error(status, "Slow down"));
        let end = send(
            &web(&address),
            Service::ClubLog,
            &with_key(),
            &items(&["DL0AA"]),
        )
        .1;
        assert_eq!(seen.lock().unwrap().len(), 1);
        match end {
            Err(Halt::Later(_, wait)) => wait.unwrap().as_secs(),
            end => panic!("{end:?}"),
        }
    };
    assert_eq!(wait(429), 120);
    assert_eq!(wait(500), 900);
}

#[test]
fn club_log_keeps_nothing_with_a_test_key() {
    let (address, _) = server(|_, _| {
        let one =
            json!({"status": "created", "qsoid": null, "test_mode": true, "message": "Test mode"});
        (200, json!({"results": [one]}).to_string())
    });
    let (answers, end) = send(
        &web(&address),
        Service::ClubLog,
        &with_key(),
        &items(&["DL0AA"]),
    );
    assert!(answers.is_empty() && is_stop(end));
}

#[test]
fn club_log_forgets_the_contact_before_the_correction() {
    let (address, seen) = server(|r, _| match r.path.as_str() {
        "/api/v1/qso/batch" => (
            200,
            json!({"results": [{"status": "created", "qsoid": 12, "message": ""}]}).to_string(),
        ),
        _ => (200, "{}".into()),
    });
    let all = [corrected(Service::ClubLog, "11", "TIME_ON", "2140")];
    let (answers, end) = send(&web(&address), Service::ClubLog, &with_key(), &all);
    assert_eq!((answers[0].1.clone(), end), (sent("12"), Ok(())));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[1].path, "/api/v1/qso/deletions");
    assert_eq!(seen[1].json(), json!({"qsoids": [11]}));
}

#[test]
fn club_log_tells_what_is_in_both_logs() {
    let (address, seen) = server(|r, _| {
        let row = |call: &str, mode: Value| json!({"dxcall": call, "datetime": "2026-12-24T21:45:00Z", "band": "20", "mode": mode});
        let body = match r.field("cursor").as_deref() {
            None => json!({"matches": [row("DL0AA", json!("SSB"))], "next_cursor": "a+b"}),
            Some("a+b") => {
                json!({"matches": [row("DL0BB", json!(1)), {"new": true}], "next_cursor": null})
            }
            Some(other) => panic!("{other}"),
        };
        (200, body.to_string())
    });
    let portable = Account {
        call: "TA0ABC/P".into(),
        ..with_key()
    };
    let found = confirmations(
        &web(&address),
        Service::ClubLog,
        &portable,
        "2026-12-01",
        NOW,
    )
    .unwrap();
    assert_eq!(found.contacts.len(), 2);
    let second = &found.contacts[1];
    let read = ["CALL", "BAND", "MODE"].map(|name| second.get(name));
    assert_eq!(read, ["DL0BB", "20m", "CW"]);
    assert_eq!(
        (second.date(), second.time()),
        ("2026-12-24".into(), "21:45".into())
    );
    let seen = seen.lock().unwrap();
    assert!(
        seen[0].path.starts_with("/api/v1/logs/TA0ABC/P/matches?"),
        "{}",
        seen[0].path
    );
    assert_eq!(seen[0].field("since").as_deref(), Some("2026-12-01"));
}

#[test]
fn hrd_log_answers_in_xml() {
    let (address, seen) = server(|_, count| {
        let inside = match count {
            0 => "<insert>1</insert><id>5</id>",
            1 => "<insert>0</insert>",
            2 => "<error>Unable to parse the ADIF</error>",
            _ => "<error>Unknown user</error>",
        };
        let head = "<?xml version=\"1.0\"?><HrdLog xmlns=\"http://xml.hrdlog.com\"><NewEntry>";
        (200, format!("{head}{inside}</NewEntry></HrdLog>"))
    });
    let all = items(&["DL0AA", "DL0BB", "DL0CC", "DL0DD", "DL0EE"]);
    let (answers, end) = send(&web(&address), Service::HrdLog, &account(), &all);
    let answers: Vec<_> = answers.into_iter().map(|a| a.1).collect();
    assert_eq!(
        answers,
        [sent(""), Answer::Known, refused("Unable to parse the ADIF")]
    );
    assert!(is_stop(end));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[0].path, "/NewEntry.aspx");
    assert_eq!(seen[0].field("Callsign").as_deref(), Some("TA0ABC"));
    assert_eq!(seen[0].field("Code").as_deref(), Some("p&ss wörd"));
}

#[test]
fn hrd_log_adds_again_what_somebody_deleted_there() {
    let (address, seen) = server(|_, count| {
        let inside = ["<error>Unable to find QSO</error>", "<insert>1</insert>"][count];
        (
            200,
            format!("<HrdLog><NewEntry>{inside}</NewEntry></HrdLog>"),
        )
    });
    let all = [corrected(Service::HrdLog, "", "CALL", "DL0ABD")];
    let (answers, _) = send(&web(&address), Service::HrdLog, &account(), &all);
    assert_eq!(answers[0].1, sent(""));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].field("Cmd").as_deref(), Some("UPDATE"));
    assert!(seen[0].field("ADIFKey").unwrap().contains("DL0ABC"));
    assert!(seen[0].field("ADIFData").unwrap().contains("DL0ABD"));
    assert_eq!(seen[1].field("Cmd"), None);
}

fn own_server(address: &str) -> Account {
    Account {
        place: format!("{address}/index.php/"),
        station: "3".into(),
        ..account()
    }
}

#[test]
fn wavelog_gets_the_whole_contact() {
    let (address, seen) = server(|r, _| {
        assert_eq!(r.path, "/index.php/api/qso");
        let text = r.json()["string"].as_str().unwrap().to_string();
        let count = text.matches("<EOR>").count();
        let body = match text.contains("DL0OLD") {
            true => {
                json!({"status": "abort", "adif_errors": 1, "messages": ["Date/Time: x Callsign: DL0OLD Duplicate"]})
            }
            false => {
                json!({"status": "created", "adif_count": count, "adif_errors": 0, "messages": [""]})
            }
        };
        (
            if text.contains("DL0OLD") { 400 } else { 201 },
            body.to_string(),
        )
    });
    let all = items(&["DL0AA", "DL0OLD", "DL0CC"]);
    let (answers, end) = send(&web(""), Service::Wavelog, &own_server(&address), &all);
    assert_eq!((answers.len(), end), (3, Ok(())));
    let old = answers.iter().find(|a| a.0 == "dl0old").unwrap();
    assert_eq!(old.1, Answer::Known);
    let first = seen.lock().unwrap()[0].json();
    assert_eq!(first["station_profile_id"], "3");
    assert_eq!(first["key"], "p&ss wörd");
    // It is the person's own server.
    assert!(first["string"].as_str().unwrap().contains("<NAME:6>Jürgen"));
}

#[test]
fn cloudlog_says_created_even_if_it_was_not() {
    let (address, _) = server(|_, _| {
        let messages = ["QSO on 2026-12-24 is a duplicate"];
        (
            201,
            json!({"status": "created", "imported_count": 0, "messages": messages}).to_string(),
        )
    });
    let all = items(&["DL0AA"]);
    let (answers, _) = send(&web(""), Service::Wavelog, &own_server(&address), &all);
    assert_eq!(answers[0].1, Answer::Known);
}

#[test]
fn wavelog_stops_at_a_wrong_key_or_address() {
    for (status, body) in [
        (
            401,
            r#"{"status":"failed","reason":"missing or invalid api key"}"#,
        ),
        (200, r#"{"status":"failed","reason":"wrong station"}"#),
        (200, "<html>Welcome</html>"),
        (301, ""),
    ] {
        let (address, seen) = server(move |_, _| (status, body.into()));
        let account = own_server(&address);
        let (answers, end) = send(
            &web(""),
            Service::Wavelog,
            &account,
            &items(&["DL0AA", "DL0BB"]),
        );
        assert!(answers.is_empty() && is_stop(end), "{status} {body}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}

#[test]
fn wavelog_tells_which_cards_have_come() {
    let (address, seen) = server(|r, _| {
        assert_eq!(r.path, "/index.php/api/get_contacts_adif");
        let one = "<CALL:6>DL0ABC <QSO_DATE:8>20261224 <TIME_ON:4>2147 <BAND:3>20m <MODE:3>SSB <LOTW_QSL_RCVD:1>Y <EOR>";
        (
            200,
            json!({"exported_qsos": 1, "lastfetchedid": 4, "adif": format!("x<EOH>{one}")})
                .to_string(),
        )
    });
    let found = confirmations(&web(""), Service::Wavelog, &own_server(&address), "", NOW).unwrap();
    assert_eq!(found.contacts.len(), 1);
    assert_eq!(
        seen.lock().unwrap()[0].json()["qsl_filter"],
        json!(["lotw", "eqsl", "qsl"])
    );
    let mut mine = contact("DL0ABC", "2147");
    assert!(confirm(
        Service::Wavelog,
        &mut mine,
        &found.contacts[0],
        "20261225"
    ));
    assert_eq!(
        (mine.get("LOTW_QSL_RCVD"), mine.get("EQSL_QSL_RCVD")),
        ("Y", "")
    );
    // The second time it is nothing new.
    assert!(!confirm(
        Service::Wavelog,
        &mut mine,
        &found.contacts[0],
        "20261226"
    ));

    let (address, _) = server(|_, _| (404, "Not found".into()));
    let old = confirmations(&web(""), Service::Wavelog, &own_server(&address), "", NOW);
    assert!(matches!(old, Err(Halt::Stop(why)) if why.contains("too old")));
}

#[test]
fn wavelog_wants_encryption_on_the_internet() {
    let at = |place: &str| {
        let account = Account {
            place: place.into(),
            ..own_server("")
        };
        account.can_send(Service::Wavelog)
    };
    assert_eq!(at("log.example.org"), Ok(()));
    assert_eq!(at("https://log.example.org/wavelog/"), Ok(()));
    assert_eq!(at("http://192.168.1.5:8080"), Ok(()));
    assert!(at("http://log.example.org").is_err());
    assert!(at("").is_err());
}

#[test]
fn ham_qth_takes_contacts_one_by_one() {
    let (address, seen) = server(|r, count| {
        assert_eq!(
            (r.method.as_str(), r.path.as_str()),
            ("POST", "/api/v2/log/qso")
        );
        match count {
            0 => (201, "{}".into()),
            1 => (409, r#"{"title":"Conflict"}"#.into()),
            2 => (
                422,
                r#"{"title":"Unprocessable","detail":"Unknown band"}"#.into(),
            ),
            _ => (429, "{}".into()),
        }
    });
    let all = items(&["DL0AA", "DL0BB", "DL0CC", "DL0DD", "DL0EE"]);
    let (answers, end) = send(&web(&address), Service::HamQth, &with_key(), &all);
    let answers: Vec<_> = answers.into_iter().map(|a| a.1).collect();
    assert_eq!(answers, [sent(""), Answer::Known, refused("Unknown band")]);
    assert!(matches!(end, Err(Halt::Later(_, Some(wait))) if wait.as_secs() == 120));
    let seen = seen.lock().unwrap();
    let first = seen[0].json();
    assert_eq!(
        (&first["callsign"], &first["qso"]["call"]),
        (&json!("TA0ABC"), &json!("DL0AA"))
    );
    assert_eq!(first["qso"]["time_on"], "2147");
    assert!(first["qso"].get("name").is_none());
}

#[test]
fn ham_qth_corrects_or_adds_again() {
    let (address, seen) = server(|r, _| match r.method.as_str() {
        "PUT" => (404, "{}".into()),
        _ => (201, "{}".into()),
    });
    let all = [corrected(Service::HamQth, "", "BAND", "40m")];
    let (answers, _) = send(&web(&address), Service::HamQth, &with_key(), &all);
    assert_eq!(answers[0].1, sent(""));
    let seen = seen.lock().unwrap();
    let change = seen[0].json();
    assert_eq!(
        (&change["original"]["band"], &change["qso"]["band"]),
        (&json!("20m"), &json!("40m"))
    );
    assert_eq!(seen[1].method, "POST");
}

#[test]
fn lotw_tells_what_was_confirmed() {
    let (address, seen) = server(|_, count| match count {
        0 => {
            let head = "ARRL Logbook of the World Status Report\n<PROGRAMID:4>LoTW\n<APP_LoTW_LASTQSL:19>2026-12-24 20:00:01\n<eoh>\n";
            let one = "<CALL:6>DL0ABC\n<BAND:3>20M\n<MODE:3>SSB\n<QSO_DATE:8>20261224\n<TIME_ON:6>215000\n<QSL_RCVD:1>Y\n\
                       <QSLRDATE:8>20261225\n<GRIDSQUARE:6>JO62QM\n<COUNTRY:7>GERMANY\n<eor>\n<APP_LoTW_EOF>";
            (200, format!("{head}{one}"))
        }
        1 => (200, "<HTML>Username/password incorrect</HTML>".into()),
        _ => (503, String::new()),
    });
    let web = web(&address);
    let fetch = |since| confirmations(&web, Service::Lotw, &account(), since, NOW);
    let found = fetch("").unwrap();
    assert_eq!(found.next, "2026-12-24 20:00:01");
    let mut mine = contact("DL0ABC", "2147");
    mine.set("GRIDSQUARE", "JO62");
    let before = mine.clone();
    note_sent(Service::Qrz, &mut mine, &before, "1", "20261224");
    let index_of = mine.clone();
    assert_eq!(
        Index::new([("a", &index_of)]).find(&found.contacts[0]),
        Some("a")
    );
    assert!(confirm(
        Service::Lotw,
        &mut mine,
        &found.contacts[0],
        "20261226"
    ));
    let read = ["LOTW_QSL_RCVD", "LOTW_QSLRDATE", "GRIDSQUARE"].map(|name| mine.get(name));
    assert_eq!(read, ["Y", "20261225", "JO62"]);
    // That it is confirmed is no reason to send it to the others again.
    assert_eq!(state(Service::Qrz, &mine), State::There);
    assert!(matches!(fetch("2026-12-24 20:00:01"), Err(Halt::Stop(_))));
    assert!(matches!(fetch("2026-12-24 20:00:01"), Err(Halt::Later(..))));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].field("qso_qslsince").as_deref(), Some("1945-01-01"));
    assert_eq!(
        seen[1].field("qso_qslsince").as_deref(),
        Some("2026-12-24 20:00:01")
    );
    assert_eq!(seen[0].field("login").as_deref(), Some("TA0ABC"));
}

/// A made-up TQSL that keeps what it is started with and ends as `end` says.
#[cfg(unix)]
struct Tqsl(std::path::PathBuf);

#[cfg(unix)]
impl Tqsl {
    fn new(end: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("tqsl-{}", perfect_sdr_logbook::new_id()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("tqsl");
        let script = format!(
            "#!/bin/sh\ncd \"$(dirname \"$0\")\"\nprintf '%s\\n' \"$@\" >> words\nfor f; do :; done\ncat \"$f\" >> log\n{end}\n"
        );
        // Another program writes it. A test beside this one that starts something meanwhile would keep a file of this
        // program open, and what is open for writing cannot be started.
        let mut writer = std::process::Command::new("sh")
            .args(["-c", "cat > \"$0\""])
            .arg(&path)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut writer.stdin.take().unwrap(), script.as_bytes()).unwrap();
        assert!(writer.wait().unwrap().success());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self(folder)
    }

    fn account(&self) -> Account {
        Account {
            place: self.0.join("tqsl").display().to_string(),
            station: "On the hill".into(),
            ..account()
        }
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap()
    }
}

#[cfg(unix)]
impl Drop for Tqsl {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn lotw_is_sent_by_tqsl() {
    let tqsl = Tqsl::new("echo '1:00: Final Status: Success (0)' >&2");
    let (answers, end) = send(
        &web(""),
        Service::Lotw,
        &tqsl.account(),
        &items(&["DL0AA", "DL0BB"]),
    );
    assert_eq!(end, Ok(()));
    assert_eq!(
        answers,
        [("dl0aa".into(), sent("")), ("dl0bb".into(), sent(""))]
    );
    let words = tqsl.read("words");
    let words: Vec<_> = words.lines().collect();
    assert_eq!(
        words[..7],
        ["-d", "-a", "compliant", "-x", "-l", "On the hill", "-u"]
    );
    assert!(!std::path::Path::new(words[7]).exists(), "the file stayed");
    assert!(tqsl.read("log").contains("<CALL:5>DL0BB"));
}

#[cfg(unix)]
#[test]
fn lotw_tells_how_tqsl_ended() {
    let end = |code: i32| {
        let tqsl = Tqsl::new(&format!(
            "echo 'Final Status: words ({code})' >&2; exit {code}"
        ));
        let (answers, end) = send(&web(""), Service::Lotw, &tqsl.account(), &items(&["DL0AA"]));
        (answers.first().map(|a| a.1.clone()), end)
    };
    // It was left out, and nothing says that it is there.
    let left_out = refused("TQSL has left this contact out and does not say why");
    assert_eq!(end(8), (Some(left_out), Ok(())));
    for code in [3, 11, 13] {
        assert!(matches!(end(code), (None, Err(Halt::Later(..)))), "{code}");
    }
    for code in [1, 2, 5, 10] {
        assert!(is_stop(end(code).1), "{code}");
    }
}

#[cfg(unix)]
#[test]
fn lotw_names_the_contact_without_a_certificate() {
    // It leaves out DL0OLD for its date.
    let tqsl = Tqsl::new(
        "if grep -q DL0OLD \"$f\"; then echo '1 QSO is outside the date range of the certificate' >&2\n\
         echo 'Final Status: Some QSOs were not processed (9)' >&2; exit 9; fi\n\
         echo 'Final Status: Success (0)' >&2",
    );
    let all = items(&["DL0AA", "DL0OLD", "DL0CC", "DL0DD"]);
    let (answers, end) = send(&web(""), Service::Lotw, &tqsl.account(), &all);
    assert_eq!((answers.len(), end), (4, Ok(())));
    let bad: Vec<_> = answers
        .iter()
        .filter(|a| matches!(a.1, Answer::Refused(_)))
        .collect();
    assert_eq!((bad.len(), bad[0].0.as_str()), (1, "dl0old"));
}

#[test]
fn contacts_with_something_missing_are_not_sent() {
    let (address, seen) = server(|_, _| (201, "{}".into()));
    let mut all = items(&["DL0AA", "DL0BB", "DL0CC"]);
    all[0].contact.set("BAND", "");
    all[0].contact.set("FREQ", "");
    all[1].contact.set("MODE", "");
    let (answers, end) = send(&web(&address), Service::HamQth, &with_key(), &all);
    assert_eq!(end, Ok(()));
    assert_eq!(answers[0].1, refused("The band you sent on is missing"));
    assert_eq!(answers[1].1, refused("The mode is missing"));
    assert_eq!(answers[2].1, sent(""));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn without_a_connection_everything_waits() {
    // Nobody is there any more.
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let address = format!("http://{free}");
    for service in Service::ALL {
        if service == Service::Lotw {
            continue;
        }
        let account = Account {
            secret: "p&ss".into(),
            ..own_server(&address)
        };
        let (answers, end) = send(&web(&address), service, &account, &items(&["DL0AA"]));
        assert!(answers.is_empty());
        let Err(Halt::Later(why, None)) = end else {
            panic!("{service:?} {end:?}")
        };
        assert!(
            why.contains(service.label()) && !why.contains("p&ss"),
            "{why}"
        );
    }
}

#[test]
fn nothing_is_asked_without_an_account() {
    let (address, seen) = server(|_, _| (200, String::new()));
    let web = web(&address);
    for service in Service::ALL {
        for account in [
            Account::default(),
            Account {
                secret: String::new(),
                ..account()
            },
        ] {
            assert!(is_stop(send(&web, service, &account, &items(&["DL0AA"])).1));
            assert!(confirmations(&web, service, &account, "", NOW).is_err());
        }
        // The callsign becomes a part of an address.
        let odd = Account {
            call: "TA0ABC/../x?".into(),
            ..own_server(&address)
        };
        assert!(is_stop(send(&web, service, &odd, &items(&["DL0AA"])).1));
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn a_contact_corrected_while_it_was_sent_is_sent_again() {
    let sent = contact("DL0ABC", "2147");
    let mut now = sent.clone();
    now.set("RST_SENT", "55");
    note_sent(Service::Wavelog, &mut now, &sent, "", "20261224");
    assert_eq!(state(Service::Wavelog, &now), State::Changed);
    // What only matters to the person does not count.
    let mut now = sent.clone();
    note_sent(Service::Wavelog, &mut now, &sent, "", "20261224");
    now.set("COMMENT", "nice");
    assert_eq!(state(Service::Wavelog, &now), State::There);
    // Another program has sent it.
    now.set("QRZCOM_QSO_UPLOAD_STATUS", "Y");
    assert_eq!(state(Service::Qrz, &now), State::There);
    now.set("QRZCOM_QSO_UPLOAD_STATUS", "N");
    assert_eq!(state(Service::Qrz, &now), State::Unwanted);
    now.set("LOTW_QSL_SENT", "N");
    assert_eq!(state(Service::Lotw, &now), State::Missing);
}
