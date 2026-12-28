// SPDX-License-Identifier: MPL-2.0

//! What the award files that come with the app count, and what else a file can say.

use super::*;
use crate::qso::test::qso;

fn award(id: &str) -> Award {
    built_in().into_iter().find(|a| a.id == id).unwrap()
}

fn log(lines: &[&str]) -> Vec<Qso> {
    lines.iter().map(|t| qso(t)).collect()
}

fn tally(award: &Award, lines: &[&str], filter: Filter) -> Tally {
    award.count(&log(lines), filter, &Countries::default(), None)
}

/// The things of an award that are in a log, with spaces between.
fn keys(id: &str, lines: &[&str]) -> String {
    let tally = tally(&award(id), lines, Filter::default());
    tally.items.into_keys().collect::<Vec<_>>().join(" ")
}

fn rows(award: &Award, lines: &[&str]) -> Vec<Row> {
    award.rows(&log(lines), Filter::default(), &Countries::default(), None)
}

fn row<'a>(rows: &'a [Row], label: &str) -> &'a Row {
    let found = rows.iter().find(|r| r.label == label);
    found.unwrap_or_else(|| panic!("no row {label}"))
}

/// Worked, confirmed and needed in a line.
fn numbers(rows: &[Row], label: &str) -> (usize, usize, Option<usize>) {
    let row = row(rows, label);
    (row.totals.worked, row.totals.confirmed, row.need)
}

fn own(lines: &str) -> Award {
    let text = format!("name = \"Own\"\nshort = \"Own\"\n{lines}\n");
    Award::read("own", &text).unwrap_or_else(|e| panic!("{lines}: {e}"))
}

#[test]
fn every_file_can_be_written_again() {
    for award in built_in() {
        let text = award.text();
        let again = Award::read(&award.id, &text);
        assert_eq!(again.as_ref(), Ok(&award), "{text}");
        assert!(built_in_text(&award.id).is_some());
    }
    assert!(built_in_text("fish").is_none());
    let all = own(
        "counts = \"field\"\nfield = \"arrl_sect\"\nalso = [\"cq_zone\"]\nneed = 5\nlevels = [9, 7]\n\
         where = \"TX_PWR <= 5\"\nuntil = \"2026-12-31\"\nyear = 2026\nmodes = [\"cw\", \"ft8\"]\ncontacts = 2\n\
         per_day = true\nneed_on = { \"20m\" = 3, FT8 = 4 }\nitems = { \"A \\\"b\\\"\" = \"Say \\\"c\\\"\" }\n\
         [[rows]]\nlabel = \"Spring\"\nsince = \"2026-03-01\"\nuntil = \"2026-05-31\"\nsatellites = \"no\"",
    );
    assert_eq!(all.levels, [7, 9]);
    assert_eq!(Award::read("own", &all.text()), Ok(all));
}

#[test]
fn an_empty_award_can_be_filled_in_and_written() {
    let new = Award {
        name: "Mine".into(),
        short: "Mine".into(),
        need: Some(3),
        ..Default::default()
    };
    assert_eq!(Award::read("", &new.text()), Ok(new));
}

#[test]
fn ffma_wants_488_squares_on_6_m() {
    let ffma = award("ffma");
    assert_eq!((ffma.items.len(), ffma.need), (488, Some(488)));
    let has = |square: &str| ffma.items.iter().any(|i| i.0 == square);
    // Islands and corners count, squares that touch the border with Canada only do not.
    assert!(has("CM79") && has("DM02") && has("EL58") && has("FN25") && has("DL79"));
    assert!(!has("CN89") && !has("EN19") && !has("FK68") && !has("BP51"));
    let lines = [
        "CALL=W1AW BAND=6m QSO_DATE=20260101 GRIDSQUARE=FN31pr QSL_RCVD=Y",
        "CALL=W1AW BAND=2m QSO_DATE=20260101 GRIDSQUARE=FN32 QSL_RCVD=Y",
        "CALL=DL1ABC BAND=6m QSO_DATE=20260101 GRIDSQUARE=JO40 QSL_RCVD=Y",
    ];
    assert_eq!(keys("ffma", &lines), "FN31");
    let rows = rows(&ffma, &lines);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].totals.missing, Some(487));
    assert_eq!(ffma.credits(&log(&lines)[0], &rows[0].filter), ["FFMA"]);
}

