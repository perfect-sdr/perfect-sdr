// SPDX-License-Identifier: MPL-2.0

//! LoTW: more of what TQSL does.

use super::*;

const LIST: &str = "<APP_LoTW_NUMREC:1>1\n<eoh>\n<APP_LoTW_OWNCALL:6>TA0ABC\n<STATION_CALLSIGN:6>TA0ABC\n<CALL:6>DL0ABC\n\
                    <BAND:3>20M\n<MODE:3>SSB\n<QSO_DATE:8>20261224\n<TIME_ON:6>214700\n\
                    <APP_LoTW_RXQSO:19>2026-12-25 08:00:00\n<QSL_RCVD:1>";

#[test]
fn a_typed_start_date_goes_to_lotw_as_it_is() {
    let (address, seen) = server(|_, _| (200, format!("{LIST}Y\n<QSLRDATE:8>20261226\n<eor>")));
    let web = web(&address);
    let found = confirmations(&web, Service::Lotw, &account(), "2026-12-01", NOW).unwrap();
    // Without a new date in the answer the next question begins there again.
    assert_eq!((found.contacts.len(), &*found.next), (1, "2026-12-01"));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].field("qso_qslsince").as_deref(), Some("2026-12-01"));
    assert_eq!(seen[0].field("qso_qsl").as_deref(), Some("yes"));
}

#[test]
fn a_list_that_was_cut_off_is_not_taken() {
    let (address, _) = server(|_, _| (200, format!("{LIST}Y\n")));
    let end = confirmations(&web(&address), Service::Lotw, &account(), "", NOW);
    assert!(matches!(end, Err(Halt::Later(..))), "{end:?}");
}

#[test]
fn lotw_gives_the_whole_log() {
    let (address, seen) = server(|_, count| match count {
        0 => (200, format!("{LIST}N\n<eor>")),
        _ => (200, format!("{LIST}Y\n<QSLRDATE:8>20261226\n<eor>")),
    });
    let web = web(&address);
    let fetch = || whole_log(&web, Service::Lotw, &account(), NOW).unwrap();
    let names = [
        "LOTW_QSL_SENT",
        "LOTW_QSLSDATE",
        "LOTW_QSL_RCVD",
        "LOTW_QSLRDATE",
        "QSL_RCVD",
    ];
    let one = &fetch()[0];
    assert_eq!(names.map(|n| one.get(n)), ["Y", "20261225", "", "", ""]);
    assert!(!is_confirmed(Service::Lotw, one));
    assert_eq!(one.get("APP_LOTW_RXQSO"), "");
    assert_eq!(state(Service::Lotw, one), State::There);
    let one = &fetch()[0];
    // It is no paper card.
    assert_eq!(
        names.map(|n| one.get(n)),
        ["Y", "20261225", "Y", "20261226", ""]
    );
    let mut mine = contact("DL0ABC", "2147");
    assert!(confirm(Service::Lotw, &mut mine, one, "20270101"));
    assert_eq!(mine.get("LOTW_QSLRDATE"), "20261226");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].field("qso_qsl").as_deref(), Some("no"));
    assert_eq!(
        seen[0].field("qso_qsorxsince").as_deref(),
        Some("1945-01-01")
    );
    assert_eq!(seen[0].field("qso_owncall").as_deref(), Some("TA0ABC"));
}

/// The made-up TQSL does what `end` says, with the log as `$f`. Its home has two places for TA0ABC and one for DL0ABC.
#[cfg(unix)]
mod with_tqsl {
    use super::*;

    const PLACES: &str = "<StationDataFile>\
        <StationData name=\"Home\"><CALL>TA0ABC</CALL><GRIDSQUARE>KM38AA</GRIDSQUARE><DXCC>390</DXCC></StationData>\
        <StationData name=\"Hill/2\"><CALL>TA0ABC</CALL><GRIDSQUARE>KM39BB,KM49</GRIDSQUARE></StationData>\
        <StationData name=\"Hut\"><CALL>TA0ABC</CALL><GRIDSQUARE>KM39CC</GRIDSQUARE></StationData>\
        <StationData name=\"Texas\"><CALL>Q1ABC</CALL><DXCC>291</DXCC></StationData></StationDataFile>";
    const FINE: &str = "echo 'Final Status: Success (0)' >&2";

