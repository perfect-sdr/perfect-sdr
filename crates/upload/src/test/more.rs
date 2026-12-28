// SPDX-License-Identifier: MPL-2.0

//! Deleting, whole logs, on the air, cards and test accounts.

use super::*;

/// What became of each contact that was to be deleted, and why it stopped.
fn delete(
    web: &Web,
    service: Service,
    account: &Account,
    items: &[Item],
) -> (Vec<Answer>, Result<(), Halt>) {
    let mut answers = Vec::new();
    let end = remove(web, service, account, items, &mut |_, answer| {
        answers.push(answer);
        true
    });
    (answers, end)
}

/// A contact that a service has, with the number it has given it.
fn there(service: Service, call: &str, number: &str) -> Item {
    let mut contact = contact(call, "2147");
    let before = contact.clone();
    note_sent(service, &mut contact, &before, number, "20261224");
    let id = call.to_lowercase();
    Item { id, contact }
}

fn trying() -> Account {
    Account {
        test: true,
        station: "Home".into(),
        ..account()
    }
}

fn station() -> OnAir {
    OnAir {
        hz: 14_074_000.0,
        mode: "FT8".into(),
        radio: "Größe & 1".into(),
    }
}

#[test]
fn qrz_deletes_by_number() {
    let (address, seen) = server(|r, _| {
        assert_eq!(r.field("ACTION").as_deref(), Some("DELETE"));
        let body = match r.field("LOGIDS").as_deref() {
            Some("1") => "RESULT=OK&COUNT=1",
            Some("2") => "RESULT=PARTIAL&LOGIDS=2&COUNT=0",
            Some("3") => "RESULT=FAIL&COUNT=0",
            Some("4") => "RESULT=FAIL&REASON=this book is locked",
            _ => "RESULT=AUTH&REASON=invalid api key",
        };
        (200, body.into())
    });
    let all = ["1", "2", "3", "4", "5", "6"].map(|n| there(Service::Qrz, "DL0ABC", n));
    let (answers, end) = delete(&web(&address), Service::Qrz, &account(), &all);
    let expected = [
        sent(""),
        Answer::Known,
        Answer::Known,
        refused("this book is locked"),
    ];
    assert_eq!(answers, expected);
    assert!(is_stop(end));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 5, "went on after the key was refused");
    assert_eq!(seen[0].field("KEY").as_deref(), Some("p&ss wörd"));
}

#[test]
fn qrz_looks_up_a_number_that_is_not_known() {
    let (address, seen) = server(|r, _| {
        let one = |time: &str, band: &str, number: u32| {
            format!(
                "&lt;call:8&gt;DL0ABC/P&lt;qso_date:8&gt;20261224&lt;time_on:4&gt;{time}&lt;band:3&gt;{band}\
                 &lt;mode:3&gt;SSB&lt;app_qrzlog_logid:1&gt;{number}&lt;eor&gt;"
            )
        };
        let found = [
            one("2147", "40m", 6),
            one("2147", "20m", 7),
            one("2148", "20m", 8),
        ];
        let body = match r.field("ACTION").as_deref() {
            Some("FETCH") => format!("RESULT=OK&COUNT=3&ADIF={}", found.concat()),
            _ => "RESULT=OK&COUNT=1".into(),
        };
        (200, body)
    });
    let web = web(&address);
    let here = there(Service::Qrz, "DL0ABC/P", "");
    let gone = Item {
        contact: contact("DL0ABC/P", "2149"),
        id: "gone".into(),
    };
    let (answers, end) = delete(&web, Service::Qrz, &account(), &[here, gone]);
    assert_eq!((answers, end), (vec![sent(""), Answer::Known], Ok(())));
    let seen = seen.lock().unwrap();
    let option = seen[0].field("OPTION").unwrap();
    assert!(option.starts_with("CALL:DL0ABC/P,"), "{option}");
    assert_eq!(seen[1].field("LOGIDS").as_deref(), Some("7"));
    assert_eq!(seen.len(), 3, "deleted another contact");
}