#[test]
fn cq_counts_some_islands_by_themselves() {
    let cq = award("cq-dx");
    let lines = [
        "CALL=IT9ABC BAND=20m MODE=SSB QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=I1ABC BAND=40m MODE=CW QSO_DATE=20260101 EQSL_QSL_RCVD=Y TX_PWR=5",
        "CALL=IG9A BAND=80m MODE=CW QSO_DATE=20260101",
        "CALL=Y21AA DXCC=229 BAND=80m MODE=CW QSO_DATE=19800101 QSL_RCVD=Y",
        "CALL=DL1ABC BAND=2m SAT_NAME=QO-100 QSO_DATE=20260101 STATION_CALLSIGN=Q1ABC/M",
    ];
    assert_eq!(keys("cq-dx", &lines), "DL I IG9 IT9");
    let countries = Countries::default();
    assert_eq!(cq.name_of("IT9", &countries, None), "Sicily");
    assert_eq!(cq.name_of("DL", &countries, None), "Fed. Rep. of Germany");
    let rows = rows(&cq, &lines);
    assert_eq!(numbers(&rows, "Mixed"), (4, 2, Some(100)));
    assert_eq!(row(&rows, "Mixed").totals.missing, Some(342));
    assert_eq!(numbers(&rows, "80 and 40 m"), (2, 1, Some(100)));
    assert_eq!(numbers(&rows, "QRP"), (1, 1, Some(50)));
    assert_eq!(numbers(&rows, "Mobile"), (1, 0, Some(50)));
    assert_eq!(numbers(&rows, "160 m"), (0, 0, Some(50)));
    assert_eq!(numbers(&rows, "Satellite"), (1, 0, Some(50)));
    // The endorsement can be counted by itself.
    let qrp = tally(&cq, &lines, row(&rows, "QRP").filter);
    assert_eq!(qrp.items.keys().collect::<Vec<_>>(), ["I"]);
    assert_eq!((qrp.totals().worked, qrp.scores[0].need), (1, Some(50)));
}

#[test]
fn fields_are_two_letters() {
    let lines = [
        "CALL=DL1ABC BAND=20m QSO_DATE=20260101 GRIDSQUARE=JO40 QSL_RCVD=Y",
        "CALL=DL2ABC BAND=20m QSO_DATE=20260101 GRIDSQUARE=JN58aa",
        "CALL=DL3ABC BAND=20m QSO_DATE=20260101 GRIDSQUARE=JO41",
        "CALL=DL3ABC BAND=20m QSO_DATE=19791231 GRIDSQUARE=IO41",
    ];
    assert_eq!(keys("cq-dx-field", &lines), "JN JO");
    assert_eq!(
        numbers(&rows(&award("cq-dx-field"), &lines), "Mixed"),
        (2, 1, Some(50))
    );
    let six = own("counts = \"grid\"\ngrid_places = 6");
    let six = tally(&six, &lines, Filter::default());
    assert_eq!(six.items.keys().collect::<Vec<_>>(), ["JN58AA"]);
}

#[test]
fn five_band_waz_counts_zones_on_bands() {
    let lines = [
        "CALL=DL1ABC BAND=20m QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=DL1ABC BAND=40m QSO_DATE=20260101 QSL_RCVD=Y CREDIT_GRANTED=CQWAZ_BAND:card",
        "CALL=W1AW BAND=40m QSO_DATE=20260101",
        "CALL=W1AW BAND=30m QSO_DATE=20260101 QSL_RCVD=Y",
    ];
    let rows = rows(&award("5bwaz"), &lines);
    assert_eq!(numbers(&rows, "Mixed"), (3, 2, Some(150)));
    let mixed = row(&rows, "Mixed").totals;
    assert_eq!(
        (mixed.missing, mixed.not_submitted, mixed.granted),
        (Some(197), 1, 1)
    );
    assert_eq!(numbers(&rows, "40 m"), (2, 1, Some(40)));
    assert_eq!(row(&rows, "40 m").totals.missing, Some(38));
    assert_eq!(rows.len(), 6);
}

