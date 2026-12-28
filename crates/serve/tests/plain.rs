// SPDX-License-Identifier: MPL-2.0

//! Scripts that send lines of JSON.

mod desk;

use desk::{Program, Station};
use perfect_sdr_serve::Way;
use serde_json::{Value, json};

#[track_caller]
fn hear(program: &mut Program) -> Value {
    serde_json::from_str(&program.until("\n")).unwrap()
}

#[track_caller]
fn ask(program: &mut Program, question: Value) -> Value {
    program.send(format!("{question}\n"));
    hear(program)
}

#[test]
fn a_script_does_everything() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Plain);
    let mut p = Program::connect(&server);
    let state = ask(&mut p, json!({"do": "state", "id": 7}));
    assert_eq!((&state["ok"], &state["id"]), (&json!(true), &json!(7)));
    assert_eq!(state["frequency_hz"], 14_200_000.0);
    let about = ask(&mut p, json!({"do": "about"}));
    assert_eq!(
        about["controls"]["agc"]["choices"],
        json!(["Fast", "Mid", "Slow"])
    );
    let state = ask(
        &mut p,
        json!({"do": "set", "frequency_hz": 7_074_000, "mode": "PKTUSB", "second_frequency_hz": 7_075_000, "split": true}),
    );
    assert_eq!(
        (&state["frequency_hz"], &state["mode"]),
        (&json!(7_074_000.0), &json!("USB-D"))
    );
    assert_eq!(
        (&state["second_frequency_hz"], &state["split"]),
        (&json!(7_075_000.0), &json!(true))
    );
    let state = ask(
        &mut p,
        json!({"do": "set", "control": "AGC", "value": "slow"}),
    );
    assert_eq!(state["controls"]["agc"], "Slow");
    let state = ask(&mut p, json!({"do": "set", "control": "nb", "value": true}));
    assert_eq!(state["controls"]["nb"], true);
    let answer = ask(&mut p, json!({"do": "command", "command": "FE FE"}));
    assert_eq!(answer["answer"], "FE FE");
    for wrong in [
        json!({"do": "dance"}),
        json!({"do": "set", "mode": "nonsense"}),
        json!({"do": "set", "control": "coffee", "value": 1}),
        json!({"do": "set", "control": "agc", "value": "sometimes"}),
        json!({"do": "set", "frequency_hz": "much"}),
        json!({"do": "key", "on": true}),
        json!({"do": "set", "control": "ptt", "value": true}),
        json!({"do": "morse", "text": "CQ"}),
    ] {
        let answer = ask(&mut p, wrong.clone());
        assert_eq!(answer["ok"], false, "{wrong}");
        assert!(answer["error"].is_string());
    }
    p.send("not json\n");
    assert_eq!(hear(&mut p)["ok"], false);
    station.allow();
    let state = ask(&mut p, json!({"do": "key", "on": true}));
    assert_eq!(state["transmitting"], true);
    station.until("keyed", |s| s.keyed);
    ask(&mut p, json!({"do": "stop"}));
    station.until("let go", |s| !s.sending);
}

#[test]
fn a_subscriber_hears_what_is_new() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Plain);
    let (mut one, mut two) = (Program::connect(&server), Program::connect(&server));
    let state = ask(&mut one, json!({"do": "subscribe"}));
    assert_eq!(state["frequency_hz"], 14_200_000.0);
    ask(&mut two, json!({"do": "set", "frequency_hz": 3_700_000}));
    // The meter moves all the time.
    let news = loop {
        let news = hear(&mut one);
        assert_eq!(news["event"], "state");
        if news.get("frequency_hz").is_some() {
            break news;
        }
    };
    assert_eq!(news["frequency_hz"], 3_700_000.0);
    assert!(news.get("mode").is_none(), "{news}");
}