#[test]
fn qrz_gives_the_whole_log() {
    let (address, seen) = server(|r, count| {
        let one = |n: usize| {
            format!(
                "&lt;call:6&gt;DL0ABC&lt;qso_date:8&gt;20261224&lt;time_on:4&gt;{:02}{:02}\
                 &lt;band:3&gt;20m&lt;mode:3&gt;SSB&lt;comment:5&gt;a &amp; b&lt;app_qrzlog_logid:4&gt;{}&lt;eor&gt;",
                n / 60,
                n % 60,
                1000 + n
            )
        };
        assert_eq!(r.field("ACTION").as_deref(), Some("FETCH"));
        let body = match count {
            0 => (0..250).map(one).collect::<String>(),
            1 => one(250),
            _ => return (200, "RESULT=FAIL&REASON=the book is locked".into()),
        };
        (200, format!("RESULT=OK&ADIF={body}"))
    });
    let web = web(&address);
    let found = whole_log(&web, Service::Qrz, &account(), NOW).unwrap();
    assert_eq!(found.len(), 251);
    assert_eq!(found[0].get("COMMENT"), "a & b");
    // A log that cannot be read is not an empty one.
    let locked = whole_log(&web, Service::Qrz, &account(), NOW);
    assert!(matches!(locked, Err(Halt::Later(why, _)) if why.contains("locked")));
    let seen = seen.lock().unwrap();
    let options = [0, 1].map(|n: usize| seen[n].field("OPTION").unwrap());
    assert_eq!(options, ["MAX:250,AFTERLOGID:0", "MAX:250,AFTERLOGID:1250"]);
}

#[test]
fn club_log_deletes_a_hundred_at_once() {
    let (address, seen) = server(|r, _| {
        let body = match r.path.split('?').next().unwrap() {
            "/api/v1/qso/deletions" => {
                let one = |id: &Value| {
                    let status = if *id == 5 { "not_found" } else { "deleted" };
                    json!({"qsoid": id, "status": status})
                };
                let body = r.json();
                let all: Vec<Value> = body["qsoids"].as_array().unwrap().iter().map(one).collect();
                json!({"results": all})
            }
            // What was sent without getting a number.
            "/api/v1/logs/TA0ABC/P/qsos" => match r.field("dxcall").as_deref() {
                Some("DL0ONE") => json!({"qsos": [{"qsoid": 77}]}),
                Some("DL0TWO") => json!({"qsos": [{"qsoid": 1}, {"qsoid": 2}]}),
                _ => json!({"qsos": []}),
            },
            other => panic!("{other}"),
        };
        (200, body.to_string())
    });
    let mut all: Vec<Item> = (1..=99)
        .map(|n| there(Service::ClubLog, "DL0ABC", &n.to_string()))
        .collect();
    for call in ["DL0ONE", "DL0TWO", "DL0NIL"] {
        all.push(there(Service::ClubLog, call, ""));
    }
    let portable = Account {
        call: "TA0ABC/P".into(),
        user: "TA0ABC".into(),
        ..with_key()
    };
    let (answers, end) = delete(&web(&address), Service::ClubLog, &portable, &all);
    assert_eq!((answers.len(), end), (102, Ok(())));
    let count = |answer: Answer| answers.iter().filter(|a| **a == answer).count();
    assert_eq!((count(sent("")), count(Answer::Known)), (99, 2));
    let seen = seen.lock().unwrap();
    let find = seen.iter().find(|r| r.method == "GET").unwrap();
    let field = |name| find.field(name).unwrap();
    assert_eq!(field("from"), "2026-12-24T21:47:00Z");
    assert_eq!(field("to"), "2026-12-24T21:47:59Z");
    assert_eq!(field("band"), "20m");
    let deleted = seen.iter().find(|r| r.method == "POST").unwrap().json();
    assert_eq!(deleted["qsoids"].as_array().unwrap().len(), 100);
    assert_eq!(deleted["qsoids"][99], 77);
    // The account can belong to another callsign than the log.
    let head = seen[0].headers.to_lowercase();
    assert!(head.contains("perfect-sdr/1.2.3 (ta0abc)\r\n"), "{head}");
}

#[test]
fn club_log_deletes_nothing_more_after_an_error() {
    let all: Vec<Item> = (1..=250)
        .map(|n| there(Service::ClubLog, "DL0ABC", &n.to_string()))
        .collect();
    for status in [401, 403, 422, 444] {
        let (address, seen) = server(move |_, _| (status, String::new()));
        let (answers, end) = delete(&web(&address), Service::ClubLog, &with_key(), &all);
        assert!(answers.is_empty() && is_stop(end));
        assert_eq!(seen.lock().unwrap().len(), 1, "asked again after {status}");
    }
    // A key for tests says deleted, and keeps the contact.
    let (address, _) = server(|_, _| {
        let one = json!({"qsoid": 1, "status": "deleted", "test_mode": true});
        (200, json!({"results": [one]}).to_string())
    });
    let (answers, end) = delete(&web(&address), Service::ClubLog, &with_key(), &all[..1]);
    assert!(answers.is_empty() && is_stop(end));
}