#[test]
fn waz_has_smaller_numbers_for_hard_bands() {
    let lines = [
        "CALL=DL1ABC BAND=2m MODE=CW PROP_MODE=EME QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=W1AW BAND=20m MODE=RTTY QSO_DATE=20260101 QSL_RCVD=Y CREDIT_SUBMITTED=CQWAZ_MIXED",
        "CALL=JA1ABC BAND=20m MODE=FT8 QSO_DATE=20260101",
    ];
    let rows = rows(&award("waz"), &lines);
    assert_eq!(numbers(&rows, "Mixed"), (3, 2, Some(40)));
    assert_eq!(row(&rows, "Mixed").totals.submitted, 1);
    assert_eq!(numbers(&rows, "160 m"), (0, 0, Some(30)));
    assert_eq!(numbers(&rows, "EME"), (1, 1, Some(25)));
    assert_eq!(numbers(&rows, "RTTY"), (1, 1, Some(40)));
    assert_eq!(numbers(&rows, "Digital without RTTY"), (1, 0, Some(40)));
}

#[test]
fn the_marathon_begins_again_every_year() {
    let marathon = award("cq-dx-marathon");
    let lines = [
        "CALL=DL1ABC BAND=20m MODE=FT8 QSO_DATE=20251231",
        "CALL=DL1ABC BAND=20m MODE=FT8 QSO_DATE=20260101",
        "CALL=OE1ABC BAND=20m MODE=SSB QSO_DATE=20260102",
        "CALL=IT9ABC BAND=40m MODE=CW QSO_DATE=20261231 TX_PWR=5",
        "CALL=W1AW BAND=2m MODE=CW QSO_DATE=20260102",
    ];
    assert_eq!(keys("cq-dx-marathon", &lines), "DL IT9 OE Zone 14 Zone 15");
    let rows = rows(&marathon, &lines);
    assert_eq!(numbers(&rows, "Mixed"), (5, 5, None));
    assert_eq!(row(&rows, "Mixed").totals.missing, Some(346 + 40 - 5));
    assert_eq!(numbers(&rows, "2025"), (2, 2, None));
    assert_eq!(numbers(&rows, "Classic").0, 3);
    assert_eq!(numbers(&rows, "QRP").0, 2);
    assert!(rows.iter().all(|r| r.filter.from > 0 && r.filter.to > 0));
    let last = tally(&marathon, &lines, row(&rows, "2025").filter);
    assert_eq!(last.items.keys().collect::<Vec<_>>(), ["DL", "Zone 14"]);
    assert_eq!(marathon.years(&log(&lines)), [2026, 2025]);
    assert_eq!(
        marathon.name_of("OE", &Countries::default(), None),
        "Austria"
    );
}

#[test]
fn the_awards_of_eqsl_take_only_eqsl() {
    let lines = [
        "CALL=W1AW STATE=CT GRIDSQUARE=FN31 BAND=70cm MODE=FM PROP_MODE=RPT QSO_DATE=20260101 EQSL_QSL_RCVD=Y EQSL_AG=Y",
        "CALL=K1ABC STATE=MA GRIDSQUARE=FN42 BAND=17m MODE=FT8 QSO_DATE=20260101 EQSL_QSL_RCVD=Y EQSL_AG=N",
        "CALL=N5ABC STATE=TX GRIDSQUARE=EM12 BAND=17m MODE=FT8 QSO_DATE=20260101 LOTW_QSL_RCVD=Y",
        "CALL=DL1ABC GRIDSQUARE=JO40 BAND=2m SAT_NAME=SO-50 QSO_DATE=20260101 EQSL_QSL_RCVD=Y",
    ];
    let mixed = |id: &str| numbers(&rows(&award(id), &lines), "Mixed");
    assert_eq!(mixed("edx100"), (2, 2, Some(100)));
    assert_eq!(mixed("ewas"), (2, 1, Some(50)));
    assert_eq!(mixed("ez40"), (3, 2, Some(40)));
    assert_eq!(mixed("epfx300"), (3, 2, Some(300)));
    assert_eq!(
        numbers(&rows(&award("ewas"), &lines), "WARC"),
        (1, 0, Some(50))
    );
    let grid = rows(&award("egrid"), &lines);
    assert_eq!(numbers(&grid, "Satellite"), (1, 1, Some(75)));
    assert_eq!(numbers(&grid, "UHF"), (1, 1, Some(25)));
    assert_eq!(numbers(&grid, "FT8 on shortwave"), (1, 0, Some(300)));
}

