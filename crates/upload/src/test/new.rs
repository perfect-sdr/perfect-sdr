// SPDX-License-Identifier: MPL-2.0

//! QRZCQ.

use super::*;

const QUEUED: &str = r#"{"status":"OK","message":"DATA_QUEUED","cpu":0.003}"#;

fn key() -> Account {
    Account {
        user: "ta0xyz".into(),
        ..with_key()
    }
}

#[test]
fn qrzcq_takes_all_contacts_at_once() {
    let (address, seen) = server(|_, _| (200, QUEUED.into()));
    let all = items(&["DL0AA", "DL0BB"]);
    let (answers, end) = send(&web(&address), Service::Qrzcq, &key(), &all);
    assert_eq!(end, Ok(()));
    assert_eq!(
        answers,
        [("dl0aa".into(), sent("")), ("dl0bb".into(), sent(""))]
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("POST", "/api/logupload")
    );
    let headers = seen[0].headers.to_lowercase();
    assert!(headers.contains("content-type: application/json"));
    assert!(headers.contains("user-agent: perfect-sdr/1.2.3"));
    let body = seen[0].json();
    assert_eq!(body["auth"], json!({"call": "TA0XYZ", "key": "cl_p&ss"}));
    let adif = body["data"]["adif"].as_str().unwrap();
    assert!(adif.contains("<EOH>") && adif.matches("<EOR>").count() == 2);
    assert!(adif.contains("<STATION_CALLSIGN:6>TA0ABC"));
    // What is written about somebody is nothing for others.
    assert!(!adif.contains("Jürgen") && !adif.contains("a secret"));
}

#[test]
fn qrzcq_uses_the_callsign_without_a_user_name() {
    let (address, seen) = server(|_, _| (200, QUEUED.into()));
    let all = items(&["DL0AA"]);
    let end = send(&web(&address), Service::Qrzcq, &with_key(), &all).1;
    assert_eq!(end, Ok(()));
    assert_eq!(seen.lock().unwrap()[0].json()["auth"]["call"], "TA0ABC");
}

#[test]
fn qrzcq_stops_after_an_error() {
    let (address, seen) = server(|_, count| match count {
        0 => (200, r#"{"status":"ERROR","message":"NO cl_p&ss"}"#.into()),
        1 => (200, r#"{"status":"ERROR"}"#.into()),
        2 => (403, r#"{"status":"ERROR","message":"NO"}"#.into()),
        3 => (200, "<html>".into()),
        4 => (429, String::new()),
        _ => (500, String::new()),
    });
    let web = web(&address);
    let all = items(&["DL0AA", "DL0BB"]);
    let end = || {
        let (answers, end) = send(&web, Service::Qrzcq, &key(), &all);
        assert!(answers.is_empty(), "{answers:?}");
        end.unwrap_err()
    };
    let stop = |why: &str| Halt::Stop(why.into());
    assert_eq!(end(), stop("QRZCQ does not take the contacts: NO (key)"));
    let silent = "QRZCQ does not take the contacts and does not say why";
    assert_eq!(end(), stop(silent));
    assert_eq!(end(), stop("QRZCQ refuses the access: NO"));
    assert!(matches!(end(), Halt::Later(_, None)));
    let wait = Some(Duration::from_secs(120));
    assert!(matches!(end(), Halt::Later(_, w) if w == wait));
    assert!(matches!(end(), Halt::Later(_, Some(_))));
    assert_eq!(seen.lock().unwrap().len(), 6);
}

#[test]
fn qrzcq_sends_a_long_log_in_parts() {
    let (address, seen) = server(|_, _| (200, QUEUED.into()));
    let web = web(&address);
    let one = |i: usize| Item {
        id: i.to_string(),
        contact: contact("DL0ABC", "2147"),
    };
    let all: Vec<Item> = (0..1001).map(one).collect();
    let (answers, end) = send(&web, Service::Qrzcq, &key(), &all);
    assert_eq!((answers.len(), end), (1001, Ok(())));
    let parts = |seen: &Seen| -> Vec<usize> {
        let seen = seen.lock().unwrap();
        let count = |r: &Request| r.body.matches("<EOR>").count();
        seen.iter().map(count).collect()
    };
    assert_eq!(parts(&seen), [1000, 1]);

    // Whoever stops in the middle still hears about everything that has arrived.
    let mut told = 0;
    let end = upload(&web, Service::Qrzcq, &key(), &all, &mut |_, _| {
        told += 1;
        false
    });
    assert_eq!((told, end), (1000, Ok(())));
    assert_eq!(parts(&seen), [1000, 1, 1000]);
}

#[test]
fn qrzcq_gets_a_corrected_contact_again() {
    let (address, seen) = server(|_, _| (200, QUEUED.into()));
    let all = [corrected(Service::Qrzcq, "", "RST_RCVD", "57")];
    let (answers, end) = send(&web(&address), Service::Qrzcq, &key(), &all);
    assert_eq!((answers.len(), end), (1, Ok(())));
    assert!(seen.lock().unwrap()[0].body.contains("<RST_RCVD:2>57"));
}

#[test]
fn qrzcq_only_takes_contacts() {
    let (address, seen) = server(|_, _| (200, QUEUED.into()));
    let web = web(&address);
    let service = Service::Qrzcq;
    assert!(!service.can_confirm() && !service.can_remove() && !service.can_give());
    assert!(confirmations(&web, service, &key(), "", NOW).is_err());
    assert!(is_stop(whole_log(&web, service, &key(), NOW).map(|_| ())));
    let end = remove(&web, service, &key(), &items(&["DL0AA"]), &mut |_, _| true);
    assert!(is_stop(end));
    let empty = Account::default();
    let nobody = Account {
        call: "TA0ABC".into(),
        ..empty
    };
    let why = nobody.can_send(service).unwrap_err();
    assert_eq!(why, "Enter the API key of QRZCQ");
    assert!(seen.lock().unwrap().is_empty());
}