#[test]
fn hrd_log_deletes_what_it_was_sent() {
    let (address, seen) = server(|_, count| {
        let inside = match count {
            0 => "<delete>1</delete>",
            1 => "<error>Unable to find QSO</error>",
            2 => "<error>Not today</error>",
            _ => "<error>Unknown user</error>",
        };
        (
            200,
            format!("<HrdLog><NewEntry>{inside}</NewEntry></HrdLog>"),
        )
    });
    // It still has the contact as it was before.
    let first = corrected(Service::HrdLog, "", "CALL", "DL0ABD");
    let other = || there(Service::HrdLog, "DL0AA", "");
    let all = [first, other(), other(), other(), other()];
    let (answers, end) = delete(&web(&address), Service::HrdLog, &account(), &all);
    assert_eq!(answers, [sent(""), Answer::Known, refused("Not today")]);
    assert!(is_stop(end));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[0].field("Cmd").as_deref(), Some("DELETE"));
    let key = seen[0].field("ADIFKey").unwrap();
    assert!(key.contains("<CALL:6>DL0ABC") && key.contains("<TIME_ON:4>2147"));
    // Nothing private, not even to delete.
    let key = seen[1].field("ADIFKey").unwrap();
    assert!(!key.contains("COMMENT") && !key.contains("Jürgen"), "{key}");
}

#[test]
fn hrd_log_shows_who_is_on_the_air() {
    let (address, seen) = server(|_, count| {
        let inside = match count {
            0 | 1 => "<insert>OK</insert>",
            2 => "<error>Busy</error>",
            _ => "<error>Unknown user</error>",
        };
        (200, format!("<HrdLog><OnAir>{inside}</OnAir></HrdLog>"))
    });
    let web = web(&address);
    let tell = |account: &Account| on_air(&web, Service::HrdLog, account, &station());
    let portable = Account {
        call: "TA0ABC/P".into(),
        user: "TA0ABC".into(),
        ..account()
    };
    assert_eq!(tell(&portable), Ok(()));
    assert_eq!(tell(&trying()), Ok(()));
    assert!(matches!(tell(&portable), Err(Halt::Later(..))));
    assert!(is_stop(tell(&portable)));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].path, "/OnAir.aspx");
    let field = |name| seen[0].field(name).unwrap();
    assert_eq!(field("Frequency"), "14074000");
    assert_eq!(
        (field("Mode"), field("Radio")),
        ("FT8".into(), "Größe & 1".into())
    );
    assert_eq!(
        (field("Callsign"), field("Station")),
        ("TA0ABC".into(), "TA0ABC/P".into())
    );
    assert_eq!(seen[1].field("Callsign").as_deref(), Some("TEST"));
    assert_eq!(seen[1].field("Station"), None);
}

#[test]
fn test_accounts_never_see_the_own_password() {
    let (address, seen) = server(|r, _| match r.path.as_str() {
        "/NewEntry.aspx" => (200, "<HrdLog><insert>1</insert></HrdLog>".into()),
        "/qslcard/ImportADIF.cfm" => (200, "Result: 1 out of 1 records added<BR>".into()),
        _ => (200, "You have no log entries".into()),
    });
    let web = web(&address);
    for service in [Service::Eqsl, Service::HrdLog] {
        let (answers, end) = send(&web, service, &trying(), &items(&["DL0AA"]));
        assert_eq!((answers[0].1.clone(), end), (sent(""), Ok(())));
    }
    confirmations(&web, Service::Eqsl, &trying(), "", NOW).unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen[0].body.contains("\r\n\r\nTEST-SWL\r\n"));
    assert!(seen[0].body.contains("\r\n\r\nTestpswd1\r\n"));
    assert_eq!(seen[1].field("Callsign").as_deref(), Some("TEST"));
    assert_eq!(seen[1].field("Code").as_deref(), Some("0000000000"));
    assert_eq!(seen[2].field("UserName").as_deref(), Some("TEST-SWL"));
    for request in seen.iter() {
        let all = format!("{}{}", request.path, request.body);
        assert!(!all.contains("p&ss") && !all.contains("p%26ss"));
        assert!(!all.contains("Home"), "it has no such place");
    }
}