#[test]
fn knows_the_awards_of_japan() {
    let lines = [
        "CALL=JA8ABC CNTY=0101 BAND=20m QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=JA8ABD CNTY=010101 BAND=40m QSO_DATE=20260101 QSL_RCVD=Y TX_PWR=0.5",
        "CALL=JA1ABC CNTY=100101 BAND=20m QSO_DATE=20260101",
        "CALL=JA8ABE CNTY=01001 BAND=20m QSO_DATE=20260101",
        "CALL=JA8ABE CNTY=01001 BAND=40m QSO_DATE=20260101",
        "CALL=W1AW CNTY=0102 BAND=40m QSO_DATE=20260101",
    ];
    assert_eq!(keys("jcc", &lines), "0101 100101");
    assert_eq!(keys("jcg", &lines), "01001");
    assert_eq!(keys("waku", &lines), "010101");
    assert_eq!(keys("ajd", &lines), "1 8");
    assert_eq!(
        numbers(&rows(&award("aja"), &lines), "Mixed"),
        (5, 2, Some(1000))
    );
    assert_eq!(
        award("ajd").name_of("8", &Countries::default(), None),
        "Hokkaido"
    );

    let list = "  0101    Sapporo\n  0102    Asahikawa\n* 0132    Kameda\t\"Nov. 30,1973\"\n";
    let list = List::Jcc.read(list).unwrap();
    let jcc = award("jcc");
    let rows = jcc.rows(
        &log(&lines),
        Filter::default(),
        &Countries::default(),
        Some(&list),
    );
    assert_eq!(numbers(&rows, "Mixed"), (2, 1, Some(100)));
    assert_eq!(numbers(&rows, "QRPp"), (1, 1, Some(100)));
    // The one that is gone is not missing, and nobody can work it any more.
    assert_eq!(row(&rows, "Mixed").totals.missing, Some(1));
    assert_eq!(
        jcc.name_of("0132", &Countries::default(), Some(&list)),
        "Kameda"
    );
    // Without the list nobody knows what is missing.
    assert_eq!(
        super::files_tests::rows(&jcc, &lines)[0].totals.missing,
        None
    );
}

#[test]
fn finds_counties_however_they_are_written() {
    let counties = award("usa-ca");
    assert_eq!(
        (counties.items.len(), counties.levels.last()),
        (3077, Some(&3077))
    );
    let key = |county: &str| {
        let mut q = qso("CALL=W1AW BAND=20m QSO_DATE=20260101").contact;
        let (county, state) = county.split_once('|').unwrap_or((county, ""));
        q.set("CNTY", county);
        q.set("STATE", state);
        let q = Qso::new("1", q, &Countries::default());
        let tally = counties.count([&q], Filter::default(), &Countries::default(), None);
        tally.items.into_keys().next().unwrap_or_default()
    };
    for (written, meant) in [
        ("MA,Middlesex", "MA,MIDDLESEX"),
        ("ma, middlesex county", "MA,MIDDLESEX"),
        ("Middlesex|MA", "MA,MIDDLESEX"),
        ("MO,Saint Louis", "MO,ST. LOUIS"),
        ("MO,St Louis City", "MO,ST. LOUIS CITY"),
        ("MD,Baltimore", "MD,BALTIMORE"),
        ("MD,Baltimore City", "MD,BALTIMORE CITY"),
        ("AL,De Kalb", "AL,DEKALB"),
        ("MD,Prince Georges", "MD,PRINCE GEORGE'S"),
        ("LA,Orleans Parish", "LA,ORLEANS"),
        ("NM,Dona Ana", "NM,DOÑA ANA"),
        ("VA,James City", "VA,JAMES CITY"),
        // Cities that are in no county.
        ("VA,Norfolk", "VA,ISLE OF WIGHT"),
        ("VA,Roanoke City", "VA,ROANOKE"),
        ("VA,Richmond", "VA,RICHMOND"),
        ("VA,Richmond City", "VA,CHESTERFIELD"),
        ("DC,District of Columbia", "MD,MONTGOMERY"),
        // Alaska has four judicial districts.
        ("AK,Juneau", "AK,FIRST JUDICIAL DISTRICT"),
        ("AK,Anchorage Municipality", "AK,THIRD JUDICIAL DISTRICT"),
        ("AK,North Slope Borough", "AK,SECOND JUDICIAL DISTRICT"),
        ("AK,Fourth Judicial District", "AK,FOURTH JUDICIAL DISTRICT"),
        ("MA,Fish", ""),
        ("XX,Middlesex", ""),
    ] {
        assert_eq!(key(written), meant, "{written}");
    }
    let name = counties.name_of("MO,ST. LOUIS", &Countries::default(), None);
    assert_eq!(name, "St. Louis, Missouri");
    for to in counties.same.values() {
        assert!(counties.items.iter().any(|i| &i.0 == to), "{to}");
    }
}