    /// The account names no place, so the contacts have to find theirs.
    fn set_up(end: &str) -> (Tqsl, Account, Web) {
        let tqsl = Tqsl::new(end);
        let folder = tqsl.0.join(".tqsl");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("station_data"), PLACES).unwrap();
        let mut web = web("");
        web.home = Some(tqsl.0.clone());
        let account = Account {
            station: String::new(),
            ..tqsl.account()
        };
        (tqsl, account, web)
    }

    /// Contacts with these fields and values besides the usual ones.
    fn with(all: &[(&str, &[(&str, &str)])]) -> Vec<Item> {
        let mut items = items(&all.iter().map(|a| a.0).collect::<Vec<_>>());
        for (item, (_, fields)) in items.iter_mut().zip(all) {
            fields
                .iter()
                .for_each(|(name, text)| item.contact.set(name, text));
        }
        items
    }

    /// What follows each `-l`.
    fn places(tqsl: &Tqsl) -> Vec<String> {
        let words = tqsl.read("words");
        let lines: Vec<&str> = words.lines().collect();
        let after = lines.windows(2).filter(|w| w[0] == "-l");
        after.map(|w| w[1].to_string()).collect()
    }

    #[test]
    fn tqsl_gets_the_password_of_the_certificate() {
        let (tqsl, mut account, web) = set_up(FINE);
        account.station = "Home".into();
        account.certificate = " a b'\"c ".into();
        let (answers, end) = send(&web, Service::Lotw, &account, &items(&["DL0AA"]));
        assert_eq!((answers[0].1.clone(), end), (sent(""), Ok(())));
        assert!(tqsl.read("words").contains("\n-p\n a b'\"c \n"));
        assert!(!web.words().contains("a b"));
    }

    #[test]
    fn every_contact_finds_its_station_location() {
        let (tqsl, account, web) = set_up(FINE);
        assert_eq!(account.can_send(Service::Lotw), Ok(()));
        let all = with(&[
            ("DL0AA", &[("MY_GRIDSQUARE", "km38")]),
            ("DL0BB", &[("MY_GRIDSQUARE", "KM39cc")]),
            ("DL0CC", &[("MY_GRIDSQUARE", "KM49AA")]),
            ("DL0DD", &[("MY_GRIDSQUARE", "KM38ZZ")]),
            ("DL0EE", &[("MY_GRIDSQUARE", "KM39")]),
            ("DL0FF", &[("MY_GRIDSQUARE", "JO62")]),
            ("DL0GG", &[]),
            (
                "DL0HH",
                &[("STATION_CALLSIGN", "Q1ABC"), ("MY_GRIDSQUARE", "EM10")],
            ),
            ("DL0II", &[("STATION_CALLSIGN", "DL0ABC")]),
        ]);
        let (mut answers, end) = send(&web, Service::Lotw, &account, &all);
        assert_eq!(end, Ok(()));
        answers.sort_by(|a, b| a.0.cmp(&b.0));
        let words: Vec<&str> = answers
            .iter()
            .map(|a| match &a.1 {
                Answer::Refused(why) => why.as_str(),
                Answer::Sent(_) => "sent",
                Answer::Known => "known",
            })
            .collect();
        assert_eq!(
            words,
            [
                "sent",
                "sent",
                "sent",
                "sent",
                "Several station locations in TQSL are for TA0ABC in KM39. Choose one of them in the settings",
                "None of your station locations in TQSL is for TA0ABC in JO62",
                "TQSL has several station locations for TA0ABC, and your own locator is missing in this contact",
                "sent",
                "TQSL has no station location for DL0ABC. Create one there first",
            ]
        );
        assert_eq!(places(&tqsl), ["Home", "Hut", "Hill/2", "Texas"]);
    }

    #[test]
    fn a_state_of_the_usa_has_two_letters() {
        let (_tqsl, account, web) = set_up(FINE);
        let account = Account {
            call: "Q1ABC".into(),
            ..account
        };
        let all = with(&[
            ("DL0AA", &[("MY_STATE", "TX")]),
            ("DL0BB", &[("MY_STATE", "Texas")]),
            ("DL0CC", &[("MY_STATE", "Hawaii"), ("MY_DXCC", "110")]),
            // Others have longer ones.
            ("DL0DD", &[("MY_STATE", "123"), ("MY_DXCC", "339")]),
        ]);
        let (answers, _) = send(&web, Service::Lotw, &account, &all);
        let fine: Vec<_> = answers.iter().filter(|a| a.1 == sent("")).collect();
        assert_eq!(
            (fine.len(), &*fine[0].0, &*fine[1].0),
            (2, "dl0aa", "dl0dd")
        );
        let why = "Your own state has to be two letters, such as TX for Texas, and not Texas";
        assert!(answers.contains(&("dl0bb".into(), refused(why))));
    }

    #[test]
    fn tqsl_names_the_contacts_that_it_leaves_out() {
        // The first run is enough, since the numbers fit together.
        let (tqsl, account, web) = set_up(
            "echo \"05:57:39 PM: Signing using Callsign TA0ABC\n\
             05:57:39 PM: Error: The Station Location 'Gridsquare' has value 'KM38' while QSO has 'KM39' on line 5\n\
             CALL: DL0BB\nQSO_DATE: 20261224\nTIME_ON: 214700\nMODE: SSB\nBAND: 20M\n\
             05:57:39 PM: $f: 1 QSO records were already uploaded\n\
             05:57:40 PM: Attempting to upload 2 QSOs\n\
             05:57:41 PM: Final Status: Some QSOs were not processed (9)\" >&2; exit 9",
        );
        let account = Account {
            station: "Home".into(),
            ..account
        };
        let all = items(&["DL0AA", "DL0BB", "DL0CC", "DL0DD"]);
        let (answers, end) = send(&web, Service::Lotw, &account, &all);
        assert_eq!((answers.len(), end), (4, Ok(())));
        let why = "Your locator is KM39 in this contact and KM38 in the station location of TQSL";
        assert_eq!(answers[1].1, refused(why));
        for i in [0, 2, 3] {
            assert_eq!(answers[i].1, Answer::Known);
        }
        assert_eq!(places(&tqsl).len(), 1);
        let words = web.words();
        assert!(words.contains("Signing using Callsign") && words.contains("Final Status"));
    }

    /// Says how many it knows and signs the others, as TQSL does. It leaves out DL0BAD without a word about it.
    const REAL: &str = "bad=0; new=0; old=0\n\
        for call in $(sed -n 's/^.*<CALL:[0-9]*>\\([A-Z0-9]*\\).*$/\\1/p' \"$f\"); do\n\
        if [ $call = DL0BAD ]; then bad=$((bad+1)); elif [ -e $call ]; then old=$((old+1)); else touch $call; new=$((new+1)); fi\n\
        done\n\
        [ $old = 0 ] || echo \"$f: $old Verbindungen gab es schon\" >&2\n\
        [ $((bad+old)) = 0 ] && { echo 'Final Status: Success (0)' >&2; exit 0; }\n\
        [ $new = 0 ] && { echo 'Final Status: No QSOs written (8)' >&2; exit 8; }\n\
        echo 'Final Status: Some QSOs suppressed (9)' >&2; exit 9";

    #[test]
    fn a_contact_that_was_left_out_in_silence_is_found() {
        let (_tqsl, account, web) = set_up(REAL);
        let account = Account {
            station: "Home".into(),
            ..account
        };
        let all = items(&["DL0AA", "DL0BB", "DL0BAD", "DL0CC", "DL0DD", "DL0EE"]);
        let (answers, end) = send(&web, Service::Lotw, &account, &all);
        assert_eq!((answers.len(), end), (6, Ok(())));
        for (id, answer) in answers {
            match &*id {
                "dl0bad" => assert_eq!(
                    answer,
                    refused("TQSL has left this contact out and does not say why")
                ),
                _ => assert_eq!(answer, Answer::Known, "{id}"),
            }
        }
        let (answers, _) = send(&web, Service::Lotw, &account, &items(&["DL0AA", "DL0BB"]));
        assert_eq!([&answers[0].1, &answers[1].1], [&Answer::Known; 2]);
        let (answers, _) = send(&web, Service::Lotw, &account, &items(&["DL0XX", "DL0YY"]));
        assert_eq!([&answers[0].1, &answers[1].1], [&sent(""); 2]);
    }

    /// Writes the file that follows `-o`.
    const SIGN: &str = "for a; do [ \"$last\" = -o ] && echo signed > \"$a\"; last=$a; done\n\
                        echo \"$f: wrote 1 records\n1:00: Final Status: Success (0)\" >&2";

    #[test]
    fn signs_without_sending() {
        let (tqsl, account, web) = set_up(SIGN);
        let mut all = with(&[
            ("DL0AA", &[("MY_GRIDSQUARE", "KM38")]),
            ("DL0BB", &[("MODE", "")]),
        ]);
        let file = tqsl.0.join("log.tq8");
        let words = sign(&web, &account, &all, &file).unwrap();
        assert!(words.contains("wrote 1 records"), "{words}");
        assert!(
            words.contains("DL0BB 2026-12-24 21:47: The mode is missing"),
            "{words}"
        );
        assert!(file.is_file() && !tqsl.read("words").contains("-u\n"));
        assert!(!tqsl.read("log").contains("DL0BB"));

        // Each place gets a file of its own, and what is there stays.
        all[1].contact.set("MODE", "CW");
        all[1].contact.set("MY_GRIDSQUARE", "KM49");
        std::fs::write(tqsl.0.join("log Home.tq8"), "mine").unwrap();
        let words = sign(&web, &account, &all, &file).unwrap();
        assert!(
            words.contains("log Home 2.tq8") && words.contains("log Hill-2.tq8"),
            "{words}"
        );
        assert_eq!(tqsl.read("log Home.tq8"), "mine");
        assert!(
            tqsl.read("log Home 2.tq8") == "signed\n" && tqsl.read("log Hill-2.tq8") == "signed\n"
        );
    }

    #[test]
    fn says_why_nothing_was_signed() {
        let (tqsl, account, web) = set_up(&format!(
            "echo \"$f: 1 QSO records were already uploaded\n{}\" >&2",
            "1:00: Final Status: No QSOs written (8)"
        ));
        let file = tqsl.0.join("log.tq8");
        let try_it = |fields: &[(&str, &str)]| {
            sign(&web, &account, &with(&[("DL0AA", fields)]), &file).unwrap_err()
        };
        let Halt::Stop(why) = try_it(&[("MY_GRIDSQUARE", "KM38")]) else {
            panic!()
        };
        assert_eq!(why, "All of these contacts were signed or sent before");
        let Halt::Stop(why) = try_it(&[("MODE", "")]) else {
            panic!()
        };
        assert!(why.contains("The mode is missing"), "{why}");
        let (tqsl, account, web) = set_up(FINE);
        let all = with(&[("DL0AA", &[("MY_GRIDSQUARE", "KM38")])]);
        let end = sign(&web, &account, &all, &tqsl.0.join("log.tq8"));
        assert_eq!(
            end,
            Err(Halt::Stop("TQSL has written no signed file".into()))
        );
    }
}