#[test]
fn eqsl_cards_say_something() {
    let (address, seen) = server(|_, _| (200, "Result: 2 out of 2 records added<BR>".into()));
    let mut all = items(&["DL0AA", "DL0BB"]);
    all[1].contact.set("QSLMSG", "Hello again");
    let account = Account {
        message: " 73 & grüße ".into(),
        secret: format!("{}&?<ü>", "long".repeat(50)),
        ..account()
    };
    let (_, end) = send(&web(&address), Service::Eqsl, &account, &all);
    assert_eq!(end, Ok(()));
    let body = &seen.lock().unwrap()[0].body;
    assert_eq!(body.matches("<QSLMSG:10>73 & grüße").count(), 1);
    assert_eq!(body.matches("<QSLMSG:11>Hello again").count(), 1);
    assert!(body.contains(&account.secret));
}

#[test]
fn eqsl_shows_the_card() {
    let (address, seen) = server(|r, count| match (r.path.as_str(), count) {
        ("/qslcard/GeteQSL.cfm", 0) => (200, "Error: I cannot find that log entry<BR>".into()),
        ("/qslcard/GeteQSL.cfm", _) => {
            let page =
                "<!-- x --><CENTER><IMG SRC=\"/CFFileServlet/_cf_image/1.GIF\" alt=\"\"></CENTER>";
            (200, page.into())
        }
        ("/CFFileServlet/_cf_image/1.GIF", _) => (200, "GIF89a card".into()),
        other => panic!("{other:?}"),
    });
    let mut contact = contact("DL0ABC/P", "214730");
    contact.set("MODE", "MFSK");
    contact.set("SUBMODE", "FT4");
    let card = card_picture(&web(&address), &account(), &contact).unwrap();
    assert_eq!(card, b"GIF89a card");
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen[0].path, "/qslcard/GeteQSL.cfm",
        "the password is in the address"
    );
    let names = [
        "Username",
        "Password",
        "CallsignFrom",
        "QSOBand",
        "QSOMode",
        "QSOYear",
        "QSOMonth",
        "QSODay",
        "QSOHour",
        "QSOMinute",
    ];
    let expected = [
        "TA0ABC",
        "p&ss wörd",
        "DL0ABC/P",
        "20m",
        "FT4",
        "2026",
        "12",
        "24",
        "21",
        "47",
    ];
    assert_eq!(names.map(|n| seen[0].field(n).unwrap()), expected);
    assert_eq!(seen[1].field("QSOMode").as_deref(), Some("MFSK"));
}

#[test]
fn eqsl_says_why_there_is_no_card() {
    let ask = |page: &'static str, file: String| {
        let (address, seen) = server(move |r, _| match r.path.contains("GeteQSL") {
            true => (200, page.into()),
            false => (200, file.clone()),
        });
        let end = card_picture(&web(&address), &account(), &contact("DL0ABC", "2147"));
        let count = seen.lock().unwrap().len();
        (end.unwrap_err(), count)
    };
    let none = || String::new();
    let (end, count) = ask("Error: I cannot find that log entry", none());
    assert_eq!(count, 1);
    assert!(matches!(end, Halt::Stop(why) if why.contains("no card")));
    let wrong = "Error: No match on Username/Password for that QSO Date/Time<BR>";
    assert!(matches!(ask(wrong, none()).0, Halt::Stop(why) if why.contains("No match")));
    // Never to another server.
    let (end, count) = ask("<IMG SRC=\"https://example.org/a.png\">", none());
    assert!(matches!(end, Halt::Later(..)) && count == 1);
    let link = "<IMG SRC=\"a.png\">";
    let (end, _) = ask(link, "<html>Welcome</html>".into());
    assert!(matches!(end, Halt::Stop(why) if why.contains("no picture")));
    let (end, _) = ask(link, format!("GIF89a{}", "x".repeat(21 << 20)));
    assert!(matches!(end, Halt::Stop(why) if why.contains("more than")));
}