#[test]
fn wpx_has_numbers_for_everything() {
    let lines = [
        "CALL=DL1ABC BAND=160m MODE=CW QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=JA1ABC BAND=80m MODE=SSB QSO_DATE=20260101",
    ];
    let rows = rows(&award("wpx"), &lines);
    assert_eq!(numbers(&rows, "Mixed").2, Some(400));
    assert_eq!(numbers(&rows, "CW"), (1, 1, Some(300)));
    assert_eq!(numbers(&rows, "160 m"), (1, 1, Some(50)));
    assert_eq!(numbers(&rows, "Europe"), (1, 1, Some(160)));
    assert_eq!(numbers(&rows, "Asia"), (1, 0, Some(75)));
    assert_eq!(numbers(&rows, "Africa"), (0, 0, Some(90)));
}

#[test]
fn power_and_moon_make_awards() {
    let lines = [
        "CALL=W1AW STATE=CT BAND=2m MODE=Q65 PROP_MODE=EME QSO_DATE=20260101 QSL_RCVD=Y CREDIT_GRANTED=WAS_EME",
        "CALL=K1ABC STATE=MA BAND=20m MODE=CW TX_PWR=5 QSO_DATE=20260101",
        "CALL=DL1ABC BAND=20m MODE=CW TX_PWR=6 QSO_DATE=20260101",
        "CALL=N1ABC STATE=ME BAND=60m MODE=CW TX_PWR=5 QSO_DATE=20260101",
    ];
    let was = rows(&award("was"), &lines);
    assert_eq!(numbers(&was, "Mixed"), (2, 1, Some(50)));
    assert_eq!(numbers(&was, "2 m Digital"), (1, 1, Some(50)));
    assert_eq!(numbers(&was, "QRP"), (1, 0, Some(50)));
    assert_eq!(row(&was, "EME").totals.granted, 1);
    assert_eq!(row(&was, "Mixed").totals.not_submitted, 1);
    // No confirmation is asked for.
    assert_eq!(
        numbers(&rows(&award("qrp-dxcc"), &lines), "Mixed"),
        (1, 1, Some(100))
    );
}

#[test]
fn dxcc_keeps_satellites_apart_and_knows_deleted_countries() {
    let lines = [
        "CALL=DL1ABC SAT_NAME=QO-100 BAND=13cm MODE=SSB QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=OE1ABC BAND=60m MODE=CW QSO_DATE=20260101 QSL_RCVD=Y",
        "CALL=Y21AA DXCC=229 BAND=20m MODE=CW QSO_DATE=19800101 QSL_RCVD=Y",
        "CALL=F1ABC BAND=20m MODE=CW QSO_DATE=20260101 QSL_RCVD=Y",
        // This country was gone by then.
        "CALL=OK1ABC DXCC=218 BAND=20m MODE=CW QSO_DATE=20260101 QSL_RCVD=Y",
    ];
    let rows = rows(&award("dxcc"), &lines);
    assert_eq!(numbers(&rows, "Mixed").0, 2);
    assert_eq!(numbers(&rows, "Satellite").0, 1);
    assert_eq!(numbers(&rows, "CW").0, 2);
    assert_eq!(row(&rows, "Mixed").totals.missing, Some(339));
    let current = Filter {
        current_only: true,
        ..Default::default()
    };
    let current = tally(&award("dxcc"), &lines, current);
    assert_eq!(current.items.keys().collect::<Vec<_>>(), ["227"]);
    assert_eq!(keys("dxcc-challenge", &lines), "227");
}