#[test]
fn ham_qth_deletes_by_what_it_knows() {
    let (address, seen) = server(|r, count| {
        assert_eq!((r.method.as_str(), r.body.as_str()), ("DELETE", ""));
        match count {
            0 => (204, String::new()),
            1 => (404, "{}".into()),
            2 => (422, r#"{"detail":"Unknown band"}"#.into()),
            _ => (403, r#"{"detail":"Not yours"}"#.into()),
        }
    });
    let mut first = corrected(Service::HamQth, "", "BAND", "40m");
    first.contact.set("CALL", "DL0ABD");
    // One that another program has sent, without a band.
    let mut second = contact("DL0ÄÖ&", "214730");
    second.set("BAND", "");
    second.set("MODE", "LSB");
    let id = String::new();
    let second = Item {
        id,
        contact: second,
    };
    let other = || there(Service::HamQth, "DL0AA", "");
    let all = [first, second, other(), other(), other()];
    let (answers, end) = delete(&web(&address), Service::HamQth, &with_key(), &all);
    assert_eq!(answers, [sent(""), Answer::Known, refused("Unknown band")]);
    assert!(matches!(end, Err(Halt::Stop(why)) if why.contains("Not yours")));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(
        seen[0].path,
        "/api/v2/log/qso?callsign=TA0ABC&call=DL0ABC&qso_date=20261224&time_on=2147&band=20m&mode=SSB"
    );
    let fields = ["call", "time_on", "band", "mode"].map(|n| seen[1].field(n).unwrap());
    assert_eq!(fields, ["DL0ÄÖ&", "2147", "20m", "SSB"]);
}

#[test]
fn ham_qth_shows_who_is_on_the_air() {
    let (address, seen) = server(|_, count| match count {
        0 => (200, r#"{"stored":true,"reason":null}"#.into()),
        1 => (200, r#"{"stored":false,"reason":"disabled"}"#.into()),
        2 => (422, r#"{"detail":"Outside of the bands"}"#.into()),
        _ => (401, "{}".into()),
    });
    let web = web(&address);
    let tell = || on_air(&web, Service::HamQth, &with_key(), &station());
    assert_eq!(tell(), Ok(()));
    assert!(matches!(tell(), Err(Halt::Stop(why)) if why.contains("Rig status")));
    assert!(matches!(tell(), Err(Halt::Later(_, Some(wait))) if wait.as_secs() == 30));
    assert!(is_stop(tell()));
    let seen = seen.lock().unwrap();
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("POST", "/api/v2/rig")
    );
    let expected = json!({"freq": 14074.0, "mode": "FT8", "callsign": "TA0ABC"});
    assert_eq!(seen[0].json(), expected);
}

#[test]
fn wavelog_knows_what_the_radio_does() {
    let (address, seen) = server(|_, count| match count {
        0 => (200, r#"{"status":"success"}"#.into()),
        1 => {
            let why = "API key does not have write permissions";
            (403, json!({"status": "failed", "reason": why}).to_string())
        }
        _ => (200, "<html>Welcome</html>".into()),
    });
    let web = web("");
    let tell = || on_air(&web, Service::Wavelog, &own_server(&address), &station());
    assert_eq!(tell(), Ok(()));
    assert!(matches!(tell(), Err(Halt::Stop(why)) if why.contains("write permissions")));
    assert!(is_stop(tell()));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].path, "/index.php/api/radio");
    let expected =
        json!({"key": "p&ss wörd", "radio": "Größe & 1", "frequency": 14_074_000, "mode": "FT8"});
    assert_eq!(seen[0].json(), expected);
}

#[test]
fn wavelog_gives_the_whole_log() {
    let one = |call: &str| {
        format!(
            "x<EOH><CALL:5>{call} <QSO_DATE:8>20261224 <TIME_ON:4>2147 <BAND:3>20m <MODE:3>SSB <EOR>"
        )
    };
    let (address, seen) = server(move |r, _| {
        let (count, last, adif) = match r.json()["fetchfromid"].as_u64() {
            Some(0) => (20_000, 70_000, one("DL0AA")),
            Some(70_000) => (1, 70_001, one("DL0BB")),
            other => panic!("{other:?}"),
        };
        (
            200,
            json!({"exported_qsos": count, "lastfetchedid": last, "adif": adif}).to_string(),
        )
    });
    let found = whole_log(&web(""), Service::Wavelog, &own_server(&address), NOW).unwrap();
    let calls: Vec<_> = found.iter().map(|c| c.get("CALL")).collect();
    assert_eq!(calls, ["DL0AA", "DL0BB"]);
    let first = seen.lock().unwrap()[0].json();
    assert_eq!(first["station_id"], "3");
    assert!(first.get("qsl_filter").is_none());
    let (address, _) = server(|_, _| (404, "Not found".into()));
    let old = whole_log(&web(""), Service::Wavelog, &own_server(&address), NOW);
    assert!(matches!(old, Err(Halt::Stop(why)) if why.contains("give its contacts back")));
}

#[test]
fn nothing_goes_on_when_told_to_stop() {
    let (address, seen) = server(|r, _| match r.method.as_str() {
        "DELETE" => (204, String::new()),
        _ => (200, "RESULT=OK".into()),
    });
    for service in [Service::Qrz, Service::HamQth] {
        let all = [there(service, "DL0AA", "1"), there(service, "DL0BB", "2")];
        let end = remove(&web(&address), service, &with_key(), &all, &mut |_, _| {
            false
        });
        assert_eq!(end, Ok(()));
    }
    assert_eq!(seen.lock().unwrap().len(), 2);
}