#[test]
fn any_field_can_be_collected() {
    let sections =
        own("counts = \"field\"\nfield = \"ARRL_SECT\"\n[items]\nCT = \"Connecticut\"\nEMA = \"\"");
    let lines = [
        "CALL=W1AW ARRL_SECT=ct BAND=20m QSO_DATE=20260101",
        "CALL=K1ABC ARRL_SECT=XX BAND=20m QSO_DATE=20260101",
        "CALL=K1ABD BAND=20m QSO_DATE=20260101",
    ];
    let count = tally(&sections, &lines, Filter::default());
    assert_eq!(count.items.keys().collect::<Vec<_>>(), ["CT"]);
    assert_eq!(count.missing, ["EMA"]);
}

#[test]
fn a_list_can_be_beside_the_award() {
    let text = "name = \"A\"\nshort = \"B\"\ncounts = \"dok\"\nitems_file = \"doks.csv\"\nsame = { \"X01\" = \"b01\" }\n";
    let beside = |name: &str| {
        let list = "\u{feff}# Clubs\nB01,\"Home, sweet\"\r\n\nb02\tAway\nB01,again\n";
        (name == "doks.csv").then(|| list.to_string())
    };
    let award = Award::read_with("own", text, beside).unwrap();
    let item = |key: &str, name: &str| (key.to_string(), name.to_string());
    assert_eq!(
        award.items,
        [item("B01", "Home, sweet"), item("B02", "Away")]
    );
    assert!(award.text().contains("items_file = \"doks.csv\"") && !award.text().contains("sweet"));
    assert_eq!(
        Award::read_with("own", &award.text(), beside),
        Ok(award.clone())
    );
    let lines = ["CALL=DL1ABC DARC_DOK=X01 BAND=20m QSO_DATE=20260101"];
    let count = tally(&award, &lines, Filter::default());
    assert_eq!(count.items.keys().collect::<Vec<_>>(), ["B01"]);
    let empty = Award::read_with("own", text, |_| Some("# nothing\n".into()));
    assert!(empty.unwrap_err().contains("doks.csv"));
}

#[test]
fn a_file_can_name_one_year_and_the_last_day() {
    let lines = [
        "CALL=DL1ABC BAND=20m QSO_DATE=20251231",
        "CALL=OE1ABC BAND=20m QSO_DATE=20260101",
        "CALL=F1ABC BAND=20m QSO_DATE=20260601",
    ];
    let of = |more: &str| {
        let award = own(&format!("counts = \"entity\"\n{more}"));
        tally(&award, &lines, Filter::default()).items.len()
    };
    assert_eq!(of("year = 2026"), 2);
    assert_eq!(of("year = 2026\nuntil = \"2026-05-31\""), 1);
    assert_eq!(of("until = \"2025-12-31\""), 1);
    assert_eq!(of("since = \"2026-01-02\""), 1);
}

#[test]
fn proofs_can_be_chosen_for_a_look() {
    let lines = [
        "CALL=DL1ABC BAND=20m QSO_DATE=20260101 CREDIT_GRANTED=DXCC:card",
        "CALL=F1ABC BAND=20m QSO_DATE=20260101 LOTW_QSL_RCVD=Y",
        "CALL=G1ABC BAND=20m QSO_DATE=20260101 EQSL_QSL_RCVD=Y",
    ];
    let of = |proofs: &[Proof]| {
        let proofs = Some(Proofs::of(proofs));
        let filter = Filter {
            proofs,
            ..Default::default()
        };
        let totals = tally(&award("dxcc"), &lines, filter).totals();
        (totals.confirmed, totals.granted)
    };
    assert_eq!(of(&[Proof::Card]), (1, 1));
    assert_eq!(of(&[Proof::Lotw]), (1, 0));
    assert_eq!(of(&[Proof::Card, Proof::Lotw, Proof::Eqsl]), (3, 1));
    assert_eq!(of(&[]), (0, 0));
}

#[test]
fn each_line_of_the_table_counts_what_its_filter_says() {
    let calls = ["DL1ABC", "W1AW", "JA1ABC", "IT9ABC", "VK2ABC"];
    let bands = ["160m", "20m", "6m", "2m", "70cm"];
    let modes = ["SSB", "CW", "FT8", "RTTY", "AM", "FM"];
    let proofs = ["QSL_RCVD=Y", "LOTW_QSL_RCVD=Y", "EQSL_QSL_RCVD=Y", "X=Y"];
    let lines: Vec<String> = (0..120)
        .map(|i| {
            format!(
                "CALL={} BAND={} MODE={} {} QSO_DATE=202{}0{}01 GRIDSQUARE=FN3{} STATE=CT TX_PWR={} CNTY=0101",
                calls[i % 5],
                bands[i % 4 + i % 2],
                modes[i % 6],
                proofs[i % 4],
                i % 7,
                i % 9 + 1,
                i % 10,
                i % 11
            )
        })
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let log = log(&lines);
    let countries = Countries::default();
    let mut all = 0;
    for award in built_in() {
        for row in award.rows(&log, Filter::default(), &countries, None) {
            let tally = award.count(&log, row.filter, &countries, None);
            assert_eq!(row.totals, tally.totals(), "{} {}", award.id, row.label);
            let sum = row.totals.not_submitted + row.totals.submitted + row.totals.granted;
            assert_eq!(sum, row.totals.confirmed);
            all += 1;
        }
    }
    // Ham Radio Deluxe names "over 200 awards and endorsements".
    assert!(all > 300, "{all}");
}

/// Says how long a large log takes: `cargo test --release -p perfect-sdr-entity -- --ignored --nocapture large_log`.
#[test]
#[ignore = "only measures"]
fn counts_a_large_log_fast() {
    let countries = Countries::default();
    let prefixes = [
        "DL", "W", "JA", "F", "G", "IT9", "VK", "PY", "ZS", "UA", "EA", "OH",
    ];
    let modes = ["SSB", "CW", "FT8", "RTTY"];
    let states = ["CT", "MA", "TX", "CA"];
    let log: Vec<Qso> = (0..50_000)
        .map(|i: usize| {
            let mut c = perfect_sdr_logbook::Contact::default();
            let letters = |n: usize| {
                let one = |n: usize| (b'A' + (n % 26) as u8) as char;
                [one(n), one(n / 26), one(n / 676)]
                    .iter()
                    .collect::<String>()
            };
            let band = ["80m", "40m", "20m", "15m", "10m", "6m"][i % 6];
            for (name, value) in [
                (
                    "CALL",
                    format!("{}{}{}", prefixes[i % 12], i % 10, letters(i)),
                ),
                ("BAND", band.into()),
                ("MODE", modes[i % 4].into()),
                (
                    "QSO_DATE",
                    format!("20{:02}{:02}{:02}", i / 2000, i % 12 + 1, i % 28 + 1),
                ),
                ("TIME_ON", format!("{:02}{:02}", i % 24, i % 60)),
                (
                    "GRIDSQUARE",
                    format!("J{}{}{}", (b'A' + (i % 18) as u8) as char, i % 10, i % 7),
                ),
                ("STATE", states[i % 4].into()),
                ("CNTY", "MA,Middlesex".into()),
                (
                    "LOTW_QSL_RCVD",
                    if i.is_multiple_of(3) { "Y" } else { "N" }.into(),
                ),
                (
                    "CREDIT_GRANTED",
                    if i.is_multiple_of(9) {
                        "DXCC:lotw,WAS_BAND"
                    } else {
                        ""
                    }
                    .into(),
                ),
            ] {
                c.set(name, &value);
            }
            Qso::new(&format!("0192b2f0-0000-7000-8000-{i:012}"), c, &countries)
        })
        .collect();
    let all = built_in();
    let mut slowest = (0, String::new());
    let start = std::time::Instant::now();
    for award in &all {
        let one = std::time::Instant::now();
        award.count(&log, Filter::default(), &countries, None);
        slowest = slowest.max((one.elapsed().as_millis(), award.id.clone()));
    }
    println!(
        "{} awards: {:?}, slowest {slowest:?}",
        all.len(),
        start.elapsed()
    );
    let mut slowest = (0, String::new());
    let start = std::time::Instant::now();
    for award in &all {
        let one = std::time::Instant::now();
        award.rows(&log, Filter::default(), &countries, None);
        slowest = slowest.max((one.elapsed().as_millis(), award.id.clone()));
    }
    println!(
        "all lines of all tables: {:?}, slowest {slowest:?}",
        start.elapsed()
    );
}
